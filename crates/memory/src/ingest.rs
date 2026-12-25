//! Ingestion (M-003): documents and notes become sources with extracted text and cited chunks.
//!
//! Adding a source is idempotent by content hash: the same bytes twice are one source. A new
//! version of the same origin (same URL or file name) replaces the previous one once it is indexed.
//! Extraction runs in the worker, in an isolated process with limits; [`index`] stores its result.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::chunking::chunk;
use crate::extract::{ExtractError, Extracted, Kind, MAX_INPUT_BYTES};
use crate::{estimate_tokens, lang, sha256_hex};

pub const SOURCE_KINDS: [&str; 6] = ["note", "document", "email", "web", "message", "import"];

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Source {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub context_id: Option<Uuid>,
    pub kind: String,
    pub title: String,
    pub origin: Option<String>,
    pub mime: String,
    pub bytes: i64,
    pub version: i32,
    pub status: String,
    pub error: Option<String>,
    #[schema(value_type = Object)]
    pub metadata: Value,
    pub shared: bool,
    /// In the knowledge base of its space (ADR-0073): managed by the space's administrators.
    pub knowledge: bool,
    pub owned: bool,
    /// Who added it, when it is someone else's.
    pub owner_name: Option<String>,
    pub chunks: i64,
    pub memories: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub indexed_at: Option<OffsetDateTime>,
}

pub(crate) const COLUMNS: &str =
    "s.id, s.workspace_id, s.context_id, s.kind::text AS kind, s.title, s.origin, s.mime, s.bytes,
    s.version, s.status::text AS status, s.error, s.metadata, s.shared, s.knowledge, (s.user_id = app_user()) AS owned,
    CASE WHEN s.user_id <> app_user() THEN (SELECT u.display_name FROM users u WHERE u.id = s.user_id) END AS owner_name,
    (SELECT count(*) FROM chunks c WHERE c.source_id = s.id) AS chunks,
    (SELECT count(*) FROM memory_items m WHERE m.source_id = s.id AND m.superseded_at IS NULL) AS memories,
    s.created_at, s.indexed_at";

#[derive(Debug, Clone)]
pub struct NewSource {
    pub workspace_id: Option<Uuid>,
    pub context_id: Option<Uuid>,
    /// One of [`SOURCE_KINDS`].
    pub kind: String,
    pub title: Option<String>,
    /// URL, file name or message id; a new upload with the same origin is a new version.
    pub origin: Option<String>,
    pub mime: String,
    pub bytes: Vec<u8>,
    /// Shared with a space: `workspace_id` names it, or else the only space the person can share
    /// with (see [`share_space`]).
    pub shared: bool,
    /// For the knowledge base of `workspace_id` (callers check the person administers it).
    pub knowledge: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Added {
    /// Stored and queued for indexing.
    Queued { source: Box<Source> },
    /// The same content was already added.
    Unchanged { source: Box<Source> },
}

impl Added {
    pub fn source(&self) -> &Source {
        match self {
            Added::Queued { source } | Added::Unchanged { source } => source,
        }
    }
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Source, Error> {
    sqlx::query_as::<_, Source>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM sources s WHERE s.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn list(tx: &mut Tx, context_id: Option<Uuid>, limit: i64) -> Result<Vec<Source>, Error> {
    sqlx::query_as::<_, Source>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM sources s
         WHERE ($1::uuid IS NULL OR s.context_id = $1) AND NOT s.knowledge
           AND NOT EXISTS (SELECT 1 FROM sources n WHERE n.replaces_id = s.id AND n.status = 'indexed')
         ORDER BY s.created_at DESC LIMIT $2"
    )))
    .bind(context_id)
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

fn default_title(s: &NewSource) -> String {
    let from_origin = s
        .origin
        .as_deref()
        .and_then(|o| o.rsplit(['/', '\\']).find(|p| !p.is_empty()))
        .map(str::to_string);
    let from_text = || {
        let text = String::from_utf8_lossy(&s.bytes[..s.bytes.len().min(400)]).to_string();
        let line = text
            .lines()
            .map(|l| l.trim().trim_start_matches('#').trim())
            .find(|l| !l.is_empty())?
            .to_string();
        Some(line.chars().take(80).collect::<String>())
    };
    from_origin
        .or_else(from_text)
        .unwrap_or_else(|| "Untitled".into())
}

pub async fn add(tx: &mut Tx, scope: Scope, s: NewSource) -> Result<Added, Error> {
    if !SOURCE_KINDS.contains(&s.kind.as_str()) {
        return Err(Error::field("kind", "invalid"));
    }
    if s.bytes.is_empty() {
        return Err(Error::field("file", "required"));
    }
    if s.bytes.len() > MAX_INPUT_BYTES {
        return Err(Error::new(
            ErrorKind::PayloadTooLarge,
            "The document is larger than 25 MB.",
        ));
    }
    let file_name = s.origin.as_deref();
    if Kind::detect_seen(&s.mime, file_name).is_none() {
        return Err(Error::field("file", "unsupported"));
    }
    if let Some(o) = &s.origin
        && o.chars().count() > 2000
    {
        return Err(Error::field("origin", "too_long"));
    }
    let title = s
        .title
        .clone()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| default_title(&s));
    if title.chars().count() > 300 {
        return Err(Error::field("title", "too_long"));
    }
    if crate::store::private_mode(tx).await? {
        return Err(Error::new(
            ErrorKind::Conflict,
            "“Remember nothing for now” is on in Memory: documents are not added to it.",
        ));
    }
    let workspace_id = if s.knowledge {
        s.workspace_id
            .ok_or_else(|| Error::field("workspace_id", "required"))?
    } else if s.shared {
        share_space(tx, s.workspace_id).await?
    } else {
        match s.workspace_id {
            Some(w) => w,
            None => crate::store::personal_workspace(tx).await?,
        }
    };
    // Who the document is "the same" for: its owner, or the space for a knowledge base.
    let same = if s.knowledge {
        "workspace_id = $2 AND knowledge"
    } else {
        "user_id = app_user() AND NOT knowledge AND $2::uuid IS NOT NULL"
    };
    let hash = sha256_hex(&s.bytes);
    let existing: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM sources WHERE {same} AND content_hash = $1"
    )))
    .bind(&hash)
    .bind(workspace_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(id) = existing {
        return Ok(Added::Unchanged {
            source: Box::new(get(tx, id).await?),
        });
    }
    let previous: Option<(Uuid, i32)> = match &s.origin {
        Some(o) => sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT id, version FROM sources WHERE {same} AND origin = $1
             AND NOT EXISTS (SELECT 1 FROM sources n WHERE n.replaces_id = sources.id)
             ORDER BY version DESC LIMIT 1"
        )))
        .bind(o)
        .bind(workspace_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?,
        None => None,
    };
    let id = new_id();
    sqlx::query(
        "INSERT INTO sources (id, tenant_id, workspace_id, user_id, context_id, kind, title, origin, mime, bytes,
                              content_hash, version, replaces_id, raw, shared, knowledge)
         VALUES ($1, $2, $3, $4, $5, $6::source_kind, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(s.context_id)
    .bind(&s.kind)
    .bind(&title)
    .bind(&s.origin)
    .bind(s.mime.split(';').next().unwrap_or("").trim())
    .bind(s.bytes.len() as i64)
    .bind(&hash)
    .bind(previous.map(|(_, v)| v + 1).unwrap_or(1))
    .bind(previous.map(|(p, _)| p))
    .bind(&s.bytes)
    .bind(s.shared || s.knowledge)
    .bind(s.knowledge)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Added::Queued {
        source: Box::new(get(tx, id).await?),
    })
}

