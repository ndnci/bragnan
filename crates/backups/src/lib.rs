//! A member's own backups (ADR-0136): everything they have in Bragnan at one moment, encrypted and kept by
//! the instance, to go back to it. One is made when they ask, and by itself just before an import, before
//! an import is undone and before going back to another one.
//!
//! What the instance's own backup holds (accounts, rights, settings) is not in it, and neither are the
//! connections to other services: see [`tables`].

use std::collections::BTreeMap;
use std::sync::Arc;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_files::backends::Stores;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use bragnan_vault::crypto::Envelope;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

mod dump;
mod kept;
mod restore;
pub mod tables;

pub use restore::Change;

pub const MAKE_KIND: &str = "backups.make";
pub const RESTORE_KIND: &str = "backups.restore";
const QUEUE: &str = "agent";
/// How many times a job cut short is taken again, by itself.
const TRIES: i32 = 3;
/// How many backups a member asked for are kept at once: past it, one is deleted by hand.
pub const ASKED: i64 = 10;
/// How many of those made by themselves are kept: the oldest goes.
pub const BY_ITSELF: i64 = 5;

#[derive(Clone)]
pub struct Backups {
    pub db: Db,
    pub stores: Arc<Stores>,
    pub env: Envelope,
}

/// Why a backup was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = MemberBackupReason)]
pub enum Reason {
    Asked,
    BeforeImport,
    BeforeUndo,
    BeforeRestore,
}

impl Reason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Asked => "asked",
            Self::BeforeImport => "before_import",
            Self::BeforeUndo => "before_undo",
            Self::BeforeRestore => "before_restore",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "before_import" => Self::BeforeImport,
            "before_undo" => Self::BeforeUndo,
            "before_restore" => Self::BeforeRestore,
            _ => Self::Asked,
        }
    }
}

/// What a backup holds, for its card.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = MemberBackupCounts)]
#[serde(default)]
pub struct Counts {
    pub conversations: i64,
    pub memory: i64,
    pub documents: i64,
    pub people: i64,
    pub files: i64,
    pub tasks: i64,
    pub automations: i64,
    pub vault: i64,
    pub skills: i64,
    pub events: i64,
    pub apps: i64,
}

impl Counts {
    fn of(rows: &BTreeMap<String, i64>) -> Self {
        let n = |t: &str| rows.get(t).copied().unwrap_or(0);
        Self {
            conversations: n("conversations"),
            memory: n("memory_items"),
            documents: n("sources"),
            people: n("people"),
            files: n("files"),
            tasks: n("tasks"),
            automations: n("automations"),
            vault: n("secrets"),
            skills: n("skills"),
            events: n("calendar_events"),
            apps: n("app_installs"),
        }
    }
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = MemberBackup)]
pub struct Backup {
    pub id: Uuid,
    pub reason: Reason,
    /// `waiting`, `running`, `ready` or `failed`.
    pub status: String,
    pub counts: Counts,
    /// What it takes on the server, without the files it shares with yours.
    pub bytes: i64,
    /// What it alone keeps on the server: files deleted since.
    pub held_bytes: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

/// Going back to a backup.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = MemberRestore)]
pub struct Restore {
    pub id: Uuid,
    pub backup_id: Option<Uuid>,
    /// When what it goes back to was made.
    #[serde(with = "time::serde::rfc3339")]
    pub backup_at: OffsetDateTime,
    /// The backup of the present made just before, to come back from it.
    pub before_id: Option<Uuid>,
    /// `waiting`, `saving` (the present is being backed up), `running`, `done` or `failed`.
    pub status: String,
    /// What it did, by table of the database.
    #[schema(value_type = std::collections::HashMap<String, Change>)]
    pub report: BTreeMap<String, Change>,
    /// Why it failed, as a code. Nothing was changed.
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

type BackupRow = (
    Uuid,
    String,
    String,
    serde_json::Value,
    i64,
    i64,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

fn from_row(r: BackupRow) -> Backup {
    Backup {
        id: r.0,
        reason: Reason::parse(&r.1),
        status: r.2,
        counts: serde_json::from_value(r.3).unwrap_or_default(),
        bytes: r.4,
        held_bytes: r.5,
        created_at: r.6,
        finished_at: r.7,
    }
}

const COLUMNS: &str = "b.id, b.reason, b.status, b.counts,
    coalesce((SELECT k.size FROM kept_files k WHERE k.id = b.id), 0),
    (SELECT coalesce(sum(o.size), 0)::bigint FROM member_backup_objects o
      WHERE o.backup_id = b.id AND NOT EXISTS (SELECT 1 FROM file_versions v WHERE v.object_key = o.object_key)),
    b.created_at, b.finished_at";

/// The member's backups, newest first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Backup>, Error> {
    let rows: Vec<BackupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM member_backups b ORDER BY b.created_at DESC LIMIT 100"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(from_row).collect())
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Backup, Error> {
    let row: Option<BackupRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM member_backups b WHERE b.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.map(from_row).ok_or_else(Error::not_found)
}

type RestoreRow = (
    Uuid,
    Option<Uuid>,
    OffsetDateTime,
    Option<Uuid>,
    String,
    serde_json::Value,
    Option<String>,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

/// The last times the member went back to a backup, newest first.
pub async fn restores(tx: &mut Tx) -> Result<Vec<Restore>, Error> {
    let rows: Vec<RestoreRow> = sqlx::query_as(
        "SELECT id, backup_id, backup_at, before_id, status, report, error, created_at, finished_at
         FROM member_restores ORDER BY created_at DESC LIMIT 5",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|r| Restore {
            id: r.0,
            backup_id: r.1,
            backup_at: r.2,
            before_id: r.3,
            status: r.4,
            report: serde_json::from_value(r.5).unwrap_or_default(),
            error: r.6,
            created_at: r.7,
            finished_at: r.8,
        })
        .collect())
}

fn entry(scope: Scope, action: &'static str, id: Uuid) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("member_backup"),
        target_id: Some(id.to_string()),
        ..AuditEntry::new(action, "success")
    }
}

/// Asks for a backup now. The worker makes it.
pub async fn ask(x: &Backups, scope: Scope) -> Result<Backup, Error> {
    let mut tx = x.db.scoped(scope).await?;
    let (kept, under_way): (i64, bool) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE reason = 'asked' AND status <> 'failed'),
                coalesce(bool_or(status IN ('waiting', 'running')), false)
         FROM member_backups WHERE created_at > now() - interval '1 day' OR status <> 'running'",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if under_way {
        return Err(Error::conflict(
            "backup",
            "backup_under_way",
            "A backup is already being made.",
        ));
    }
    if kept >= ASKED {
        return Err(Error::conflict(
            "backup",
            "too_many_backups",
            "You keep as many backups as this instance allows: delete one first.",
        ));
    }
    let id = record(&mut tx, scope, Reason::Asked).await?;
    enqueue(&mut tx, scope, MAKE_KIND, id).await?;
    audit(&mut tx, entry(scope, "backups.make", id)).await?;
    let out = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

