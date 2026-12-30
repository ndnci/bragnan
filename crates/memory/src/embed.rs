//! Embeddings.
//!
//! An [`Embedder`] turns texts into vectors. Three kinds exist:
//! - local (feature `local-embeddings`): a model run on this machine's CPU with ONNX Runtime; an
//!   administrator installs its files from the app (see [`crate::local_models`]);
//! - provider: a configured model provider's embedding endpoint (local providers by default; a
//!   remote one only when an administrator allows private content to leave the instance);
//! - the hashed bag-of-words embedder, for test and demo modes only.
//!
//! Vectors are stored per target and model id (which includes the model version), and reused by
//! content hash: identical text is never embedded twice for the same model.

use std::sync::Arc;

use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_providers::{BoxFuture, ChatProvider, EmbedRequest};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedKind {
    /// A search query.
    Query,
    /// Stored content (chunks, memory items, contexts).
    Passage,
}

pub trait Embedder: Send + Sync {
    /// Stored with every vector: provider or engine, model name and version.
    fn model(&self) -> &str;
    fn dim(&self) -> usize;
    /// Runs on this machine or the local network.
    fn local(&self) -> bool;
    /// Largest batch per call.
    fn max_batch(&self) -> usize {
        32
    }
    fn embed<'a>(
        &'a self,
        texts: Vec<String>,
        kind: EmbedKind,
    ) -> BoxFuture<'a, Result<Vec<Vec<f32>>, Error>>;
}

pub type SharedEmbedder = Arc<dyn Embedder>;

/// E5-family models expect "query: " and "passage: " prefixes.
fn prefixed(model: &str, texts: Vec<String>, kind: EmbedKind) -> Vec<String> {
    if !model.to_ascii_lowercase().contains("e5") {
        return texts;
    }
    let p = match kind {
        EmbedKind::Query => "query: ",
        EmbedKind::Passage => "passage: ",
    };
    texts.into_iter().map(|t| format!("{p}{t}")).collect()
}

fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
    v
}

fn unavailable(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::Unavailable, msg)
}

// ── Provider ────────────────────────────────────────────────────────────────

/// A configured model provider's embedding endpoint.
pub struct ProviderEmbedder {
    provider: Box<dyn ChatProvider>,
    remote_model: String,
    id: String,
    dim: usize,
    local: bool,
}

impl ProviderEmbedder {
    /// Learns the dimension with one short call.
    pub async fn connect(
        provider: Box<dyn ChatProvider>,
        provider_id: Uuid,
        model: String,
        local: bool,
    ) -> Result<Self, Error> {
        let probe = provider
            .embed(EmbedRequest {
                model: model.clone(),
                inputs: vec!["dimension probe".into()],
            })
            .await
            .map_err(|e| unavailable(format!("The embedding model is not reachable: {e}")))?;
        let dim = probe.vectors.first().map(Vec::len).unwrap_or(0);
        if dim == 0 || dim > 4096 {
            return Err(unavailable("The embedding model returned an unusable vector."));
        }
        Ok(Self {
            id: format!("provider:{provider_id}:{model}"),
            provider,
            remote_model: model,
            dim,
            local,
        })
    }
}

impl Embedder for ProviderEmbedder {
    fn model(&self) -> &str {
        &self.id
    }
    fn dim(&self) -> usize {
        self.dim
    }
    fn local(&self) -> bool {
        self.local
    }
    fn embed<'a>(
        &'a self,
        texts: Vec<String>,
        kind: EmbedKind,
    ) -> BoxFuture<'a, Result<Vec<Vec<f32>>, Error>> {
        Box::pin(async move {
            let out = self
                .provider
                .embed(EmbedRequest {
                    model: self.remote_model.clone(),
                    inputs: prefixed(&self.remote_model, texts, kind),
                })
                .await
                .map_err(|e| unavailable(format!("Embedding failed: {e}")))?;
            if out.vectors.iter().any(|v| v.len() != self.dim) {
                return Err(unavailable("The embedding model changed its dimension."));
            }
            Ok(out.vectors.into_iter().map(normalize).collect())
        })
    }
}

