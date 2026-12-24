//! Storage migrations (S-004): move every stored version of a tenant, and the encrypted files kept for its
//! members, from one backend to another.
//!
//! 1. **Start**: a manifest of every version on the source is recorded, and the target becomes the
//!    active backend so new uploads go there.
//! 2. **Copy** (worker, `files.migrate`): each object is read from the source, checked against the
//!    size and SHA-256 its version recorded, written to the target under the same opaque key and
//!    checked there. Copying is idempotent: a retried item overwrites the same key with the same
//!    bytes. Items failing three times are marked failed; an administrator can retry them.
//! 3. **Switch**: one transaction points every verified version at the target. Versions uploaded
//!    to the source meanwhile are added to the manifest first.
//! 4. Then either **delete the source copies** (queued like any removed object) or **roll back**
//!    (versions point at the source again, the target copies are queued for deletion).
//!
//! A migration can be cancelled before the switch. Only the system path touches items.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::backends::{self, Kind, Stores};

const MAX_ATTEMPTS: i32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "storage_migration_status", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = StorageMigrationStatus)]
pub enum Status {
    Copying,
    Ready,
    Switched,
    Failed,
    Cancelled,
    RolledBack,
    SourceDeleted,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = StorageMigration)]
pub struct Migration {
    pub id: Uuid,
    pub source_id: Uuid,
    pub target_id: Uuid,
    pub status: Status,
    pub total_objects: i32,
    pub total_bytes: i64,
    pub copied_objects: i32,
    pub copied_bytes: i64,
    pub failed_objects: i32,
    pub last_error: Option<String>,
    pub created_by: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub switched_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

const COLUMNS: &str =
    "id, source_id, target_id, status, total_objects, total_bytes, copied_objects, copied_bytes,
    failed_objects, last_error, created_by, created_at, updated_at, switched_at, finished_at";

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = StorageMigrationRequest)]
pub struct Request {
    pub source_id: Uuid,
    pub target_id: Uuid,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = StorageMigrationPreview)]
pub struct Preview {
    /// Versions stored on the source.
    pub objects: i64,
    pub bytes: i64,
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Migration>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM storage_migrations ORDER BY created_at DESC LIMIT 50"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Migration, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM storage_migrations WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Checks a request (administrator transaction) and counts what would move.
pub async fn preview(tx: &mut Tx, r: &Request) -> Result<Preview, Error> {
    if r.source_id == r.target_id {
        return Err(Error::field("target_id", "self"));
    }
    backends::get(tx, r.source_id).await?;
    let target = backends::get(tx, r.target_id).await?;
    if target.kind == Kind::S3 && target.last_test_ok != Some(true) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Test the target storage successfully first.",
        ));
    }
    let (objects, bytes): (i64, i64) = sqlx::query_as("SELECT objects, bytes FROM app_stored_on($1)")
        .bind(r.source_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(Preview { objects, bytes })
}

/// Starts a migration: records the manifest and sends new uploads to the target.
pub async fn start(tx: &mut Tx, r: &Request) -> Result<Migration, Error> {
    preview(tx, r).await?;
    let id = Uuid::now_v7();
    let source_active: bool = sqlx::query_scalar("SELECT is_active FROM storage_backends WHERE id = $1")
        .bind(r.source_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("SAVEPOINT migration_insert")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let inserted = sqlx::query(
        "INSERT INTO storage_migrations (id, tenant_id, source_id, target_id, source_was_active, created_by)
         VALUES ($1, app_tenant(), $2, $3, $4, app_user())",
    )
    .bind(id)
    .bind(r.source_id)
    .bind(r.target_id)
    .bind(source_active)
    .execute(&mut **tx)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(d)) if d.code().as_deref() == Some("23505") => {
            sqlx::query("ROLLBACK TO SAVEPOINT migration_insert")
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
            return Err(Error::new(
                ErrorKind::Conflict,
                "Another storage migration is in progress.",
            ));
        }
        Err(e) => return Err(db_err(e)),
    }
    // The manifest and the totals go through a SECURITY DEFINER function: items are not visible to
    // the application role.
    sqlx::query("SELECT app_storage_migration_manifest($1)")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if source_active {
        crate::backends::activate(tx, r.target_id).await?;
    }
    get(tx, id).await
}

// ── Worker ──────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub copied: u64,
    pub failed: u64,
}

