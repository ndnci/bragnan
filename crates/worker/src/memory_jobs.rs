//! Memory jobs (ADR-0011): document ingestion with isolated extraction, background embeddings,
//! and the sweep that catches up and switches search to a new embedding model atomically.

use std::process::{ExitCode, Stdio};
use std::time::Duration;

use bragnan_agent::memory::{
    EMBED_KIND, EmbedJob, Embedders, INGEST_KIND, IngestJob, SWEEP_KIND, request_embedding,
};
use bragnan_agent::scans::{self, Eyes, Unread};
use bragnan_db::{Scope, db_err, tries};
use bragnan_memory::embed;
use bragnan_memory::extract::{self, ExtractError, Extracted, Kind};
use bragnan_memory::ingest::{self, NotIndexed};
use bragnan_memory::pages::{self, Drawn, Look, Looked};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use bragnan_vault::Envelope;
use serde::Serialize;
use serde::de::DeserializeOwned;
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
pub fn extract_main(kind: &str) -> ExitCode {
    confined(kind, |kind, bytes| extract::extract(kind, &bytes))
}

/// `bragnan-worker pages <kind> <look>`: the same, for the pages of a document that has no text
/// (ADR-0160). `look` is a [`Look`] as JSON.
pub fn pages_main(kind: &str, look: &str) -> ExitCode {
    let Ok(look) = serde_json::from_str::<Look>(look) else {
        return ExitCode::from(2);
    };
    confined(kind, |kind, bytes| match kind {
        Kind::Pdf => pages::of_pdf(bytes, &look),
        Kind::Picture => match look {
            Look::Texts => Ok(Looked::Texts(vec![String::new()])),
            Look::Pages(_) => {
                let (made, _) =
                    bragnan_files::picture::fitted_from(&bytes, pages::SIDE, extract::MAX_INPUT_BYTES)
                        .map_err(|e| ExtractError::Unreadable(e.message))?;
                Ok(Looked::Pages(vec![Some(Drawn::new(
                    made.content_type,
                    &made.bytes,
                ))]))
            }
        },
        _ => Err(ExtractError::Unreadable("it has no pages to draw".into())),
    })
}

/// Reads stdin and answers on stdout, once the limits of this process are set.
fn confined<T: Serialize>(
    kind: &str,
    work: impl FnOnce(Kind, Vec<u8>) -> Result<T, ExtractError>,
) -> ExitCode {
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
            return ExitCode::from(3);
        }
    }
    let kind: Kind = match serde_json::from_value(serde_json::Value::String(kind.into())) {
        Ok(k) => k,
        Err(_) => return ExitCode::from(2),
    };
    let mut bytes = Vec::new();
    if std::io::Read::read_to_end(
        &mut std::io::Read::take(std::io::stdin(), extract::MAX_INPUT_BYTES as u64 + 1),
        &mut bytes,
    )
    .is_err()
    {
        return ExitCode::from(2);
    }
    match serde_json::to_writer(std::io::stdout(), &work(kind, bytes)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(2),
    }
}

pub use bragnan_agent::kept_folders::FOLDERS_KIND;

/// Folders of drives kept in the memory (ADR-0190). `on`: the switch of the instance.
pub struct Folders {
    pub on: bool,
    pub drives: std::sync::Arc<bragnan_drives::Service>,
}

impl Handler for Folders {
    fn kind(&self) -> &'static str {
        FOLDERS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let drives = self.on.then(|| self.drives.clone());
        Box::pin(async move {
            let Some(drives) = drives else { return Ok(()) };
            let read = bragnan_agent::kept_folders::sweep(ctx.db(), &drives)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if read > 0 {
                tracing::info!(documents = read, "folders kept in the memory");
            }
            Ok(())
        })
    }
}