/// What the extraction job needs.
pub async fn raw(tx: &mut Tx, id: Uuid) -> Result<(Kind, Vec<u8>), Error> {
    let (mime, origin, raw): (String, Option<String>, Option<Vec<u8>>) =
        sqlx::query_as("SELECT mime, origin, raw FROM sources WHERE id = $1 AND user_id = app_user()")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    let kind =
        Kind::detect_seen(&mime, origin.as_deref()).ok_or_else(|| Error::field("file", "unsupported"))?;
    Ok((kind, raw.unwrap_or_default()))
}

/// Why a document is not in the memory: `code` for the apps, which have the sentence in every language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotIndexed {
    pub code: &'static str,
    pub error: String,
}

impl From<ExtractError> for NotIndexed {
    fn from(e: ExtractError) -> Self {
        let code = match &e {
            ExtractError::TooLarge => "too_large",
            ExtractError::Empty => "empty",
            ExtractError::Unreadable(_) => "unreadable",
        };
        Self {
            code,
            error: e.to_string(),
        }
    }
}

/// Puts a document that could not be read back to be read. Its original is still there.
pub async fn again(tx: &mut Tx, id: Uuid) -> Result<Source, Error> {
    let changed = sqlx::query(
        "UPDATE sources SET status = 'pending', error = NULL, metadata = metadata - 'why'
         WHERE id = $1 AND user_id = app_user() AND status = 'failed' AND raw IS NOT NULL",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    let source = get(tx, id).await?;
    if changed == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This document is not one that could not be read.",
        ));
    }
    Ok(source)
}