// ── One question ahead ──────────────────────────────────────────────────────

/// An embedder that already knows the vector of one question.
struct Ahead {
    inner: SharedEmbedder,
    text: String,
    vector: Vec<f32>,
}

/// Computes the vector of `text` as a question now, so that nobody waits for the model while
/// holding a database transaction. `None` when the model fails: search then uses words only.
pub async fn ahead(inner: SharedEmbedder, text: &str) -> Option<SharedEmbedder> {
    match inner.embed(vec![text.to_owned()], EmbedKind::Query).await {
        Ok(mut v) => Some(Arc::new(Ahead {
            vector: v.pop()?,
            text: text.to_owned(),
            inner,
        })),
        Err(e) => {
            tracing::warn!(error = %e.message, "query embedding failed; words only");
            None
        }
    }
}

impl Embedder for Ahead {
    fn model(&self) -> &str {
        self.inner.model()
    }
    fn dim(&self) -> usize {
        self.vector.len()
    }
    fn local(&self) -> bool {
        self.inner.local()
    }
    fn max_batch(&self) -> usize {
        self.inner.max_batch()
    }
    fn embed<'a>(
        &'a self,
        texts: Vec<String>,
        kind: EmbedKind,
    ) -> BoxFuture<'a, Result<Vec<Vec<f32>>, Error>> {
        if kind == EmbedKind::Query && texts.len() == 1 && texts[0] == self.text {
            let v = self.vector.clone();
            return Box::pin(async move { Ok(vec![v]) });
        }
        self.inner.embed(texts, kind)
    }
}

// ── Test / demo ─────────────────────────────────────────────────────────────

/// Hashed bag of words (exact word overlap only). Test and demo modes only: it is not a semantic
/// model and must never back a real instance.
pub struct HashEmbedder;

impl HashEmbedder {
    pub const MODEL: &'static str = "test:hashed-bow@1";

    pub fn new(mode: Mode) -> Option<Self> {
        mode.allows_fake_providers().then_some(Self)
    }
}

impl Embedder for HashEmbedder {
    fn model(&self) -> &str {
        Self::MODEL
    }
    fn dim(&self) -> usize {
        bragnan_providers::fake::EMBEDDING_DIM
    }
    fn local(&self) -> bool {
        true
    }
    fn embed<'a>(
        &'a self,
        texts: Vec<String>,
        _kind: EmbedKind,
    ) -> BoxFuture<'a, Result<Vec<Vec<f32>>, Error>> {
        Box::pin(async move {
            Ok(texts
                .iter()
                .map(|t| bragnan_providers::fake::embed_text(t))
                .collect())
        })
    }
}

// ── Local (ONNX) ────────────────────────────────────────────────────────────

#[cfg(feature = "local-embeddings")]
pub use local::LocalEmbedder;

#[cfg(feature = "local-embeddings")]
mod local {
    use std::path::Path;
    use std::sync::Mutex;

    use fastembed::{
        AutoDevicePolicy, InitOptionsUserDefined, Pooling, TextEmbedding, TokenizerFiles,
        UserDefinedEmbeddingModel,
    };

    use super::*;
    use crate::local_models::FILES;

    /// How many texts the model reads at once. A larger batch is no faster on a processor and needs much
    /// more memory: every text takes the room of the longest one.
    const BATCH: usize = 4;

    pub struct LocalEmbedder {
        engine: Arc<Mutex<TextEmbedding>>,
        id: String,
        dim: usize,
    }