/// How many documents are read at the same time: each may take [`EXTRACT_MEMORY_BYTES`] of what the
/// worker has.
static EXTRACTING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// The text of a document, extracted in a process of its own.
pub async fn extract_isolated(kind: Kind, bytes: &[u8]) -> Result<Extracted, ExtractError> {
    // The JSON result is bounded by the text limit (plus escaping).
    isolated("extract", kind, None, bytes, extract::MAX_TEXT_BYTES * 3).await
}

/// The most that the pictures of a few pages take, in base64.
const MAX_DRAWN_BYTES: usize = 32 * 1024 * 1024;

/// The pages of a document, looked at in a process of its own.
pub async fn pages_isolated(kind: Kind, bytes: &[u8], look: &Look) -> Result<Looked, ExtractError> {
    let look = serde_json::to_string(look)
        .map_err(|_| ExtractError::Unreadable("its pages could not be asked for".into()))?;
    let most = MAX_DRAWN_BYTES.max(extract::MAX_TEXT_BYTES * 3);
    isolated("pages", kind, Some(look), bytes, most).await
}

/// What reads scans and photos, where the instance allows it.
pub fn eyes(cfg: &bragnan_core::config::Config) -> Option<Eyes> {
    let draw: scans::Draw = std::sync::Arc::new(|kind, bytes, look| {
        Box::pin(async move { pages_isolated(kind, &bytes, &look).await })
    });
    cfg.features
        .has(scans::FEATURE)
        .then(|| Eyes::new(draw, cfg.mode))
}

/// Runs this same binary as a child that reads `bytes`, and returns its result.
async fn isolated<T: DeserializeOwned>(
    work: &str,
    kind: Kind,
    more: Option<String>,
    bytes: &[u8],
    most: usize,
) -> Result<T, ExtractError> {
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
        .arg(work)
        .arg(kind_arg)
        .args(more)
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
    let answer = async move {
        let writer = tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        });
        let mut out = Vec::new();
        let read = (&mut stdout).take(most as u64).read_to_end(&mut out).await;
        let _ = writer.await;
        let status = child.wait().await;
        (read, status, out)
    };
    match tokio::time::timeout(EXTRACT_TIMEOUT, answer).await {
        Err(_) => Err(unreadable("reading the document took too long")),
        Ok((Ok(_), Ok(status), out)) if status.success() => {
            serde_json::from_slice::<Result<T, ExtractError>>(&out)
                .map_err(|_| unreadable("the extractor returned an invalid result"))?
        }
        Ok(_) => Err(unreadable("the document could not be processed safely")),
    }
}

// ── Ingestion ───────────────────────────────────────────────────────────────

pub struct Ingest {
    pub envelope: Envelope,
    pub eyes: Option<Eyes>,
}

impl Handler for Ingest {
    fn kind(&self) -> &'static str {
        INGEST_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (envelope, eyes) = (self.envelope.clone(), self.eyes.clone());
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
            let found = match kind {
                Kind::Picture => Err(ExtractError::Empty),
                _ => extract_isolated(kind, &bytes).await,
            };
            let result = match eyes.filter(|_| scans::to_be_seen(kind, &found)) {
                Some(eyes) => match eyes
                    .read_alone(db, &envelope, scope, kind, bytes, &ctx.cancel)
                    .await
                {
                    Ok(text) => Ok(text),
                    // The worker stops: another one does it again.
                    Err(Unread::Cancelled) => return Err(retry("the worker is stopping")),
                    // What the file says as text is still true.
                    Err(why) => found.map_err(|_| NotIndexed {
                        code: why.code(),
                        error: why.to_string(),
                    }),
                },
                None => found.map_err(NotIndexed::from),
            };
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
        for k in [
            Kind::Text,
            Kind::Markdown,
            Kind::Html,
            Kind::Email,
            Kind::Pdf,
            Kind::Picture,
        ] {
            let s = serde_json::to_value(k).unwrap();
            let back: Kind = serde_json::from_value(s).unwrap();
            assert_eq!(back, k);
        }
    }
}
