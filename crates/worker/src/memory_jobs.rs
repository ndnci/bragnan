//! Memory jobs (ADR-0011): document ingestion with isolated extraction, background embeddings,
//! and the sweep that catches up and switches search to a new embedding model atomically.

use std::process::Stdio;
use std::time::Duration;

use bragnan_agent::memory::{
    EMBED_KIND, EmbedJob, Embedders, INGEST_KIND, IngestJob, SWEEP_KIND, request_embedding,
};
use bragnan_db::{Scope, db_err, tries};
use bragnan_memory::embed;
use bragnan_memory::extract::{self, ExtractError, Extracted, Kind};
use bragnan_memory::ingest;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Wall-clock limit of one extraction.
pub const EXTRACT_TIMEOUT: Duration = Duration::from_secs(90);
/// Limits the extractor applies to itself before reading anything.
pub const EXTRACT_CPU_SECONDS: u64 = 60;
pub const EXTRACT_MEMORY_BYTES: u64 = 1024 * 1024 * 1024;
/// Vectors computed per batch, and batches per job (the rest goes to the next job).
const EMBED_BATCH: i64 = 64;
const EMBED_BATCHES: usize = 20;

fn retry(e: impl std::fmt::Display) -> JobError {
    JobError::Retryable(e.to_string())
}

// ── Isolated extraction ─────────────────────────────────────────────────────

/// `bragnan-worker extract <kind>`: reads a document on stdin, writes the extraction result as
/// JSON on stdout. Runs in a child process with no environment (no database URL, no key file),
/// limited CPU time and memory, and no right to create files: a parser bug or a hostile document
/// can at worst kill this process.
pub fn extract_main(kind: &str) -> std::process::ExitCode {
    let limits = [
        (rlimit::Resource::CPU, EXTRACT_CPU_SECONDS),
        (rlimit::Resource::AS, EXTRACT_MEMORY_BYTES),
        (rlimit::Resource::FSIZE, 0),
        (rlimit::Resource::NOFILE, 16),
        (rlimit::Resource::CORE, 0),
    ];
    for (r, v) in limits {
        if r.set(v, v).is_err() {
            eprintln!("could not apply resource limits");
            return std::process::ExitCode::from(3);
        }
    }
    let kind: Kind = match serde_json::from_value(serde_json::Value::String(kind.into())) {
        Ok(k) => k,
        Err(_) => return std::process::ExitCode::from(2),
    };
    let mut bytes = Vec::new();
    if std::io::Read::read_to_end(
        &mut std::io::Read::take(std::io::stdin(), extract::MAX_INPUT_BYTES as u64 + 1),
        &mut bytes,
    )
    .is_err()
    {
        return std::process::ExitCode::from(2);
    }
    let result = extract::extract(kind, &bytes);
    match serde_json::to_writer(std::io::stdout(), &result) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::from(2),
    }
}

/// How many documents are read at the same time: each may take [`EXTRACT_MEMORY_BYTES`] of what the
/// worker has.
static EXTRACTING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// Runs the extractor in a child process (this same binary) and returns its result.
pub async fn extract_isolated(kind: Kind, bytes: &[u8]) -> Result<Extracted, ExtractError> {
    let unreadable = |m: &str| ExtractError::Unreadable(m.to_string());
    let _place = EXTRACTING
        .acquire()
        .await
        .map_err(|_| unreadable("the extractor is unavailable"))?;
    let exe = std::env::current_exe().map_err(|_| unreadable("the extractor is unavailable"))?;
    let kind_arg = serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .ok_or_else(|| unreadable("unknown document kind"))?;
    let mut child = tokio::process::Command::new(exe)
        .arg("extract")
        .arg(kind_arg)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| unreadable("the extractor could not start"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| unreadable("the extractor could not start"))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| unreadable("the extractor could not start"))?;
    let input = bytes.to_vec();
    let work = async move {
        let writer = tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        });
        let mut out = Vec::new();
        // The JSON result is bounded by the text limit (plus escaping).
        let read = (&mut stdout)
            .take((extract::MAX_TEXT_BYTES * 3) as u64)
            .read_to_end(&mut out)
            .await;
        let _ = writer.await;
        let status = child.wait().await;
        (read, status, out)
    };
    match tokio::time::timeout(EXTRACT_TIMEOUT, work).await {
        Err(_) => Err(unreadable("reading the document took too long")),
        Ok((Ok(_), Ok(status), out)) if status.success() => {
            serde_json::from_slice::<Result<Extracted, ExtractError>>(&out)
                .map_err(|_| unreadable("the extractor returned an invalid result"))?
        }
        Ok(_) => Err(unreadable("the document could not be processed safely")),
    }
}

// ── Ingestion ───────────────────────────────────────────────────────────────

pub struct Ingest;

impl Handler for Ingest {
    fn kind(&self) -> &'static str {
        INGEST_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(async move {
            let p: IngestJob = serde_json::from_value(job.payload.clone())
                .map_err(|e| JobError::Permanent(format!("invalid ingest payload: {e}")))?;
            let scope = Scope {
                tenant_id: p.tenant_id,
                user_id: p.user_id,
            };
            let db = ctx.db();
            let mut tx = db.scoped(scope).await.map_err(retry)?;
            let (kind, bytes) = match ingest::raw(&mut tx, p.source_id).await {
                Ok(r) => r,
                // Deleted meanwhile: nothing to do.
                Err(e) if e.kind == bragnan_core::error::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(retry(e)),
            };
            tx.commit().await.map_err(|e| retry(db_err(e)))?;
            let result = extract_isolated(kind, &bytes).await;
            let mut tx = db.scoped(scope).await.map_err(retry)?;
            let src = ingest::index(&mut tx, scope, p.source_id, result)
                .await
                .map_err(retry)?;
            request_embedding(&mut tx, scope).await.map_err(retry)?;
            tx.commit().await.map_err(|e| retry(db_err(e)))?;
            tracing::info!(source_id = %p.source_id, status = %src.status, "document indexed");
            Ok(())
        })
    }
}