    impl LocalEmbedder {
        /// Loads `dir` (see [`FILES`]), which takes seconds. `name` and `version` identify the
        /// model in stored vectors.
        pub fn load(dir: &Path, name: &str, version: &str) -> Result<Self, Error> {
            crate::local_models::engine().map_err(|_| unavailable("This server cannot run local models."))?;
            let read = |f: &str| {
                std::fs::read(dir.join(f))
                    .map_err(|e| unavailable(format!("Local embedding model file {f} is missing: {e}")))
            };
            let model = UserDefinedEmbeddingModel::new(
                read(FILES[0])?,
                TokenizerFiles {
                    tokenizer_file: read(FILES[1])?,
                    config_file: read(FILES[2])?,
                    special_tokens_map_file: read(FILES[3])?,
                    tokenizer_config_file: read(FILES[4])?,
                },
            )
            .with_pooling(Pooling::Mean);
            // Four threads at most, asleep between two texts, and no memory kept for the next one:
            // the model shares the machine with everything else.
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
            let options = InitOptionsUserDefined::default()
                .with_intra_threads(threads)
                .with_auto_device(AutoDevicePolicy::PreferCPU)
                .with_session_config("session.intra_op.allow_spinning", "0")
                .with_session_config("session.enable_cpu_mem_arena", "0");
            let mut engine = TextEmbedding::try_new_from_user_defined(model, options)
                .map_err(|e| unavailable(format!("The local embedding model could not start: {e}")))?;
            let probe = engine
                .embed(vec!["passage: dimension probe"], None)
                .map_err(|e| unavailable(format!("The local embedding model failed: {e}")))?;
            let dim = probe.first().map(Vec::len).unwrap_or(0);
            if dim == 0 {
                return Err(unavailable("The local embedding model returned an empty vector."));
            }
            Ok(Self {
                engine: Arc::new(Mutex::new(engine)),
                id: format!("local:{name}@{version}"),
                dim,
            })
        }
    }

    impl Embedder for LocalEmbedder {
        fn model(&self) -> &str {
            &self.id
        }
        fn dim(&self) -> usize {
            self.dim
        }
        fn local(&self) -> bool {
            true
        }
        fn max_batch(&self) -> usize {
            BATCH
        }
        fn embed<'a>(
            &'a self,
            texts: Vec<String>,
            kind: EmbedKind,
        ) -> BoxFuture<'a, Result<Vec<Vec<f32>>, Error>> {
            let engine = self.engine.clone();
            let texts = prefixed(&self.id, texts, kind);
            Box::pin(async move {
                tokio::task::spawn_blocking(move || {
                    let mut e = engine
                        .lock()
                        .map_err(|_| unavailable("The local embedding model crashed."))?;
                    // Whatever the caller sends: left to itself, the library reads 256 texts at once, which
                    // takes more memory than the worker has.
                    e.embed(texts, Some(BATCH))
                        .map(|v| v.into_iter().map(normalize).collect())
                        .map_err(|e| unavailable(format!("Local embedding failed: {e}")))
                })
                .await
                .map_err(|_| unavailable("The local embedding model crashed."))?
            })
        }
    }
}

// ── Storage ─────────────────────────────────────────────────────────────────

/// `[a,b,c]`, the text form pgvector accepts.
pub fn to_sql(v: &[f32]) -> String {
    let mut s = String::with_capacity(v.len() * 10 + 2);
    s.push('[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{x}"));
    }
    s.push(']');
    s
}

pub fn from_sql(s: &str) -> Vec<f32> {
    s.trim_matches(['[', ']'])
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect()
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Chunk,
    Memory,
    Context,
    /// A past message, found again by its meaning (ADR-0095). Never waited for: search uses a new
    /// model as soon as everything else has its vectors.
    Message,
}

impl Target {
    pub fn as_str(self) -> &'static str {
        match self {
            Target::Chunk => "chunk",
            Target::Memory => "memory",
            Target::Context => "context",
            Target::Message => "message",
        }
    }
}

/// One text waiting for a vector.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Pending {
    pub target_id: Uuid,
    pub workspace_id: Uuid,
    pub text: String,
    pub content_hash: String,
    pub shared: bool,
}