async fn record(tx: &mut Tx, scope: Scope, reason: Reason) -> Result<Uuid, Error> {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO member_backups (id, tenant_id, user_id, reason) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(reason.as_str())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(id)
}

async fn enqueue(tx: &mut Tx, scope: Scope, kind: &str, id: Uuid) -> Result<(), Error> {
    let job = NewJob::new(
        QUEUE,
        kind,
        json!({ "tenant_id": scope.tenant_id, "user_id": scope.user_id, "id": id }),
    )
    .tenant(scope.tenant_id)
    .max_attempts(TRIES)
    .idempotency_key(format!("{kind}:{id}"));
    Queue::enqueue_in(tx, job).await?;
    Ok(())
}

/// Deletes a backup; what the member has does not change. Not one that is being used.
pub async fn delete(x: &Backups, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = x.db.scoped(scope).await?;
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM member_restores WHERE status IN ('waiting', 'saving', 'running')
                        AND (backup_id = $1 OR before_id = $1))",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if used {
        return Err(Error::conflict(
            "backup",
            "backup_in_use",
            "This backup is being used now.",
        ));
    }
    forget(&mut tx, id).await?;
    audit(&mut tx, entry(scope, "backups.delete", id)).await?;
    tx.commit().await.map_err(db_err)
}