/// Copies up to `batch` pending items of every migration that is copying.
pub async fn copy_batch(pool: &PgPool, stores: &Stores, batch: i64) -> Result<Progress, Error> {
    let mut out = Progress::default();
    let open: Vec<(Uuid, Uuid, Uuid)> =
        sqlx::query_as("SELECT id, source_id, target_id FROM storage_migrations WHERE status = 'copying'")
            .fetch_all(pool)
            .await
            .map_err(db_err)?;
    for (id, source_id, target_id) in open {
        let source = stores.open(pool, source_id).await?;
        let target = stores.open(pool, target_id).await?;
        let items: Vec<(Uuid, String, i64, String, i32)> = sqlx::query_as(
            "SELECT version_id, object_key, size, sha256, attempts FROM storage_migration_items
             WHERE migration_id = $1 AND status = 'pending' ORDER BY version_id LIMIT $2",
        )
        .bind(id)
        .bind(batch)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
        for (version, key, size, sha, attempts) in items {
            let result = copy_one(stores, source.as_ref(), target.as_ref(), &key, size, &sha).await;
            match result {
                Ok(()) => {
                    sqlx::query(
                        "WITH i AS (UPDATE storage_migration_items SET status = 'verified', error = NULL
                                    WHERE migration_id = $1 AND version_id = $2 AND status = 'pending' RETURNING size)
                         UPDATE storage_migrations SET copied_objects = copied_objects + (SELECT count(*) FROM i),
                                copied_bytes = copied_bytes + coalesce((SELECT sum(size) FROM i), 0), updated_at = now()
                         WHERE id = $1",
                    )
                    .bind(id)
                    .bind(version)
                    .execute(pool)
                    .await
                    .map_err(db_err)?;
                    out.copied += 1;
                }
                Err(why) => {
                    let failed = attempts + 1 >= MAX_ATTEMPTS;
                    sqlx::query(
                        "WITH i AS (UPDATE storage_migration_items SET attempts = attempts + 1, error = $3,
                                           status = CASE WHEN $4 THEN 'failed'::storage_migration_item_status ELSE status END
                                    WHERE migration_id = $1 AND version_id = $2 RETURNING status)
                         UPDATE storage_migrations SET last_error = $3, updated_at = now(),
                                failed_objects = failed_objects + (SELECT count(*) FROM i WHERE status = 'failed')
                         WHERE id = $1",
                    )
                    .bind(id)
                    .bind(version)
                    .bind(why.chars().take(200).collect::<String>())
                    .bind(failed)
                    .execute(pool)
                    .await
                    .map_err(db_err)?;
                    out.failed += u64::from(failed);
                }
            }
        }
        settle(pool, id).await?;
    }
    Ok(out)
}

async fn copy_one(
    stores: &Stores,
    source: &dyn bragnan_storage::ObjectStore,
    target: &dyn bragnan_storage::ObjectStore,
    key: &str,
    size: i64,
    sha: &str,
) -> Result<(), String> {
    let stream = source.get(key).await.map_err(|e| backends::short(&e))?;
    let staged = bragnan_storage::stage(&stores.staging_dir(), stream, size.max(0) as u64)
        .await
        .map_err(|e| backends::short(&e))?;
    let checked = if staged.size as i64 != size || staged.sha256 != sha {
        Err("checksum mismatch at the source".to_owned())
    } else {
        target.put(key, &staged).await.map_err(|e| backends::short(&e))
    };
    staged.discard().await;
    checked?;
    match target.head(key).await.map_err(|e| backends::short(&e))? {
        Some(n) if n as i64 == size => Ok(()),
        _ => Err("size mismatch at the target".to_owned()),
    }
}

/// Moves a copying migration on once nothing is pending: `failed` when items failed, else
/// `ready` (after adding versions that reached the source since the manifest was taken).
async fn settle(pool: &PgPool, id: Uuid) -> Result<(), Error> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM storage_migration_items WHERE migration_id = $1 AND status = 'pending')",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if pending {
        return Ok(());
    }
    let added: i32 = sqlx::query_scalar("SELECT app_storage_migration_manifest($1)")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if added == 0 {
        sqlx::query(
            "UPDATE storage_migrations SET updated_at = now(),
                    status = CASE WHEN failed_objects > 0 THEN 'failed'::storage_migration_status ELSE 'ready' END
             WHERE id = $1 AND status = 'copying'",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)
}

// ── Administrator actions ───────────────────────────────────────────────────

async fn transition(tx: &mut Tx, id: Uuid, action: &str) -> Result<Migration, Error> {
    let m = get(tx, id).await?;
    let ok = match action {
        "switch" => m.status == Status::Ready,
        "retry" => m.status == Status::Failed,
        "cancel" => matches!(m.status, Status::Copying | Status::Ready | Status::Failed),
        "rollback" | "delete_source" => m.status == Status::Switched,
        _ => false,
    };
    if !ok {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This migration cannot do that now.",
        ));
    }
    // A switch that finds versions added to the source meanwhile puts them in the manifest and
    // goes back to copying (the returned status says so); it must not fail, or they would be lost.
    sqlx::query_scalar::<_, i32>("SELECT app_storage_migration_action($1, $2)")
        .bind(id)
        .bind(action)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

/// Points every copied version at the target, in one transaction. If versions reached the source
/// since the copy, they are added and the migration is copying again instead.
pub async fn switch(tx: &mut Tx, id: Uuid) -> Result<Migration, Error> {
    transition(tx, id, "switch").await
}

/// Copies failed items again.
pub async fn retry(tx: &mut Tx, id: Uuid) -> Result<Migration, Error> {
    transition(tx, id, "retry").await
}

/// Stops before the switch: target copies are queued for deletion, the source is active again.
pub async fn cancel(tx: &mut Tx, id: Uuid) -> Result<Migration, Error> {
    transition(tx, id, "cancel").await
}

/// After a switch: versions point at the source again; the target copies are queued for deletion.
pub async fn rollback(tx: &mut Tx, id: Uuid) -> Result<Migration, Error> {
    transition(tx, id, "rollback").await
}

/// After a switch: the source copies are queued for deletion. The migration is then final.
pub async fn delete_source(tx: &mut Tx, id: Uuid) -> Result<Migration, Error> {
    transition(tx, id, "delete_source").await
}