/// The caller's messages without a vector, the latest first. Not those of private mode, nor what
/// the agent writes to itself while it reads something. Their first 4,000 characters: what a model
/// reads at once.
const MESSAGES: &str = "
    SELECT m.id AS target_id, c.workspace_id, left(m.content, 4000) AS text,
           encode(sha256(convert_to(left(m.content, 4000), 'UTF8')), 'hex') AS content_hash, false AS shared
    FROM messages m JOIN conversations c ON c.id = m.conversation_id
    WHERE m.user_id = app_user() AND NOT m.ephemeral AND m.role IN ('user', 'agent') AND char_length(m.content) >= 20
      AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.id = m.run_id AND (r.trigger IN ('import', 'learning', 'teaching', 'reading', 'memory')
                             OR (r.trigger = 'system' AND r.parent_run_id IS NULL)))
      AND NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.target_kind = 'message' AND e.target_id = m.id AND e.model = $1)
    ORDER BY m.created_at DESC LIMIT $2";

/// Texts of `target` without a vector for `model` (at most `limit`), in the caller's scope.
pub async fn pending(tx: &mut Tx, target: Target, model: &str, limit: i64) -> Result<Vec<Pending>, Error> {
    let sql = match target {
        Target::Chunk => {
            "SELECT c.id AS target_id, c.workspace_id, coalesce(c.heading || E'\\n', '') || c.content AS text,
                    c.content_hash, c.shared
             FROM chunks c
             WHERE c.user_id = app_user()
               AND NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.target_kind = 'chunk' AND e.target_id = c.id AND e.model = $1)
             ORDER BY c.created_at LIMIT $2"
        }
        Target::Memory => {
            "SELECT m.id AS target_id, m.workspace_id, m.content AS text, m.content_hash, m.shared
             FROM memory_items m
             WHERE m.user_id = app_user() AND m.superseded_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.target_kind = 'memory' AND e.target_id = m.id AND e.model = $1)
             ORDER BY m.created_at LIMIT $2"
        }
        Target::Context => {
            // Contexts are re-embedded when their text changes (hash differs).
            "SELECT c.id AS target_id, c.workspace_id,
                    c.title || E'\\n' || coalesce(c.summary, '') || E'\\n' || right(c.keywords, 1500) AS text,
                    encode(sha256(convert_to(c.title || coalesce(c.summary, '') || right(c.keywords, 1500), 'UTF8')), 'hex') AS content_hash,
                    false AS shared
             FROM contexts c
             WHERE c.user_id = app_user() AND c.merged_into IS NULL AND c.archived_at IS NULL
               AND NOT EXISTS (
                   SELECT 1 FROM embeddings e WHERE e.target_kind = 'context' AND e.target_id = c.id AND e.model = $1
                     AND e.content_hash = encode(sha256(convert_to(c.title || coalesce(c.summary, '') || right(c.keywords, 1500), 'UTF8')), 'hex'))
             ORDER BY c.last_active_at DESC LIMIT $2"
        }
        Target::Message => MESSAGES,
    };
    sqlx::query_as::<_, Pending>(sql)
        .bind(model)
        .bind(limit)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// The vectors of several texts. When the model refuses them together, each is tried alone: one text it
/// cannot take must not keep the others waiting. An error when it takes none.
async fn passages(embedder: &dyn Embedder, texts: Vec<String>) -> Result<Vec<Option<Vec<f32>>>, Error> {
    let together = embedder.embed(texts.clone(), EmbedKind::Passage).await;
    let why = match together {
        Ok(v) => return Ok(v.into_iter().map(Some).collect()),
        Err(e) => e,
    };
    if texts.len() == 1 {
        return Err(why);
    }
    let mut out = Vec::with_capacity(texts.len());
    for (n, text) in texts.into_iter().enumerate() {
        let one = embedder.embed(vec![text], EmbedKind::Passage).await;
        out.push(one.ok().and_then(|mut v| v.pop()));
        // The model itself does not answer: no need to ask for all of them.
        if n == 2 && out.iter().all(Option::is_none) {
            return Err(why);
        }
    }
    let refused = out.iter().filter(|v| v.is_none()).count();
    if refused == out.len() {
        return Err(why);
    }
    tracing::warn!(refused, error = %why.message, "texts the embedding model refuses");
    Ok(out)
}

