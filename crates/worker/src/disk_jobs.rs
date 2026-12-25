//! What fills the disk, read four times a day (ADR-0150): the database knows its size and that of the
//! members' files; the manager asks Docker for the rest. One row a day is kept, for ninety days.
//!
//! No limit of tries here: one light reading, asked again at its hour whatever became of the last.

use std::collections::BTreeMap;
use std::path::PathBuf;

use bragnan_core::config::Config;
use bragnan_core::error::Error;
use bragnan_db::{Db, db_err, sqlx};
use bragnan_manager::usage::Usage;
use bragnan_manager::{Held, ManagerClient};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use serde::Serialize;

pub const DISK_KIND: &str = "server.disk";
/// Seconds between two readings.
pub const EVERY: i64 = 6 * 3_600;
/// Days a reading is kept.
const KEPT_DAYS: i32 = 90;

/// What takes room. The names are in the catalogs (`work.disk.parts`); what is of no kind is "the rest".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Files,
    Trash,
    Database,
    Backups,
    Models,
    Images,
}

pub struct ReadDisk {
    pub manager: Option<ManagerClient>,
    pub folder: PathBuf,
}

impl ReadDisk {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            manager: ManagerClient::from_config(cfg),
            folder: cfg.storage_dir.clone(),
        }
    }

    pub async fn read(&self, db: &Db) -> Result<(), Error> {
        let used = match &self.manager {
            Some(m) => m.usage().await.ok(),
            None => None,
        };
        let used = match used {
            Some(used) => used,
            None => Usage::default().machine(&self.folder).await,
        };
        if used.disk_total_bytes == 0 {
            return Err(Error::internal(std::io::Error::other(
                "the disk could not be read",
            )));
        }
        // The manager may be older, busy or absent: what the database knows is kept all the same.
        let held = match &self.manager {
            Some(m) => m
                .held()
                .await
                .inspect_err(|e| tracing::warn!(error = %e, "what Docker holds is not known this time"))
                .ok(),
            None => None,
        };
        // Files in a bucket are not on this disk.
        let (files, trash, database): (i64, i64, i64) = sqlx::query_as(
            "SELECT coalesce(sum(v.size), 0)::bigint,
                    coalesce(sum(v.size) FILTER (WHERE f.deleted_at IS NOT NULL), 0)::bigint,
                    pg_database_size(current_database())
               FROM file_versions v
               JOIN files f ON f.id = v.file_id
               JOIN storage_backends b ON b.id = v.backend_id AND b.kind = 'local'",
        )
        .fetch_one(db.system())
        .await
        .map_err(db_err)?;
        let parts = parts(files as u64, trash as u64, database as u64, held.as_ref());
        sqlx::query(
            "INSERT INTO server_disk_readings (day, used_bytes, total_bytes, parts)
             VALUES (current_date, $1, $2, $3)
             ON CONFLICT (day) DO UPDATE SET read_at = now(), used_bytes = excluded.used_bytes,
                    total_bytes = excluded.total_bytes, parts = excluded.parts",
        )
        .bind(used.disk_bytes as i64)
        .bind(used.disk_total_bytes as i64)
        .bind(sqlx::types::Json(&parts))
        .execute(db.system())
        .await
        .map_err(db_err)?;
        sqlx::query("DELETE FROM server_disk_readings WHERE day < current_date - $1")
            .bind(KEPT_DAYS)
            .execute(db.system())
            .await
            .map_err(db_err)?;
        Ok(())
    }
}

/// What each kind takes: Docker's own count of a volume when it is known, which has everything in it.
fn parts(files: u64, trash: u64, database: u64, held: Option<&Held>) -> BTreeMap<Kind, u64> {
    let volumes = |of: &[&str]| -> Option<u64> {
        let found: Vec<u64> = held?
            .volumes
            .iter()
            .filter(|(name, _)| of.contains(&name.as_str()))
            .map(|(_, size)| *size)
            .collect();
        (!found.is_empty()).then(|| found.iter().sum())
    };
    let mut parts = BTreeMap::from([
        (
            Kind::Files,
            volumes(&["objects"]).unwrap_or(files).saturating_sub(trash),
        ),
        (Kind::Trash, trash),
        (Kind::Database, volumes(&["pgdata"]).unwrap_or(database)),
    ]);
    if let Some(held) = held {
        parts.insert(Kind::Backups, held.backups_bytes);
        parts.insert(Kind::Images, held.images_bytes);
        let models = [
            "voice_models",
            "local_models",
            "local_models_engines",
            "local_models_data",
        ];
        parts.insert(Kind::Models, volumes(&models).unwrap_or(0));
    }
    parts
}

impl Handler for ReadDisk {
    fn kind(&self) -> &'static str {
        DISK_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let this = Self {
            manager: self.manager.clone(),
            folder: self.folder.clone(),
        };
        Box::pin(async move {
            this.read(ctx.db())
                .await
                .map_err(|e| JobError::Retryable(e.message))
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_count_of_docker_is_kept_over_the_one_of_the_database() {
        let held = Held {
            volumes: vec![
                ("objects".into(), 1_000),
                ("pgdata".into(), 500),
                ("voice_models".into(), 30),
                ("local_models".into(), 70),
                ("caddy_data".into(), 9),
            ],
            images_bytes: 4_000,
            backups_bytes: 200,
        };
        let with = parts(700, 100, 50, Some(&held));
        assert_eq!(
            serde_json::to_value(&with).unwrap(),
            serde_json::json!({ "files": 900, "trash": 100, "database": 500, "backups": 200,
                                "models": 100, "images": 4000 })
        );
        // Alone, only what the database knows is said: nothing is written as zero.
        let alone = parts(700, 100, 50, None);
        assert_eq!(
            serde_json::to_value(&alone).unwrap(),
            serde_json::json!({ "files": 600, "trash": 100, "database": 50 })
        );
    }

    #[tokio::test]
    async fn a_day_has_one_reading_the_last() {
        let db = bragnan_db::testing::fresh_db().await;
        sqlx::query(
            "INSERT INTO server_disk_readings (day, used_bytes, total_bytes)
             VALUES (current_date - 91, 1, 2), (current_date - 90, 1, 2), (current_date, 1, 2)",
        )
        .execute(db.system())
        .await
        .unwrap();
        let disk = ReadDisk {
            manager: None,
            folder: std::env::temp_dir(),
        };
        disk.read(&db).await.unwrap();
        disk.read(&db).await.unwrap();
        let (days, today, database): (i64, i64, i64) = sqlx::query_as(
            "SELECT count(*), max(total_bytes), max((parts->>'database')::bigint) FROM server_disk_readings",
        )
        .fetch_one(db.system())
        .await
        .unwrap();
        assert_eq!(days, 2);
        assert!(today > 2 && database > 0);
    }
}
