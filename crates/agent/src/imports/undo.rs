//! Undoing an import (ADR-0136): everything it brought goes away, and nothing else. A backup of the present
//! is made first; the rest is one transaction, so that it is done whole or not at all. The files go to the
//! trash. The archive stays, to import it again.

use std::sync::Arc;
use std::time::Duration;

use bragnan_backups::Reason;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use serde_json::json;
use uuid::Uuid;

use super::job::{RunJob, TRIES};
use super::{AgentImport, Imports};
use crate::RUN_QUEUE;

pub const UNDO_KIND: &str = "agent_import.undo";
/// How long the reading that was just stopped has to end.
const PATIENCE: Duration = Duration::from_secs(60);

/// Asks to take away what an import brought. The worker does it.
pub async fn start(x: &Imports, scope: Scope, id: Uuid) -> Result<AgentImport, Error> {
    let mut tx = x.db.scoped(scope).await?;
    bragnan_backups::not_going_back(&mut tx, scope).await?;
    let (status, reading, any): (String, bool, bool) = sqlx::query_as(
        "SELECT status, digest_status IN ('running', 'paused'),
                EXISTS (SELECT 1 FROM agent_import_items x WHERE x.import_id = i.id)
         FROM agent_imports i WHERE i.id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    if !matches!(status.as_str(), "done" | "failed") || !any {
        return Err(Error::conflict(
            "import",
            "nothing_to_undo",
            "This import brought nothing that can be taken away.",
        ));
    }
    if reading {
        sqlx::query(
            "UPDATE agent_imports SET digest_status = 'cancelled', digest_reason = NULL WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        sqlx::query(
            "UPDATE runs SET cancel_requested = true WHERE status IN ('queued', 'running')
               AND conversation_id = (SELECT digest_conversation_id FROM agent_imports WHERE id = $1)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }
    sqlx::query(
        "UPDATE agent_imports SET status = 'undoing', undone_at = now(), undo_backup_id = NULL, undo_error = NULL
         WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let job = NewJob::new(
        RUN_QUEUE,
        UNDO_KIND,
        json!({ "tenant_id": scope.tenant_id, "user_id": scope.user_id, "import_id": id }),
    )
    .tenant(scope.tenant_id)
    .max_attempts(TRIES)
    .idempotency_key(format!("{UNDO_KIND}:{id}:{}", Uuid::now_v7()));
    Queue::enqueue_in(&mut tx, job).await?;
    let out = super::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// Takes away what an import brought, once the present has its backup.
pub async fn carry_out(x: &Imports, scope: Scope, id: Uuid) -> Result<(), Error> {
    let (status, saved): (String, Option<Uuid>) = {
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query_as("SELECT status, undo_backup_id FROM agent_imports WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?
    };
    if status != "undoing" {
        return Ok(());
    }
    reading_ended(x, scope, id).await?;
    if saved.is_none() {
        let backup = bragnan_backups::make_now(&x.backups(), scope, Reason::BeforeUndo).await?;
        let mut tx = x.db.scoped(scope).await?;
        sqlx::query("UPDATE agent_imports SET undo_backup_id = $2 WHERE id = $1")
            .bind(id)
            .bind(backup)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
    }
    let mut tx = x.db.scoped(scope).await?;
    let taken = take_away(&mut tx, scope, id).await?;
    sqlx::query("UPDATE agent_imports SET status = 'undone', undone_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("agent_import"),
            target_id: Some(id.to_string()),
            metadata: json!({ "taken_away": taken }),
            ..AuditEntry::new("agent_import.undo", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    tracing::info!(import = %id, taken, "agent import undone");
    Ok(())
}

/// Waits for the reading to stop: it would learn from what is being taken away.
async fn reading_ended(x: &Imports, scope: Scope, id: Uuid) -> Result<(), Error> {
    let until = tokio::time::Instant::now() + PATIENCE;
    loop {
        let mut tx = x.db.scoped(scope).await?;
        let reading: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM runs r JOIN agent_imports i ON i.digest_conversation_id = r.conversation_id
                            WHERE i.id = $1 AND r.status IN ('queued', 'running'))",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        if !reading {
            return Ok(());
        }
        if tokio::time::Instant::now() >= until {
            return Err(Error::new(
                ErrorKind::Unavailable,
                "Bragnan is still reading this import.",
            ));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn ids(tx: &mut Tx, import: Uuid, kind: &str) -> Result<Vec<Uuid>, Error> {
    sqlx::query_scalar("SELECT object_id FROM agent_import_items WHERE import_id = $1 AND kind = $2")
        .bind(import)
        .bind(kind)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

async fn gone(tx: &mut Tx, sql: &'static str, ids: &[Uuid]) -> Result<u64, Error> {
    sqlx::query(sql)
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map(|r| r.rows_affected())
        .map_err(db_err)
}

/// A thing deleted by hand since is not one that fails.
fn if_there(r: Result<(), Error>) -> Result<u64, Error> {
    match r {
        Ok(()) => Ok(1),
        Err(e) if e.kind == ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

async fn take_away(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<u64, Error> {
    let mut n = 0;
    // What Bragnan learned from it first: it names its conversations and its documents.
    let (reading, since): (Option<Uuid>, time::OffsetDateTime) = sqlx::query_as(
        "SELECT digest_conversation_id, coalesce(started_at, created_at) FROM agent_imports WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    // The topics it went into: those that it made and that hold nothing else go too.
    let topics: Vec<Uuid> = sqlx::query_scalar(
        "SELECT context_id FROM agent_import_pieces WHERE import_id = $1 AND context_id IS NOT NULL
         UNION SELECT s.context_id FROM sources s JOIN agent_import_items i ON i.object_id = s.id
                WHERE i.import_id = $1 AND i.kind = 'document' AND s.context_id IS NOT NULL
         UNION SELECT c.context_id FROM conversations c JOIN agent_import_items i ON i.object_id = c.id
                WHERE i.import_id = $1 AND i.kind = 'conversation' AND c.context_id IS NOT NULL",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let documents = ids(tx, id, "document").await?;
    let learned = bragnan_memory::forget::take_back(tx, &documents, reading, since).await?;
    n += learned.sources + learned.items;

    let talks = ids(tx, id, "conversation").await?;
    n += gone(
        tx,
        "DELETE FROM conversations WHERE id = ANY ($1) AND user_id = app_user()",
        &talks,
    )
    .await?;
    if let Some(reading) = reading {
        gone(
            tx,
            "DELETE FROM conversations WHERE id = ANY ($1) AND user_id = app_user()",
            &[reading],
        )
        .await?;
    }
    let automations = ids(tx, id, "automation").await?;
    n += gone(
        tx,
        "DELETE FROM automations WHERE id = ANY ($1) AND user_id = app_user()",
        &automations,
    )
    .await?;
    let tasks = ids(tx, id, "task").await?;
    n += gone(tx, "DELETE FROM tasks WHERE id = ANY ($1)", &tasks).await?;
    // A task put in one of its lists since goes back to the inbox.
    let lists = ids(tx, id, "list").await?;
    n += gone(tx, "DELETE FROM task_lists WHERE id = ANY ($1)", &lists).await?;
    let skills = ids(tx, id, "skill").await?;
    n += gone(
        tx,
        "DELETE FROM skills WHERE id = ANY ($1) AND user_id = app_user()",
        &skills,
    )
    .await?;
    for p in ids(tx, id, "provider").await? {
        n += if_there(crate::providers::delete(tx, scope, p).await)?;
    }
    for s in ids(tx, id, "secret").await? {
        n += if_there(bragnan_vault::store::delete(tx, scope, s).await)?;
    }
    let files = ids(tx, id, "file").await?;
    n += bragnan_files::trash_many(tx, &files).await?;
    for t in topics {
        bragnan_memory::contexts::drop_if_empty(tx, t).await?;
    }
    // The same archive can be imported again: it finds nothing of its first time.
    gone(
        tx,
        "DELETE FROM agent_import_items WHERE import_id = ANY ($1)",
        &[id],
    )
    .await?;
    Ok(n)
}

/// The worker's side.
#[derive(Clone)]
pub struct Undoer(pub Imports);

impl Handler for Undoer {
    fn kind(&self) -> &'static str {
        UNDO_KIND
    }

    fn handle(&self, job: ClaimedJob, _ctx: JobContext) -> HandlerFuture {
        let this = Arc::new(self.clone());
        Box::pin(async move {
            let p: RunJob = serde_json::from_value(job.payload.clone())
                .map_err(|e| JobError::Permanent(format!("invalid import payload: {e}")))?;
            let scope = Scope {
                tenant_id: p.tenant_id,
                user_id: p.user_id,
            };
            let Err(e) = carry_out(&this.0, scope, p.import_id).await else {
                return Ok(());
            };
            tracing::warn!(import = %p.import_id, attempt = job.attempts, error = %e.message, "undoing an import stopped");
            if job.attempts < TRIES {
                return Err(JobError::Retryable(e.message));
            }
            let kept = async {
                let mut tx = this.0.db.scoped(scope).await?;
                sqlx::query(
                    "UPDATE agent_imports
                     SET status = CASE WHEN report->>'error' IS NULL THEN 'done' ELSE 'failed' END,
                         undone_at = NULL, undo_error = left($2, 300)
                     WHERE id = $1 AND status = 'undoing'",
                )
                .bind(p.import_id)
                .bind(&e.message)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
                tx.commit().await.map_err(db_err)
            };
            kept.await.map_err(|e: Error| JobError::Permanent(e.message))?;
            Err(JobError::Permanent(e.message))
        })
    }
}