/// Embeds and stores vectors for up to `limit` pending texts of each kind. Identical content
/// already embedded with the same model (by this user or shared with them) is copied, not
/// recomputed. Returns how many vectors were written.
pub async fn embed_pending(tx: &mut Tx, embedder: &dyn Embedder, limit: i64) -> Result<usize, Error> {
    Ok(embed_some(tx, embedder, limit).await?.written)
}

/// What [`embed_some`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Embedded {
    pub written: usize,
    /// Texts the model does not take: they are still pending, and count as a failure of the whole.
    pub refused: usize,
}

/// [`embed_pending`], with the texts that were refused.
pub async fn embed_some(tx: &mut Tx, embedder: &dyn Embedder, limit: i64) -> Result<Embedded, Error> {
    let (mut written, mut refused) = (0, 0);
    for target in [Target::Memory, Target::Context, Target::Chunk, Target::Message] {
        // Past messages come last: they may be many, and nothing waits for them.
        if target == Target::Message && written > 0 {
            break;
        }
        let items = pending(tx, target, embedder.model(), limit).await?;
        if items.is_empty() {
            continue;
        }
        // Cache by content hash.
        let hashes: Vec<String> = items.iter().map(|p| p.content_hash.clone()).collect();
        let cached: Vec<(String, String)> = sqlx::query_as(
            "SELECT DISTINCT ON (content_hash) content_hash, embedding::text FROM embeddings
             WHERE model = $1 AND content_hash = ANY($2)",
        )
        .bind(embedder.model())
        .bind(&hashes)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        let cache: std::collections::HashMap<String, Vec<f32>> =
            cached.into_iter().map(|(h, v)| (h, from_sql(&v))).collect();

        let mut vectors: Vec<Option<Vec<f32>>> = items
            .iter()
            .map(|p| cache.get(&p.content_hash).cloned())
            .collect();
        let missing: Vec<usize> = (0..items.len()).filter(|i| vectors[*i].is_none()).collect();
        for batch in missing.chunks(embedder.max_batch()) {
            // Credentials never reach an embedding model or a vector.
            let texts = batch
                .iter()
                .map(|i| bragnan_core::redact::mask_secret_lines(&items[*i].text).into_owned())
                .collect();
            for (i, v) in batch.iter().zip(passages(embedder, texts).await?) {
                vectors[*i] = v;
            }
        }
        for (p, v) in items.iter().zip(vectors) {
            let Some(v) = v else {
                refused += 1;
                continue;
            };
            sqlx::query(
                "INSERT INTO embeddings (target_kind, target_id, tenant_id, workspace_id, user_id, model, dim,
                                         content_hash, embedding, shared)
                 VALUES ($1::embedding_target, $2, app_tenant(), $3, app_user(), $4, $5, $6, $7::vector, $8)
                 ON CONFLICT (target_kind, target_id, model)
                 DO UPDATE SET content_hash = EXCLUDED.content_hash, embedding = EXCLUDED.embedding,
                               dim = EXCLUDED.dim, shared = EXCLUDED.shared, created_at = now()",
            )
            .bind(target.as_str())
            .bind(p.target_id)
            .bind(p.workspace_id)
            .bind(embedder.model())
            .bind(v.len() as i32)
            .bind(&p.content_hash)
            .bind(to_sql(&v))
            .bind(p.shared)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
            written += 1;
        }
    }
    Ok(Embedded { written, refused })
}

// ── Instance-wide coverage (system connection, outside any user scope) ───────