async fn forget(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query("DELETE FROM kept_files WHERE id = $1 AND kind = 'member_backup'")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let gone = sqlx::query("DELETE FROM member_backups WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

/// The member's own workspace.
async fn home(x: &Backups, scope: Scope) -> Result<Uuid, Error> {
    sqlx::query_scalar(
        "SELECT id FROM workspaces WHERE tenant_id = $1 AND created_by = $2 AND kind = 'personal'",
    )
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .fetch_optional(x.db.system())
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Makes a backup of the present, at once: what an import or a restore waits for before it changes
/// anything.
pub async fn make_now(x: &Backups, scope: Scope, reason: Reason) -> Result<Uuid, Error> {
    let id = {
        let mut tx = x.db.scoped(scope).await?;
        let id = record(&mut tx, scope, reason).await?;
        tx.commit().await.map_err(db_err)?;
        id
    };
    if let Err(e) = make(x, scope, id).await {
        fail(x, scope, id).await?;
        return Err(e);
    }
    // Only the last ones made by themselves stay, and none that a restore is using.
    let mut tx = x.db.scoped(scope).await?;
    let old: Vec<Uuid> = sqlx::query_scalar(
        "SELECT b.id FROM member_backups b WHERE b.reason <> 'asked' AND b.id <> $1
           AND NOT EXISTS (SELECT 1 FROM member_restores r WHERE r.status IN ('waiting', 'saving', 'running')
                           AND (r.backup_id = b.id OR r.before_id = b.id))
         ORDER BY b.created_at DESC OFFSET $2",
    )
    .bind(id)
    .bind(BY_ITSELF - 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    for o in old {
        forget(&mut tx, o).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

async fn fail(x: &Backups, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = x.db.scoped(scope).await?;
    sqlx::query("UPDATE member_backups SET status = 'failed', finished_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM kept_files WHERE id = $1 AND kind = 'member_backup'")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// Writes a backup that was recorded.
async fn make(x: &Backups, scope: Scope, id: Uuid) -> Result<(), Error> {
    let home = home(x, scope).await?;
    let mut tx = x.db.scoped(scope).await?;
    let status: Option<String> = sqlx::query_scalar(
        "UPDATE member_backups SET status = 'running' WHERE id = $1 AND status <> 'ready'
                            RETURNING status",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    // What an earlier try left.
    sqlx::query("DELETE FROM kept_files WHERE id = $1 AND kind = 'member_backup'")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    if status.is_none() {
        // Made by an earlier delivery of the same job, or deleted since.
        tx.rollback().await.map_err(db_err)?;
        return Ok(());
    }
    tx.commit().await.map_err(db_err)?;
    // The files first: one deleted for good while the rest is read must not lose its content.
    hold(x, scope, home, id).await?;
    let (closed, rows) = dump::write(x, scope, home, id).await?;
    let kept = kept::keep(x, scope, id, &closed).await;
    let _ = tokio::fs::remove_file(&closed.path).await;
    kept?;
    // Those that came while it was read.
    hold(x, scope, home, id).await?;
    let mut tx = x.db.scoped(scope).await?;
    sqlx::query("UPDATE member_backups SET status = 'ready', counts = $2, finished_at = now() WHERE id = $1")
        .bind(id)
        .bind(serde_json::to_value(Counts::of(&rows)).map_err(Error::internal)?)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    tracing::info!(backup = %id, rows = rows.values().sum::<i64>(), "member backup made");
    Ok(())
}

/// Keeps the content of the member's files for as long as the backup is there.
async fn hold(x: &Backups, scope: Scope, home: Uuid, id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO member_backup_objects (backup_id, tenant_id, backend_id, object_key, size, sha256)
         SELECT $1, v.tenant_id, v.backend_id, v.object_key, v.size, v.sha256
         FROM file_versions v JOIN files f ON f.id = v.file_id
         WHERE f.tenant_id = $2 AND f.workspace_id = $3
         ON CONFLICT (backup_id, object_key) DO NOTHING",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(home)
    .execute(x.db.system())
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// Refuses while something of the member's is being done: it would write into what is being put back.
pub(crate) async fn nothing_under_way(tx: &mut Tx, scope: Scope) -> Result<(), Error> {
    let (runs, imports): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM runs WHERE user_id = $1 AND status IN ('queued', 'running')),
                EXISTS (SELECT 1 FROM agent_imports WHERE user_id = $1
                               AND (status IN ('running', 'undoing') OR digest_status = 'running'))",
    )
    .bind(scope.user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if imports {
        return Err(Error::conflict(
            "import",
            "import_under_way",
            "An import is under way: wait until it ends.",
        ));
    }
    if runs {
        return Err(Error::conflict(
            "runs",
            "request_under_way",
            "Bragnan is working for you: wait until it ends, or stop it.",
        ));
    }
    Ok(())
}

/// Whether the member is going back to a backup: nothing new starts meanwhile.
pub async fn going_back(tx: &mut Tx, scope: Scope) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM member_restores
                        WHERE user_id = $1 AND status IN ('waiting', 'saving', 'running'))",
    )
    .bind(scope.user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Refuses what would write while the member goes back to a backup.
pub async fn not_going_back(tx: &mut Tx, scope: Scope) -> Result<(), Error> {
    if going_back(tx, scope).await? {
        return Err(Error::conflict(
            "backup",
            "going_back",
            "You are going back to a backup: wait until it ends.",
        ));
    }
    Ok(())
}

/// Asks to go back to a backup. The worker makes one of the present first, then does it.
pub async fn go_back(x: &Backups, scope: Scope, id: Uuid) -> Result<Restore, Error> {
    let mut tx = x.db.scoped(scope).await?;
    let backup = get(&mut tx, id).await?;
    if backup.status != "ready" {
        return Err(Error::conflict(
            "backup",
            "backup_not_ready",
            "This backup is not ready.",
        ));
    }
    nothing_under_way(&mut tx, scope).await?;
    let restore = Uuid::now_v7();
    let one = sqlx::query(
        "INSERT INTO member_restores (id, tenant_id, user_id, backup_id, backup_at) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT DO NOTHING",
    )
    .bind(restore)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(id)
    .bind(backup.created_at)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if one.rows_affected() == 0 {
        return Err(Error::conflict(
            "backup",
            "going_back",
            "You are already going back to a backup.",
        ));
    }
    enqueue(&mut tx, scope, RESTORE_KIND, restore).await?;
    audit(&mut tx, entry(scope, "backups.restore", id)).await?;
    let out = restores(&mut tx)
        .await?
        .into_iter()
        .find(|r| r.id == restore)
        .ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// Goes back to a backup, once the present has its own.
pub async fn carry_out(x: &Backups, scope: Scope, id: Uuid) -> Result<(), Error> {
    let row: Option<(String, Option<Uuid>, OffsetDateTime, Option<Uuid>)> = {
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query_as("SELECT status, backup_id, backup_at, before_id FROM member_restores WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
    };
    let Some((status, Some(backup), made_at, before)) = row else {
        return Err(Error::not_found());
    };
    if matches!(status.as_str(), "done" | "failed") {
        return Ok(());
    }
    if before.is_none() {
        set_status(x, scope, id, "saving").await?;
        let before = make_now(x, scope, Reason::BeforeRestore).await?;
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query("UPDATE member_restores SET before_id = $2 WHERE id = $1")
            .bind(id)
            .bind(before)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
    }
    set_status(x, scope, id, "running").await?;
    let report = restore::put_back(x, scope, home(x, scope).await?, backup, made_at).await?;
    let mut tx = x.db.scoped(scope).await?;
    sqlx::query("UPDATE member_restores SET status = 'done', report = $2, finished_at = now() WHERE id = $1")
        .bind(id)
        .bind(serde_json::to_value(&report).map_err(Error::internal)?)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

async fn set_status(x: &Backups, scope: Scope, id: Uuid, status: &str) -> Result<(), Error> {
    let mut tx = x.db.scoped(scope).await?;
    sqlx::query("UPDATE member_restores SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

#[derive(Debug, Deserialize)]
struct Payload {
    tenant_id: Uuid,
    user_id: Uuid,
    id: Uuid,
}

fn payload(job: &ClaimedJob) -> Result<(Scope, Uuid), JobError> {
    let p: Payload = serde_json::from_value(job.payload.clone())
        .map_err(|e| JobError::Permanent(format!("invalid backup payload: {e}")))?;
    let scope = Scope {
        tenant_id: p.tenant_id,
        user_id: p.user_id,
    };
    Ok((scope, p.id))
}

/// Makes the backups members ask for.
#[derive(Clone)]
pub struct Maker(pub Backups);

impl Handler for Maker {
    fn kind(&self) -> &'static str {
        MAKE_KIND
    }

    fn handle(&self, job: ClaimedJob, _ctx: JobContext) -> HandlerFuture {
        let x = self.0.clone();
        Box::pin(async move {
            let (scope, id) = payload(&job)?;
            let Err(e) = make(&x, scope, id).await else {
                return Ok(());
            };
            tracing::warn!(backup = %id, attempt = job.attempts, error = %e.message, "member backup stopped");
            if job.attempts < TRIES {
                return Err(JobError::Retryable(e.message));
            }
            fail(&x, scope, id)
                .await
                .map_err(|e| JobError::Permanent(e.message))?;
            Err(JobError::Permanent(e.message))
        })
    }
}

/// Goes back to the backups members choose.
#[derive(Clone)]
pub struct Restorer(pub Backups);

impl Handler for Restorer {
    fn kind(&self) -> &'static str {
        RESTORE_KIND
    }

    fn handle(&self, job: ClaimedJob, _ctx: JobContext) -> HandlerFuture {
        let x = self.0.clone();
        Box::pin(async move {
            let (scope, id) = payload(&job)?;
            let Err(e) = carry_out(&x, scope, id).await else {
                return Ok(());
            };
            tracing::warn!(restore = %id, attempt = job.attempts, error = ?e, "member restore stopped");
            // What the member can do something about is said at once.
            if job.attempts < TRIES && e.kind != ErrorKind::Conflict {
                return Err(JobError::Retryable(e.message));
            }
            let ended = async {
                let mut tx = x.db.scoped(scope).await?;
                sqlx::query(
                    "UPDATE member_restores SET status = 'failed', error = left($2, 300), finished_at = now()
                     WHERE id = $1",
                )
                .bind(id)
                .bind(e.fields.first().map_or("failed", |f| f.code.as_str()))
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
                tx.commit().await.map_err(db_err)
            };
            ended.await.map_err(|e: Error| JobError::Permanent(e.message))?;
            Err(JobError::Permanent(e.message))
        })
    }
}
