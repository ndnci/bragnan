//! Browser recordings (BR-003, ADR-0030): with the person's consent, a picture of the visible page
//! after each of the assistant's browser steps, kept in their Files (folder "Browser
//! recordings", provenance `browser_recording`) for the days they chose, then deleted for good.
//!
//! Off by default: the live view shows the browser without keeping anything. Nothing is recorded
//! while the person drives the browser or while a password field holds something; there is no
//! video and no keystroke journal.

use bragnan_core::error::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::sqlx::PgPool;
use bragnan_db::{Scope, Tx, db_err};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Pictures kept for one request at most.
pub const MAX_PER_RUN: i64 = 100;
/// Days pictures are kept when the person did not choose.
pub const DEFAULT_RETENTION_DAYS: i32 = 30;
/// The Files folder pictures go to (in the personal space).
pub const FOLDER: &str = "Browser recordings";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Recording {
    /// Nothing is kept (the live view still works).
    Off,
    /// A picture of the page after each of the assistant's steps.
    Captures,
}

impl Recording {
    fn as_str(self) -> &'static str {
        match self {
            Recording::Off => "off",
            Recording::Captures => "captures",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub recording: Recording,
    pub retention_days: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recording: Recording::Off,
            retention_days: DEFAULT_RETENTION_DAYS,
        }
    }
}

/// The caller's settings (the defaults when they never chose).
pub async fn settings(tx: &mut Tx) -> Result<Settings, Error> {
    let row: Option<(String, i32)> =
        sqlx::query_as("SELECT recording, retention_days FROM browser_settings WHERE user_id = app_user()")
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(
        row.map_or_else(Settings::default, |(recording, retention_days)| Settings {
            recording: if recording == "captures" {
                Recording::Captures
            } else {
                Recording::Off
            },
            retention_days,
        }),
    )
}

pub async fn set(tx: &mut Tx, scope: Scope, s: Settings) -> Result<(), Error> {
    if !(1..=365).contains(&s.retention_days) {
        return Err(Error::field("retention_days", "out_of_range"));
    }
    sqlx::query(
        "INSERT INTO browser_settings (user_id, tenant_id, recording, retention_days) VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id) DO UPDATE SET recording = EXCLUDED.recording,
             retention_days = EXCLUDED.retention_days, updated_at = now()",
    )
    .bind(scope.user_id)
    .bind(scope.tenant_id)
    .bind(s.recording.as_str())
    .bind(s.retention_days)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// How many pictures the caller keeps, and their size in bytes.
pub async fn kept(tx: &mut Tx) -> Result<(i64, i64), Error> {
    sqlx::query_as(
        "SELECT count(*), coalesce(sum(size), 0)::bigint FROM files
          WHERE created_by = app_user() AND provenance->>'source' = 'browser_recording'",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Pictures already kept for a request.
pub async fn count_for_run(tx: &mut Tx, run_id: Uuid) -> Result<i64, Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM files
          WHERE created_by = app_user() AND provenance->>'source' = 'browser_recording'
            AND provenance->>'run_id' = $1",
    )
    .bind(run_id.to_string())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// How many pictures are kept of a request, and the first one still there.
pub async fn of_run(tx: &mut Tx, run_id: Uuid) -> Result<(i64, Option<Uuid>), Error> {
    sqlx::query_as(
        "SELECT count(*), (array_agg(id ORDER BY created_at, id))[1] FROM files
          WHERE created_by = app_user() AND deleted_at IS NULL
            AND provenance->>'source' = 'browser_recording' AND provenance->>'run_id' = $1",
    )
    .bind(run_id.to_string())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Deletes all the caller's pictures for good (their stored objects follow); returns how many.
pub async fn delete_all(tx: &mut Tx) -> Result<u64, Error> {
    Ok(sqlx::query(
        "DELETE FROM files WHERE created_by = app_user() AND provenance->>'source' = 'browser_recording'",
    )
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected())
}

/// Deletes for good the pictures past their owner's retention (maintenance, all tenants).
pub async fn expire(pool: &PgPool) -> Result<u64, Error> {
    Ok(sqlx::query(
        "DELETE FROM files f
          WHERE f.provenance->>'source' = 'browser_recording'
            AND f.created_at < now() - make_interval(days => coalesce(
                (SELECT s.retention_days FROM browser_settings s WHERE s.user_id = f.created_by), $1))",
    )
    .bind(DEFAULT_RETENTION_DAYS)
    .execute(pool)
    .await
    .map_err(db_err)?
    .rows_affected())
}

/// The caller's "Browser recordings" folder at the root of their personal space, created on first
/// use.
pub async fn folder(tx: &mut Tx) -> Result<Uuid, Error> {
    let ws = bragnan_files::writable_workspace(tx, None).await?;
    if let Some(id) = find_folder(tx, ws).await? {
        return Ok(id);
    }
    match bragnan_files::create_folder(tx, Some(ws), None, FOLDER).await {
        Ok(f) => Ok(f.id),
        // Created meanwhile by another step.
        Err(_) => find_folder(tx, ws)
            .await?
            .ok_or_else(|| Error::new(ErrorKind::Internal, "The recordings folder could not be created.")),
    }
}

async fn find_folder(tx: &mut Tx, ws: Uuid) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar(
        "SELECT id FROM folders WHERE workspace_id = $1 AND parent_id IS NULL AND name = $2
            AND deleted_at IS NULL LIMIT 1",
    )
    .bind(ws)
    .bind(FOLDER)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}