const MISSING: &str = "
    SELECT c.tenant_id, c.user_id FROM chunks c
     WHERE NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.target_kind = 'chunk' AND e.target_id = c.id AND e.model = $1)
    UNION
    SELECT m.tenant_id, m.user_id FROM memory_items m
     WHERE m.superseded_at IS NULL
       AND NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.target_kind = 'memory' AND e.target_id = m.id AND e.model = $1)
    UNION
    SELECT c.tenant_id, c.user_id FROM contexts c
     WHERE c.merged_into IS NULL AND c.archived_at IS NULL
       AND NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.target_kind = 'context' AND e.target_id = c.id AND e.model = $1)";

const MISSING_MESSAGES: &str = "
    SELECT m.tenant_id, m.user_id FROM messages m
     WHERE NOT m.ephemeral AND m.role IN ('user', 'agent') AND char_length(m.content) >= 20
       AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.id = m.run_id AND (r.trigger IN ('import', 'learning', 'teaching', 'reading', 'memory')
                             OR (r.trigger = 'system' AND r.parent_run_id IS NULL)))
       AND NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.target_kind = 'message' AND e.target_id = m.id AND e.model = $1)";

/// Users with texts that have no vector for `model` yet: (tenant, user).
pub async fn users_missing(pool: &sqlx::PgPool, model: &str, limit: i64) -> Result<Vec<(Uuid, Uuid)>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT tenant_id, user_id FROM ({MISSING} UNION {MISSING_MESSAGES}) x LIMIT $2"
    )))
    .bind(model)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(db_err)
}

/// Coverage of `model`: (texts with a vector, texts in total).
pub async fn coverage(pool: &sqlx::PgPool, model: &str) -> Result<(i64, i64), Error> {
    let (done, total): (i64, i64) = sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM embeddings e WHERE e.model = $1 AND (
               (e.target_kind = 'chunk') OR
               (e.target_kind = 'memory' AND EXISTS (SELECT 1 FROM memory_items m WHERE m.id = e.target_id AND m.superseded_at IS NULL)) OR
               (e.target_kind = 'context' AND EXISTS (SELECT 1 FROM contexts c WHERE c.id = e.target_id AND c.merged_into IS NULL AND c.archived_at IS NULL)))),
           (SELECT count(*) FROM chunks)
             + (SELECT count(*) FROM memory_items WHERE superseded_at IS NULL)
             + (SELECT count(*) FROM contexts WHERE merged_into IS NULL AND archived_at IS NULL)",
    )
    .bind(model)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    Ok((done.min(total), total))
}

/// Switches search to `model` once every text has a vector for it (contexts whose text changed
/// since do not block the switch), then removes the vectors of other models. Returns whether the
/// active model changed.
pub async fn activate_if_covered(pool: &sqlx::PgPool, model: &str) -> Result<bool, Error> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let active: Option<String> =
        sqlx::query_scalar("SELECT embedding_active FROM instance_settings FOR UPDATE")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    if active.as_deref() == Some(model) {
        return Ok(false);
    }
    let missing: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT EXISTS ({MISSING})")))
        .bind(model)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if missing {
        return Ok(false);
    }
    sqlx::query("UPDATE instance_settings SET embedding_active = $1, router_calibration = NULL")
        .bind(model)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM embeddings WHERE model <> $1")
        .bind(model)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    tracing::info!(model, "embedding model activated");
    Ok(true)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn vectors_round_trip_through_text() {
        let v = vec![0.5, -0.25, 1.0];
        assert_eq!(from_sql(&to_sql(&v)), v);
        assert!((cosine(&v, &v) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn e5_models_get_prefixes() {
        let out = prefixed(
            "intfloat/multilingual-e5-small",
            vec!["hi".into()],
            EmbedKind::Query,
        );
        assert_eq!(out, vec!["query: hi"]);
        let out = prefixed("nomic-embed-text", vec!["hi".into()], EmbedKind::Query);
        assert_eq!(out, vec!["hi"]);
    }

    #[test]
    fn hash_embedder_is_test_only() {
        assert!(HashEmbedder::new(Mode::Production).is_none());
        assert!(HashEmbedder::new(Mode::Test).is_some());
    }
}
