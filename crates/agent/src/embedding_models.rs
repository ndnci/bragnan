//! Installing and removing the models memory search runs on this server (ADR-0062).
//!
//! An administrator asks in the app, the worker downloads: one job per model, whoever asks and
//! however many times. The files and their checks are in [`bragnan_memory::local_models`]; here
//! are the jobs, what they say to the app, and the rule that the model in use stays.

use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_db::{Db, Tx, db_err, sqlx};
use bragnan_memory::local_models::{self, InstallError, Machine, Store};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::memory::{Embedders, EmbeddingSettings, MEMORY_QUEUE, SWEEP_KIND};

/// The job that installs a model: payload `{"model": id}`.
pub const INSTALL_KIND: &str = "memory.install_model";
const ATTEMPTS: i32 = 3;
/// A worker that has not reported for this long is considered stopped (as in the Health center).
const WORKER_SILENCE_SECONDS: i64 = 60;

// ── The worker's machine ────────────────────────────────────────────────────

/// What the worker says about itself: it runs the models, so its machine counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerMachine {
    /// `Err` holds `build` or `library` (see [`local_models::engine`]).
    pub engine: Result<(), &'static str>,
    pub cores: u32,
    pub memory_mb: u64,
}

/// Sent by the worker with every sign of life ([`bragnan_queue::WorkerConfig::machine`]).
pub fn machine_report(store: &Store) -> Value {
    let m = Machine::read(store.dir());
    json!({
        "local_models": local_models::engine().map_or_else(|why| why, |()| "ready"),
        "cores": m.cores,
        "memory_mb": m.memory_mb,
    })
}

/// The machine of the worker that reported last, `None` when none is running.
pub async fn worker_machine(db: &Db) -> Option<WorkerMachine> {
    let v: Value = sqlx::query_scalar(
        "SELECT machine FROM worker_heartbeats
         WHERE last_seen_at > now() - $1 * interval '1 second' AND $2 = ANY(queues)
         ORDER BY last_seen_at DESC LIMIT 1",
    )
    .bind(WORKER_SILENCE_SECONDS)
    .bind(MEMORY_QUEUE)
    .fetch_optional(db.system())
    .await
    .ok()
    .flatten()?;
    Some(WorkerMachine {
        engine: match v["local_models"].as_str() {
            Some("ready") => Ok(()),
            Some("library") => Err("library"),
            _ => Err("build"),
        },
        cores: v["cores"]
            .as_u64()
            .and_then(|c| u32::try_from(c).ok())
            .unwrap_or(1),
        memory_mb: v["memory_mb"].as_u64().unwrap_or(0),
    })
}

// ── Asking ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// In the queue, or between two tries.
    Waiting,
    Downloading,
    Failed,
}

/// The last installation asked for a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub job: Uuid,
    pub model: String,
    pub step: Step,
    /// Why it failed: a code of [`InstallError::code`], `stopped` or `other`.
    pub error: Option<String>,
}

fn error_code(stored: &str) -> &str {
    if stored.starts_with("lease expired") {
        return "stopped";
    }
    match stored.split_once(": ") {
        Some((code, _)) if !code.contains(' ') => code,
        _ => "other",
    }
}

/// The last installation of each model during the past week, unless it worked or was cancelled.
pub async fn attempts<'e>(
    db: impl sqlx::Executor<'e, Database = sqlx::Postgres>,
) -> Result<Vec<Attempt>, Error> {
    let rows: Vec<(Uuid, String, String, Option<String>)> = sqlx::query_as(
        "SELECT DISTINCT ON (payload->>'model') id, payload->>'model', status::text, last_error
           FROM jobs WHERE kind = $1 AND created_at > now() - interval '7 days'
          ORDER BY payload->>'model', created_at DESC, id DESC",
    )
    .bind(INSTALL_KIND)
    .fetch_all(db)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .filter_map(|(job, model, status, error)| {
            let step = match status.as_str() {
                "queued" => Step::Waiting,
                "running" => Step::Downloading,
                "dead" => Step::Failed,
                _ => return None,
            };
            Some(Attempt {
                job,
                model,
                error: (step == Step::Failed)
                    .then(|| error_code(error.as_deref().unwrap_or_default()).to_owned()),
                step,
            })
        })
        .collect())
}

/// One at a time, across the API, the worker and the command line: what is installed, what is in
/// use and what is being installed stay consistent with each other. Held until `tx` ends.
pub async fn lock(tx: &mut Tx) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('bragnan.embedding_models', 0))")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Asks the worker to install a model of the catalog. Returns whether this call started it:
/// asking again while it waits or downloads changes nothing.
pub async fn request(db: &Db, store: &Store, id: &str) -> Result<bool, Error> {
    let m = store.catalog().get(id).ok_or_else(Error::not_found)?;
    let mut tx = db.system().begin().await.map_err(db_err)?;
    lock(&mut tx).await?;
    if store.version(id).as_deref() == Some(m.version.as_str()) {
        return Ok(false);
    }
    let running = attempts(&mut *tx)
        .await?
        .iter()
        .any(|a| a.model == id && a.step != Step::Failed);
    if running {
        return Ok(false);
    }
    let job = NewJob::new(MEMORY_QUEUE, INSTALL_KIND, json!({ "model": id })).max_attempts(ATTEMPTS);
    Queue::enqueue_in(&mut tx, job).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(true)
}