// ── Embeddings ──────────────────────────────────────────────────────────────

pub struct Embed {
    pub embedders: Embedders,
}

impl Handler for Embed {
    fn kind(&self) -> &'static str {
        EMBED_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let embedders = self.embedders.clone();
        Box::pin(async move {
            let p: EmbedJob = serde_json::from_value(job.payload.clone())
                .map_err(|e| JobError::Permanent(format!("invalid embed payload: {e}")))?;
            let scope = Scope {
                tenant_id: p.tenant_id,
                user_id: p.user_id,
            };
            let db = ctx.db();
            let Some(embedder) = embedders.configured(db, scope).await else {
                return Ok(()); // off or unavailable: search uses words only
            };
            // Counted before the work: a model too large for this server takes the worker down with it.
            let key = tried(p.user_id);
            tries::begin(db.system(), &key, tries::PATIENT)
                .await
                .map_err(retry)?;
            let (mut total, mut refused) = (0, 0);
            for _ in 0..EMBED_BATCHES {
                if ctx.cancel.is_cancelled() {
                    break;
                }
                let mut tx = db.scoped(scope).await.map_err(retry)?;
                let done = match embed::embed_some(&mut tx, embedder.as_ref(), EMBED_BATCH).await {
                    Ok(done) => done,
                    Err(e) => {
                        tries::explain(db.system(), &key, &e.message)
                            .await
                            .map_err(retry)?;
                        return Err(retry(e));
                    }
                };
                tx.commit().await.map_err(|e| retry(db_err(e)))?;
                total += done.written;
                refused = done.refused;
                if done.written == 0 {
                    break;
                }
            }
            // The refused ones stay to be done: the sweep asks for them less and less, then no more.
            if refused > 0 {
                tries::explain(db.system(), &key, &format!("the model refuses {refused} texts")).await
            } else {
                tries::worked(db.system(), &key).await
            }
            .map_err(retry)?;
            if total > 0 {
                tracing::debug!(vectors = total, "embeddings computed");
            }
            embed::activate_if_covered(db.system(), embedder.model())
                .await
                .map_err(retry)?;
            Ok(())
        })
    }
}

/// What is counted when the texts of somebody cannot be embedded.
fn tried(user: uuid::Uuid) -> String {
    format!("embed:{user}")
}

// ── Sweep ───────────────────────────────────────────────────────────────────

/// Finds users whose texts lack vectors for the configured model and queues their embedding
/// (after a model change, a restart, or a request that fell between two jobs).
pub struct Sweep {
    pub embedders: Embedders,
}

impl Handler for Sweep {
    fn kind(&self) -> &'static str {
        SWEEP_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let embedders = self.embedders.clone();
        Box::pin(async move {
            let db = ctx.db();
            // The settings and the provider are read in the scope of any user (shared rows).
            let any: Option<(uuid::Uuid, uuid::Uuid)> = bragnan_db::sqlx::query_as(
                "SELECT tenant_id, id FROM users WHERE disabled_at IS NULL ORDER BY created_at LIMIT 1",
            )
            .fetch_optional(db.system())
            .await
            .map_err(|e| retry(db_err(e)))?;
            let Some((tenant_id, user_id)) = any else {
                return Ok(());
            };
            let Some(embedder) = embedders.configured(db, Scope { tenant_id, user_id }).await else {
                return Ok(());
            };
            let users = embed::users_missing(db.system(), embedder.model(), 1000)
                .await
                .map_err(retry)?;
            let queue = Queue::new(db.clone());
            // Those whose embedding fails wait longer and longer (ADR-0127); a new text of theirs asks
            // for itself.
            let keys: Vec<String> = users.iter().map(|(_, u)| tried(*u)).collect();
            let held = tries::held(db.system(), &keys).await.map_err(retry)?;
            for (tenant_id, user_id) in &users {
                if held.contains(&tried(*user_id)) {
                    continue;
                }
                let job = NewJob::new(
                    bragnan_agent::memory::MEMORY_QUEUE,
                    EMBED_KIND,
                    serde_json::json!(EmbedJob {
                        tenant_id: *tenant_id,
                        user_id: *user_id
                    }),
                )
                .tenant(*tenant_id)
                .idempotency_key(format!(
                    "memory.embed:{user_id}:sweep:{}",
                    time::OffsetDateTime::now_utc().unix_timestamp() / 120
                ));
                queue.enqueue(job).await.map_err(retry)?;
            }
            if users.is_empty() {
                embed::activate_if_covered(db.system(), embedder.model())
                    .await
                    .map_err(retry)?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn kinds_round_trip_as_arguments() {
        for k in [Kind::Text, Kind::Markdown, Kind::Html, Kind::Email, Kind::Pdf] {
            let s = serde_json::to_value(k).unwrap();
            let back: Kind = serde_json::from_value(s).unwrap();
            assert_eq!(back, k);
        }
    }
}
