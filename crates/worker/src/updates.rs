//! Update checks (H-003): read the signed release list (`bragnan_releases`), keep the releases
//! newer than the running version, and tell administrators once per new version.
//!
//! Nothing is downloaded or installed from here: an administrator starts an update, through the
//! manager or the hosting platform, or by hand (ADR-0063).

use bragnan_core::config::{Config, Mode, UpdateConfig};
use bragnan_db::sqlx;
use bragnan_notify::{New, Priority, follow, notify_system, text};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use serde_json::Value;

pub const CHECK_KIND: &str = "updates.check";

/// Checks once and records the outcome. Returns the newest version offered, if any.
pub async fn check(
    db: &bragnan_db::Db,
    cfg: &UpdateConfig,
    production: bool,
) -> Result<Option<String>, String> {
    let current = env!("CARGO_PKG_VERSION");
    let pool = db.system();
    // Looked at when a version starts too: what announced it has nothing left to say.
    follow::installed(pool, current).await.map_err(|e| e.message)?;
    // Administrators turn the checks off in Administration, Updates.
    let on: bool = sqlx::query_scalar("SELECT checks_on FROM update_status")
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    if !on {
        return Ok(None);
    }
    match bragnan_releases::read(cfg, production, current).await {
        Err(e) => {
            // Keep what the last good check found; only record the failure.
            sqlx::query("UPDATE update_status SET checked_at = now(), error = $1")
                .bind(e.code())
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
            tracing::warn!(error = e.code(), "update check failed");
            if e == bragnan_releases::CheckError::NotPublished {
                look_again(db).await.map_err(|e| e.message)?;
            }
            Ok(None)
        }
        Ok(found) => {
            let latest = found.newer.first().map(|r| r.version.clone());
            let json = |list| serde_json::to_value(list).unwrap_or(Value::Array(vec![]));
            let notified: Option<String> = sqlx::query_scalar(
                "UPDATE update_status SET checked_at = now(), error = NULL, releases = $1, published = $2
                 RETURNING notified_version",
            )
            .bind(json(&found.newer))
            .bind(json(&found.all))
            .fetch_one(pool)
            .await
            .map_err(|e| e.to_string())?;
            if let Some(v) = &latest
                && notified.as_deref() != Some(v.as_str())
            {
                announce(db, v).await?;
                sqlx::query("UPDATE update_status SET notified_version = $1")
                    .bind(v)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            Ok(latest)
        }
    }
}

/// A version is being published: its list is there within the hour, not in six.
async fn look_again(db: &bragnan_db::Db) -> Result<(), bragnan_core::Error> {
    let at = time::OffsetDateTime::now_utc() + PUBLISHING;
    let job = NewJob::new(crate::MAINTENANCE_QUEUE, CHECK_KIND, serde_json::json!({}))
        .idempotency_key(format!("updates.check:published:{}", at.unix_timestamp() / 600))
        .run_at(at)
        .max_attempts(1);
    Queue::new(db.clone()).enqueue(job).await?;
    Ok(())
}

const PUBLISHING: time::Duration = time::Duration::minutes(15);

/// At the start of a version that never looked: what the previous one found is about itself. The day it first ran
/// here is written down, for the list of all versions.
pub async fn check_new_version(queue: &Queue) -> Result<(), bragnan_core::Error> {
    sqlx::query("INSERT INTO instance_versions (version) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(env!("CARGO_PKG_VERSION"))
        .execute(queue.db().system())
        .await
        .map_err(bragnan_db::db_err)?;
    let job = NewJob::new(crate::MAINTENANCE_QUEUE, CHECK_KIND, serde_json::json!({}))
        .idempotency_key(format!("updates.check:version:{}", env!("CARGO_PKG_VERSION")))
        .max_attempts(2);
    queue.enqueue(job).await?;
    Ok(())
}

/// One notification per administrator and version, in their language.
async fn announce(db: &bragnan_db::Db, version: &str) -> Result<(), String> {
    let admins = bragnan_db::who_can(db.system(), bragnan_core::access::Capability::Server, None)
        .await
        .map_err(|e| e.to_string())?;
    for (id, locale) in admins {
        let t = text::texts(&locale);
        notify_system(
            db.system(),
            New {
                user_id: id,
                kind: "instance.update",
                title: text::fill(t.update_title, &[("version", version)]),
                body: Some(t.update_body.to_owned()),
                // Opens Administration, Updates.
                subject: serde_json::json!({ "kind": "settings", "id": "updates", "version": version }),
                priority: Priority::Normal,
                group_key: None,
                dedup_key: Some(format!("update:{version}")),
            },
        )
        .await
        .map_err(|e| e.message)?;
    }
    Ok(())
}

/// The `updates.check` job (scheduled every six hours, or queued by an administrator).
pub struct Check {
    pub cfg: Option<UpdateConfig>,
    pub production: bool,
}

impl Check {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            cfg: cfg.updates.clone(),
            production: cfg.mode == Mode::Production,
        }
    }
}

impl Handler for Check {
    fn kind(&self) -> &'static str {
        CHECK_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let cfg = self.cfg.clone();
        let production = self.production;
        Box::pin(async move {
            let Some(cfg) = cfg else {
                return Ok(());
            };
            check(ctx.db(), &cfg, production)
                .await
                .map(|_| ())
                .map_err(JobError::Retryable)
        })
    }
}