/// Stops an installation. The worker notices within seconds and deletes what it had received.
pub async fn cancel(db: &Db, id: &str) -> Result<bool, Error> {
    let done = sqlx::query(
        "UPDATE jobs SET status = 'cancelled', finished_at = now(), updated_at = now(),
                locked_by = NULL, lease_expires_at = NULL
         WHERE kind = $1 AND payload->>'model' = $2 AND status IN ('queued', 'running')",
    )
    .bind(INSTALL_KIND)
    .bind(id)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    Ok(done.rows_affected() > 0)
}

/// Deletes an installed model, unless memory search uses it or it is being installed.
pub async fn remove(db: &Db, store: &Store, name: &str) -> Result<(), Error> {
    if store.version(name).is_none() {
        return Err(Error::not_found());
    }
    let mut tx = db.system().begin().await.map_err(db_err)?;
    lock(&mut tx).await?;
    if crate::memory::settings(&mut tx).await?.local_model() == Some(name) {
        return Err(Error::field("model", "model_in_use"));
    }
    if attempts(&mut *tx)
        .await?
        .iter()
        .any(|a| a.model == name && a.step != Step::Failed)
    {
        return Err(Error::field("model", "model_installing"));
    }
    store.remove(name).await.map_err(Error::internal)?;
    tx.commit().await.map_err(db_err)
}

/// Memory search has a model it can use (a provider, or an installed one): another installation
/// does not change that. Without one, the next model installed is taken at once.
pub fn has_model(s: &EmbeddingSettings, store: &Store) -> bool {
    s.mode == "provider" || s.local_model().is_some_and(|m| store.version(m).is_some())
}

/// Once a model is in place: memory search takes it when it had none (a provider or another
/// installed model stays), and texts that have no vector for it get one.
pub async fn installed(db: &Db, store: &Store, name: &str) -> Result<(), Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    lock(&mut tx).await?;
    let s = crate::memory::settings(&mut tx).await?;
    if !has_model(&s, store) {
        sqlx::query(
            "UPDATE instance_settings SET embedding_mode = 'local', embedding_model = $1,
                    embedding_provider_id = NULL, updated_at = now()",
        )
        .bind(name)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }
    let sweep = NewJob::new(MEMORY_QUEUE, SWEEP_KIND, json!({})).max_attempts(2);
    Queue::enqueue_in(&mut tx, sweep).await?;
    tx.commit().await.map_err(db_err)
}

// ── Doing ───────────────────────────────────────────────────────────────────

/// Downloads and installs a model in the worker.
pub struct Install {
    pub embedders: Embedders,
}

/// Returns once an administrator cancelled the job.
async fn cancelled(db: &Db, job: Uuid) {
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let status: Result<Option<String>, _> =
            sqlx::query_scalar("SELECT status::text FROM jobs WHERE id = $1")
                .bind(job)
                .fetch_optional(db.system())
                .await;
        if matches!(status.as_ref().map(|s| s.as_deref()), Ok(Some("cancelled"))) {
            return;
        }
    }
}

impl Handler for Install {
    fn kind(&self) -> &'static str {
        INSTALL_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let embedders = self.embedders.clone();
        Box::pin(async move {
            let (db, store) = (ctx.db(), embedders.store());
            let id = job.payload["model"].as_str().unwrap_or_default().to_owned();
            let result = tokio::select! {
                r = store.install(&id, embedders.download_policy()) => r,
                () = cancelled(db, job.id) => {
                    let _ = store.discard(&id).await;
                    tracing::info!(model = %id, "installation of a memory search model cancelled");
                    return Ok(());
                }
                // Shutting down: the next worker goes on from the files that are complete.
                () = ctx.cancel.cancelled() => return Err(JobError::Retryable("stopped: the worker stopped".into())),
            };
            match result {
                Ok(()) => {
                    tracing::info!(model = %id, "memory search model installed");
                    installed(db, store, &id)
                        .await
                        .map_err(|e| JobError::Retryable(format!("other: {}", e.message)))
                }
                Err(e) => {
                    let message = format!("{}: {e}", e.code());
                    if e.retryable() && job.attempts < job.max_attempts {
                        return Err(JobError::Retryable(message));
                    }
                    if e != InstallError::Busy {
                        let _ = store.discard(&id).await;
                    }
                    Err(JobError::Permanent(message))
                }
            }
        })
    }
}

/// Deletes what installations nobody will finish left on the disk (a worker stopped for good in
/// the middle of one, then the job expired). Run when the worker starts.
pub async fn clean(db: &Db, store: &Store) -> Result<(), Error> {
    let unfinished = store.unfinished();
    if unfinished.is_empty() {
        return Ok(());
    }
    let live = attempts(db.system()).await?;
    for name in unfinished {
        if !live.iter().any(|a| a.model == name && a.step != Step::Failed) {
            tracing::info!(model = %name, "deleting an unfinished model installation");
            let _ = store.discard_if_idle(&name);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_errors_become_codes() {
        for (stored, code) in [
            ("checksum: the file model.onnx is not the one", "checksum"),
            ("stopped: the worker stopped", "stopped"),
            ("lease expired (worker stopped or crashed)", "stopped"),
            ("handler panicked: task 12 panicked", "other"),
            ("", "other"),
        ] {
            assert_eq!(error_code(stored), code, "{stored}");
        }
    }
}