/// Stores an extraction result: text and chunks, or the error. A previous version of the same
/// origin is removed once the new one is indexed (its derived memories go with it).
pub async fn index(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    result: Result<Extracted, impl Into<NotIndexed>>,
) -> Result<Source, Error> {
    let src = get(tx, id).await?;
    let extracted = match result {
        Ok(e) => e,
        Err(e) => {
            let e: NotIndexed = e.into();
            sqlx::query(
                "UPDATE sources SET status = 'failed', error = $2,
                        metadata = metadata || jsonb_build_object('why', $3::text)
                 WHERE id = $1",
            )
            .bind(id)
            .bind(e.error.chars().take(500).collect::<String>())
            .bind(e.code)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
            return get(tx, id).await;
        }
    };
    let locale = crate::store::user_locale(tx).await?;
    let config = lang::detect(&extracted.text)
        .map(lang::ts_config)
        .unwrap_or_else(|| lang::ts_config(&locale));
    let title = if src.title == "Untitled" {
        extracted.title.clone()
    } else {
        None
    };
    sqlx::query("DELETE FROM chunks WHERE source_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for (i, c) in chunk(&extracted.text, extracted.format()).into_iter().enumerate() {
        sqlx::query(
            "INSERT INTO chunks (id, tenant_id, workspace_id, user_id, source_id, ordinal, start_offset, end_offset,
                                 heading, content, content_hash, tokens, lang, shared)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13::regconfig, $14)",
        )
        .bind(new_id())
        .bind(scope.tenant_id)
        .bind(src.workspace_id)
        .bind(scope.user_id)
        .bind(id)
        .bind(i as i32)
        .bind(c.start as i32)
        .bind(c.end as i32)
        .bind(c.heading.as_deref().map(|h| h.chars().take(500).collect::<String>()))
        .bind(&c.content)
        .bind(sha256_hex(c.content.as_bytes()))
        .bind(estimate_tokens(&c.content) as i32)
        .bind(config)
        .bind(src.shared)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    sqlx::query(
        "UPDATE sources SET text = $2, status = 'indexed', error = NULL, indexed_at = now(), lang = $3::regconfig,
                metadata = metadata || $4, title = coalesce($5, title)
         WHERE id = $1",
    )
    .bind(id)
    .bind(&extracted.text)
    .bind(config)
    .bind(&extracted.metadata)
    .bind(title)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    // Replace the previous version (its chunks, vectors and derived items are removed by cascade).
    let replaced: Option<Uuid> = sqlx::query_scalar("SELECT replaces_id FROM sources WHERE id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if let Some(old) = replaced {
        // Row-level security limits this to the person's own documents, or to a knowledge base
        // they administer.
        sqlx::query("DELETE FROM sources WHERE id = $1")
            .bind(old)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    get(tx, id).await
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ChunkView {
    pub id: Uuid,
    pub ordinal: i32,
    pub heading: Option<String>,
    pub start_offset: i32,
    pub end_offset: i32,
    pub content: String,
}

pub async fn chunks(tx: &mut Tx, source_id: Uuid) -> Result<Vec<ChunkView>, Error> {
    sqlx::query_as::<_, ChunkView>(
        "SELECT id, ordinal, heading, start_offset, end_offset, content FROM chunks WHERE source_id = $1 ORDER BY ordinal",
    )
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The original bytes, for download.
pub async fn original(tx: &mut Tx, id: Uuid) -> Result<(String, String, Vec<u8>), Error> {
    let (title, mime, raw): (String, String, Option<Vec<u8>>) =
        sqlx::query_as("SELECT title, mime, raw FROM sources WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    Ok((title, mime, raw.ok_or_else(Error::not_found)?))
}

/// The space a document is shared with: the one named, which must be a shared space the person
/// belongs to with more than read access, or else the only such space they have.
pub async fn share_space(tx: &mut Tx, requested: Option<Uuid>) -> Result<Uuid, Error> {
    let spaces: Vec<Uuid> = sqlx::query_scalar(
        "SELECT w.id FROM workspaces w JOIN memberships m ON m.workspace_id = w.id
         WHERE m.user_id = app_user() AND w.kind <> 'personal' AND m.role <> 'viewer'
         ORDER BY w.created_at, w.id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    match requested {
        Some(ws) if spaces.contains(&ws) => Ok(ws),
        Some(_) => Err(Error::field("workspace_id", "not_a_member")),
        None => match spaces.as_slice() {
            [only] => Ok(*only),
            [] => Err(Error::field("workspace_id", "no_space")),
            _ => Err(Error::field("workspace_id", "required")),
        },
    }
}

/// Shares one of the person's documents with a space (see [`share_space`]), or makes it private
/// again in their own space. Its passages and vectors follow it; what was learned from it stays
/// private.
pub async fn set_shared(
    tx: &mut Tx,
    id: Uuid,
    shared: bool,
    workspace_id: Option<Uuid>,
) -> Result<Source, Error> {
    let target = if shared {
        share_space(tx, workspace_id).await?
    } else {
        crate::store::personal_workspace(tx).await?
    };
    let n = sqlx::query(
        "UPDATE sources SET shared = $2, workspace_id = $3
         WHERE id = $1 AND user_id = app_user() AND NOT knowledge",
    )
    .bind(id)
    .bind(shared)
    .bind(target)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    for sql in [
        "UPDATE chunks SET shared = $2, workspace_id = $3 WHERE source_id = $1 AND user_id = app_user()",
        "UPDATE embeddings SET shared = $2, workspace_id = $3 WHERE target_kind = 'chunk' AND user_id = app_user()
           AND target_id IN (SELECT id FROM chunks WHERE source_id = $1)",
    ] {
        sqlx::query(sql)
            .bind(id)
            .bind(shared)
            .bind(target)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    get(tx, id).await
}
