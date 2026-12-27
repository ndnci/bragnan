//! Memory items: what the agent knows about the user and their world.
//!
//! Every item records where it came from (author, message, document, run), when it was observed and
//! when it is valid, how confident we are and whether the user confirmed it. Nothing is overwritten:
//! a correction creates a new version, and a contradiction between sources of unequal reliability is
//! kept aside for the user to settle. Hypotheses are never presented as facts.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_core::redact::looks_like_secret;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::graph::{self, EntityRef};
use crate::{lang, normalize, sha256_hex};

pub const MAX_CONTENT_CHARS: usize = 2000;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct MemoryItem {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub context_id: Option<Uuid>,
    /// `profile`, `episodic`, `semantic` or `procedural`.
    pub layer: String,
    pub content: String,
    pub fact_key: Option<String>,
    pub subject_id: Option<Uuid>,
    /// `confirmed`, `inferred` or `hypothesis`.
    pub status: String,
    pub confidence: f32,
    pub importance: f32,
    /// `normal`, `personal` or `sensitive`.
    pub sensitivity: String,
    /// `user`, `agent`, `document` or `import`.
    pub author: String,
    pub source_id: Option<Uuid>,
    pub chunk_id: Option<Uuid>,
    pub message_id: Option<Uuid>,
    pub run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub valid_from: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub valid_to: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub observed_at: OffsetDateTime,
    pub version: i32,
    pub previous_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub superseded_at: Option<OffsetDateTime>,
    pub conflicts_with: Option<Uuid>,
    pub mentions: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    pub shared: bool,
    /// The caller owns it (otherwise it is shared with them, read-only).
    pub owned: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

pub const ITEM_COLUMNS: &str = "m.id, m.workspace_id, m.context_id, m.layer::text AS layer, m.content, m.fact_key,
    m.subject_id, m.status::text AS status, m.confidence, m.importance, m.sensitivity::text AS sensitivity, m.author,
    m.source_id, m.chunk_id, m.message_id, m.run_id, m.valid_from, m.valid_to, m.observed_at, m.version,
    m.previous_id, m.superseded_at, m.conflicts_with, m.mentions, m.last_used_at, m.shared,
    (m.user_id = app_user()) AS owned, m.created_at, m.updated_at";

pub const LAYERS: [&str; 4] = ["profile", "episodic", "semantic", "procedural"];
pub const STATUSES: [&str; 3] = ["confirmed", "inferred", "hypothesis"];
pub const SENSITIVITIES: [&str; 3] = ["normal", "personal", "sensitive"];
pub const AUTHORS: [&str; 4] = ["user", "agent", "document", "import"];

/// How much a statement is trusted, to settle contradictions: what the user said or confirmed,
/// then documents, then the agent's own inferences, then hypotheses.
pub fn reliability(author: &str, status: &str) -> u8 {
    match (status, author) {
        ("hypothesis", _) => 0,
        ("confirmed", _) => 3,
        (_, "user") => 3,
        (_, "document") => 2,
        _ => 1,
    }
}

#[derive(Debug, Clone, Default)]
pub struct NewMemory {
    /// Defaults to the user's personal workspace.
    pub workspace_id: Option<Uuid>,
    pub context_id: Option<Uuid>,
    pub layer: String,
    pub content: String,
    pub fact_key: Option<String>,
    /// Entities the item is about (the first is its subject).
    pub about: Vec<EntityRef>,
    pub status: String,
    pub confidence: Option<f32>,
    pub importance: Option<f32>,
    pub sensitivity: Option<String>,
    pub author: String,
    pub source_id: Option<Uuid>,
    pub chunk_id: Option<Uuid>,
    pub message_id: Option<Uuid>,
    pub run_id: Option<Uuid>,
    pub valid_from: Option<OffsetDateTime>,
    pub valid_to: Option<OffsetDateTime>,
    pub shared: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Remembered {
    Created {
        item: Box<MemoryItem>,
    },
    /// Already known: its mention count and observation date were refreshed.
    Duplicate {
        item: Box<MemoryItem>,
    },
    /// A newer value replaced an older one with the same key (kept as history).
    Superseded {
        item: Box<MemoryItem>,
        previous_id: Uuid,
    },
    /// Contradicts something more reliable: kept aside until the user decides.
    Conflict {
        item: Box<MemoryItem>,
        existing_id: Uuid,
    },
    /// The user asked to forget this; it is not learned again from other sources.
    Forgotten,
    /// Private mode is on: nothing new is remembered.
    Private,
}

impl Remembered {
    pub fn item(&self) -> Option<&MemoryItem> {
        match self {
            Remembered::Created { item }
            | Remembered::Duplicate { item }
            | Remembered::Superseded { item, .. }
            | Remembered::Conflict { item, .. } => Some(item),
            Remembered::Forgotten | Remembered::Private => None,
        }
    }
}

/// The hash used for duplicates and tombstones.
pub fn content_hash(content: &str) -> String {
    sha256_hex(normalize(content).as_bytes())
}

pub async fn personal_workspace(tx: &mut Tx) -> Result<Uuid, Error> {
    sqlx::query_scalar(
        "SELECT w.id FROM workspaces w WHERE w.kind = 'personal' AND w.created_by = app_user()
           AND w.id = ANY (app_workspaces())",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(|| Error::new(ErrorKind::Internal, "The personal workspace is missing."))
}

pub async fn private_mode(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT private_mode FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Whether nothing may be written down for a run: the person is in private mode, or its request is
/// private (ADR-0118).
pub async fn forgets(tx: &mut Tx, run_id: Option<Uuid>) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT private_mode OR EXISTS (SELECT 1 FROM runs r JOIN conversations v ON v.id = r.conversation_id
                                         WHERE r.id = $1 AND v.private IS NOT NULL)
         FROM users WHERE id = app_user()",
    )
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn set_private_mode(tx: &mut Tx, on: bool) -> Result<(), Error> {
    sqlx::query("UPDATE users SET private_mode = $1, updated_at = now() WHERE id = app_user()")
        .bind(on)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The user's locale, for the text search configuration.
pub async fn user_locale(tx: &mut Tx) -> Result<String, Error> {
    sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// The search configuration for `text` written by a user whose locale is `locale`.
pub fn text_config(text: &str, locale: &str) -> &'static str {
    lang::detect(text)
        .map(lang::ts_config)
        .unwrap_or_else(|| lang::ts_config(locale))
}

fn validate(m: &NewMemory) -> Result<(String, Option<String>), Error> {
    let content = m.content.trim().to_string();
    if content.is_empty() {
        return Err(Error::field("content", "required"));
    }
    if content.chars().count() > MAX_CONTENT_CHARS {
        return Err(Error::field("content", "too_long"));
    }
    if looks_like_secret(&content) {
        return Err(Error::field("content", "contains_secret"));
    }
    if !LAYERS.contains(&m.layer.as_str()) {
        return Err(Error::field("layer", "invalid"));
    }
    if !STATUSES.contains(&m.status.as_str()) {
        return Err(Error::field("status", "invalid"));
    }
    if !AUTHORS.contains(&m.author.as_str()) {
        return Err(Error::field("author", "invalid"));
    }
    if let Some(s) = &m.sensitivity
        && !SENSITIVITIES.contains(&s.as_str())
    {
        return Err(Error::field("sensitivity", "invalid"));
    }
    for v in [m.confidence, m.importance].into_iter().flatten() {
        if !(0.0..=1.0).contains(&v) {
            return Err(Error::field("confidence", "out_of_range"));
        }
    }
    if let (Some(a), Some(b)) = (m.valid_from, m.valid_to)
        && b < a
    {
        return Err(Error::field("valid_to", "range"));
    }
    let key = match &m.fact_key {
        Some(k) => {
            let k = k.trim().to_lowercase().replace([' ', '/'], "_");
            let ok = (1..=100).contains(&k.len())
                && k.chars().all(|c| c.is_ascii_alphanumeric() || "_.:-".contains(c));
            if !ok {
                return Err(Error::field("fact_key", "invalid"));
            }
            Some(k)
        }
        None => None,
    };
    if m.about.len() > 10 {
        return Err(Error::field("about", "too_many"));
    }
    Ok((content, key))
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<MemoryItem, Error> {
    sqlx::query_as::<_, MemoryItem>(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM memory_items m WHERE m.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

async fn get_owned(tx: &mut Tx, id: Uuid) -> Result<MemoryItem, Error> {
    let item = get(tx, id).await?;
    if !item.owned {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "This memory was shared with you: only its owner can change it.",
        ));
    }
    Ok(item)
}

pub async fn remember(tx: &mut Tx, scope: Scope, m: NewMemory) -> Result<Remembered, Error> {
    let (content, key) = validate(&m)?;
    // The user acting directly (typing it, importing their own export) is never blocked. What a
    // run learned from an import (ADR-0056) is the agent's reading, not the person's act: private
    // mode and forgotten items apply to it like to anything else the agent learns.
    let explicit_user = m.author == "user" || (m.author == "import" && m.run_id.is_none());
    if !explicit_user && forgets(tx, m.run_id).await? {
        return Ok(Remembered::Private);
    }
    let hash = content_hash(&content);
    let tombstoned: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memory_tombstones WHERE user_id = app_user() AND content_hash = $1)",
    )
    .bind(&hash)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if tombstoned {
        if !explicit_user {
            return Ok(Remembered::Forgotten);
        }
        sqlx::query("DELETE FROM memory_tombstones WHERE user_id = app_user() AND content_hash = $1")
            .bind(&hash)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    let rel = reliability(&m.author, &m.status);

    // Already known (same normalized text): refresh it, and upgrade it if the new statement is
    // more reliable (the user confirming something the agent inferred).
    let dup: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, author, status::text FROM memory_items
         WHERE user_id = app_user() AND content_hash = $1 AND superseded_at IS NULL
         ORDER BY created_at LIMIT 1",
    )
    .bind(&hash)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some((id, author, status)) = dup {
        let upgrade = rel > reliability(&author, &status);
        sqlx::query(
            "UPDATE memory_items SET mentions = mentions + 1, observed_at = now(), updated_at = now(),
                    status = CASE WHEN $2 THEN $3::memory_status ELSE status END,
                    confidence = CASE WHEN $2 THEN greatest(confidence, $4) ELSE confidence END
             WHERE id = $1",
        )
        .bind(id)
        .bind(upgrade)
        .bind(&m.status)
        .bind(m.confidence.unwrap_or(0.7))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        return Ok(Remembered::Duplicate {
            item: Box::new(get(tx, id).await?),
        });
    }

    let workspace_id = match m.workspace_id {
        Some(w) => w,
        None => personal_workspace(tx).await?,
    };
    let locale = user_locale(tx).await?;
    let config = text_config(&content, &locale);

    // Same key: a newer, at least as reliable statement supersedes; a less reliable one conflicts.
    let mut previous: Option<(Uuid, i32)> = None;
    let mut conflict: Option<Uuid> = None;
    if let Some(k) = &key {
        let existing: Option<(Uuid, i32, String, String)> = sqlx::query_as(
            "SELECT id, version, author, status::text FROM memory_items
             WHERE user_id = app_user() AND fact_key = $1 AND superseded_at IS NULL AND conflicts_with IS NULL",
        )
        .bind(k)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
        if let Some((id, version, author, status)) = existing {
            if rel >= reliability(&author, &status) {
                sqlx::query(
                    "UPDATE memory_items SET superseded_at = now(), valid_to = coalesce(valid_to, now()), updated_at = now()
                     WHERE id = $1",
                )
                .bind(id)
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
                previous = Some((id, version));
            } else {
                conflict = Some(id);
            }
        }
    }

    let mut subject = None;
    let mut entity_ids = Vec::new();
    for e in &m.about {
        let id = graph::ensure_entity(tx, scope, workspace_id, e, &m.author).await?;
        subject.get_or_insert(id);
        entity_ids.push(id);
    }

    let id = new_id();
    let default_conf = match m.status.as_str() {
        "confirmed" => 0.95,
        "hypothesis" => 0.3,
        _ => 0.7,
    };
    sqlx::query(
        "INSERT INTO memory_items (id, tenant_id, workspace_id, user_id, context_id, layer, content, fact_key, subject_id,
                                   status, confidence, importance, sensitivity, author, source_id, chunk_id, message_id,
                                   run_id, valid_from, valid_to, version, previous_id, conflicts_with, content_hash,
                                   shared, lang)
         VALUES ($1, $2, $3, $4, $5, $6::memory_layer, $7, $8, $9, $10::memory_status, $11, $12, $13::memory_sensitivity,
                 $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26::regconfig)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(m.context_id)
    .bind(&m.layer)
    .bind(&content)
    .bind(&key)
    .bind(subject)
    .bind(&m.status)
    .bind(m.confidence.unwrap_or(default_conf))
    .bind(m.importance.unwrap_or(0.5))
    .bind(m.sensitivity.as_deref().unwrap_or("normal"))
    .bind(&m.author)
    .bind(m.source_id)
    .bind(m.chunk_id)
    .bind(m.message_id)
    .bind(m.run_id)
    .bind(m.valid_from)
    .bind(m.valid_to)
    .bind(previous.map(|(_, v)| v + 1).unwrap_or(1))
    .bind(previous.map(|(p, _)| p))
    .bind(conflict)
    .bind(&hash)
    .bind(m.shared)
    .bind(config)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    for e in entity_ids {
        sqlx::query(
            "INSERT INTO memory_mentions (memory_id, entity_id, tenant_id, user_id) VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(e)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    let item = Box::new(get(tx, id).await?);
    Ok(match (previous, conflict) {
        (Some((p, _)), _) => Remembered::Superseded { item, previous_id: p },
        (_, Some(c)) => Remembered::Conflict { item, existing_id: c },
        _ => Remembered::Created { item },
    })
}

#[derive(Debug, Clone, Default)]
pub struct MemoryPatch {
    pub content: Option<String>,
    pub layer: Option<String>,
    pub importance: Option<f32>,
    pub sensitivity: Option<String>,
    pub valid_from: Option<Option<OffsetDateTime>>,
    pub valid_to: Option<Option<OffsetDateTime>>,
    pub shared: Option<bool>,
    pub context_id: Option<Option<Uuid>>,
}

/// A change by the user. A new text creates a new confirmed version (the old one stays as history);
/// other fields change in place.
pub async fn update(tx: &mut Tx, scope: Scope, id: Uuid, p: MemoryPatch) -> Result<MemoryItem, Error> {
    let cur = get_owned(tx, id).await?;
    if cur.superseded_at.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This is an old version; change the current one.",
        ));
    }
    let mut id = id;
    if let Some(content) = p.content.filter(|c| normalize(c) != normalize(&cur.content)) {
        let new = NewMemory {
            workspace_id: Some(cur.workspace_id),
            context_id: cur.context_id,
            layer: cur.layer.clone(),
            content,
            fact_key: None,
            about: Vec::new(),
            status: "confirmed".into(),
            confidence: Some(0.95),
            importance: Some(cur.importance),
            sensitivity: Some(cur.sensitivity.clone()),
            author: "user".into(),
            source_id: cur.source_id,
            chunk_id: cur.chunk_id,
            message_id: cur.message_id,
            run_id: None,
            valid_from: cur.valid_from,
            valid_to: cur.valid_to,
            shared: cur.shared,
        };
        // Supersede first so the key stays unique, then link the new version.
        sqlx::query("UPDATE memory_items SET superseded_at = now(), updated_at = now() WHERE id = $1")
            .bind(cur.id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        let item = match remember(tx, scope, new).await? {
            Remembered::Created { item } => item,
            // The new text is already known as another item: that one is now the current version.
            Remembered::Duplicate { item } => return Ok(*item),
            _ => return Err(Error::new(ErrorKind::Internal, "The new version was not stored.")),
        };
        sqlx::query(
            "UPDATE memory_items SET previous_id = $2, version = $3, fact_key = $4, subject_id = $5, conflicts_with = NULL
             WHERE id = $1",
        )
        .bind(item.id)
        .bind(cur.id)
        .bind(cur.version + 1)
        .bind(&cur.fact_key)
        .bind(cur.subject_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        sqlx::query(
            "INSERT INTO memory_mentions (memory_id, entity_id, tenant_id, user_id)
             SELECT $1, entity_id, tenant_id, user_id FROM memory_mentions WHERE memory_id = $2
             ON CONFLICT DO NOTHING",
        )
        .bind(item.id)
        .bind(cur.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        id = item.id;
    }
    if let Some(l) = &p.layer
        && !LAYERS.contains(&l.as_str())
    {
        return Err(Error::field("layer", "invalid"));
    }
    if let Some(s) = &p.sensitivity
        && !SENSITIVITIES.contains(&s.as_str())
    {
        return Err(Error::field("sensitivity", "invalid"));
    }
    if p.importance.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
        return Err(Error::field("importance", "out_of_range"));
    }
    sqlx::query(
        "UPDATE memory_items SET
            layer = coalesce($2::memory_layer, layer),
            importance = coalesce($3, importance),
            sensitivity = coalesce($4::memory_sensitivity, sensitivity),
            valid_from = CASE WHEN $5 THEN $6 ELSE valid_from END,
            valid_to = CASE WHEN $7 THEN $8 ELSE valid_to END,
            shared = coalesce($9, shared),
            context_id = CASE WHEN $10 THEN $11 ELSE context_id END,
            updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&p.layer)
    .bind(p.importance)
    .bind(&p.sensitivity)
    .bind(p.valid_from.is_some())
    .bind(p.valid_from.flatten())
    .bind(p.valid_to.is_some())
    .bind(p.valid_to.flatten())
    .bind(p.shared)
    .bind(p.context_id.is_some())
    .bind(p.context_id.flatten())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(shared) = p.shared {
        sqlx::query("UPDATE embeddings SET shared = $2 WHERE target_kind = 'memory' AND target_id = $1")
            .bind(id)
            .bind(shared)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    get(tx, id).await
}

/// The user confirms an item: it becomes a fact.
pub async fn confirm(tx: &mut Tx, id: Uuid) -> Result<MemoryItem, Error> {
    let cur = get_owned(tx, id).await?;
    if cur.conflicts_with.is_some() {
        return Err(Error::new(ErrorKind::Conflict, "Settle the contradiction first."));
    }
    sqlx::query(
        "UPDATE memory_items SET status = 'confirmed', confidence = greatest(confidence, 0.95), updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, id).await
}

/// Settles a contradiction flagged on `id`: keep the new statement (the old one becomes history) or
/// keep the existing one (the new statement is dropped and not learned again).
pub async fn resolve(tx: &mut Tx, id: Uuid, keep_new: bool) -> Result<MemoryItem, Error> {
    let cur = get_owned(tx, id).await?;
    let Some(existing) = cur.conflicts_with else {
        return Err(Error::new(
            ErrorKind::Conflict,
            "There is no contradiction to settle.",
        ));
    };
    if keep_new {
        let old = get(tx, existing).await?;
        sqlx::query(
            "UPDATE memory_items SET superseded_at = now(), valid_to = coalesce(valid_to, now()), updated_at = now()
             WHERE id = $1",
        )
        .bind(existing)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        sqlx::query(
            "UPDATE memory_items SET conflicts_with = NULL, status = 'confirmed', confidence = greatest(confidence, 0.95),
                    previous_id = $2, version = $3, updated_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(existing)
        .bind(old.version + 1)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        get(tx, id).await
    } else {
        crate::forget::forget_item(tx, id).await?;
        get(tx, existing).await
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    pub layer: Option<String>,
    pub status: Option<String>,
    pub context_id: Option<Uuid>,
    pub subject_id: Option<Uuid>,
    /// Contradictions and hypotheses waiting for the user.
    pub needs_review: bool,
    pub include_shared: bool,
    pub limit: i64,
    /// Items updated strictly before this instant (pagination).
    pub before: Option<OffsetDateTime>,
}

pub async fn list(tx: &mut Tx, f: &ListFilter) -> Result<Vec<MemoryItem>, Error> {
    sqlx::query_as::<_, MemoryItem>(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM memory_items m
         WHERE m.superseded_at IS NULL
           AND ($1::text IS NULL OR m.layer::text = $1)
           AND ($2::text IS NULL OR m.status::text = $2)
           AND ($3::uuid IS NULL OR m.context_id = $3)
           AND ($4::uuid IS NULL OR m.subject_id = $4 OR EXISTS
                (SELECT 1 FROM memory_mentions mm WHERE mm.memory_id = m.id AND mm.entity_id = $4))
           AND (NOT $5 OR m.conflicts_with IS NOT NULL OR m.status = 'hypothesis')
           AND ($6 OR m.user_id = app_user())
           AND ($7::timestamptz IS NULL OR m.updated_at < $7)
         ORDER BY m.updated_at DESC LIMIT $8"
    )))
    .bind(&f.layer)
    .bind(&f.status)
    .bind(f.context_id)
    .bind(f.subject_id)
    .bind(f.needs_review)
    .bind(f.include_shared)
    .bind(f.before)
    .bind(f.limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// All versions of the item, oldest first, with those that were put together with it (ADR-0191).
pub async fn versions(tx: &mut Tx, id: Uuid) -> Result<Vec<MemoryItem>, Error> {
    sqlx::query_as::<_, MemoryItem>(sqlx::AssertSqlSafe(format!(
        "WITH RECURSIVE up(id, previous_id, merged_into) AS (
             SELECT id, previous_id, merged_into FROM memory_items WHERE id = $1
             UNION SELECT p.id, p.previous_id, p.merged_into FROM memory_items p
                   JOIN up ON p.id IN (up.previous_id, up.merged_into)
         ), down(id) AS (
             SELECT id FROM up
             UNION SELECT n.id FROM memory_items n JOIN down ON down.id IN (n.previous_id, n.merged_into)
         )
         SELECT {ITEM_COLUMNS} FROM memory_items m WHERE m.id IN (SELECT id FROM down)
         ORDER BY m.version, m.created_at"
    )))
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct SourceRef {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub origin: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ChunkRef {
    pub id: Uuid,
    pub heading: Option<String>,
    pub start_offset: i32,
    pub end_offset: i32,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct MessageRef {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub role: String,
    pub excerpt: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// "Why does the agent know this?"
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Provenance {
    pub item: MemoryItem,
    pub versions: Vec<MemoryItem>,
    pub source: Option<SourceRef>,
    pub chunk: Option<ChunkRef>,
    pub message: Option<MessageRef>,
    pub entities: Vec<graph::Entity>,
    pub conflicts_with: Option<MemoryItem>,
}

pub async fn provenance(tx: &mut Tx, id: Uuid) -> Result<Provenance, Error> {
    let item = get(tx, id).await?;
    let versions = versions(tx, id).await?;
    let source = match item.source_id {
        Some(s) => sqlx::query_as::<_, SourceRef>(
            "SELECT id, kind::text AS kind, title, origin FROM sources WHERE id = $1",
        )
        .bind(s)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?,
        None => None,
    };
    let chunk = match item.chunk_id {
        Some(c) => sqlx::query_as::<_, ChunkRef>(
            "SELECT id, heading, start_offset, end_offset, left(content, 600) AS excerpt FROM chunks WHERE id = $1",
        )
        .bind(c)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?,
        None => None,
    };
    let message = match item.message_id {
        Some(mid) => sqlx::query_as::<_, MessageRef>(
            "SELECT id, conversation_id, role::text AS role, left(content, 600) AS excerpt, created_at
             FROM messages WHERE id = $1",
        )
        .bind(mid)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?,
        None => None,
    };
    let entities = graph::entities_of(tx, id).await?;
    let conflicts_with = match item.conflicts_with {
        Some(c) => get(tx, c).await.ok(),
        None => None,
    };
    Ok(Provenance {
        item,
        versions,
        source,
        chunk,
        message,
        entities,
        conflicts_with,
    })
}

/// Records that these items were given to the model (for freshness and consolidation).
pub async fn mark_used(tx: &mut Tx, ids: &[Uuid]) -> Result<(), Error> {
    if ids.is_empty() {
        return Ok(());
    }
    sqlx::query("UPDATE memory_items SET last_used_at = now() WHERE id = ANY($1) AND user_id = app_user()")
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn user_statements_outrank_inferences() {
        assert!(reliability("user", "inferred") > reliability("agent", "inferred"));
        assert!(reliability("agent", "confirmed") > reliability("document", "inferred"));
        assert!(reliability("document", "inferred") > reliability("agent", "inferred"));
        assert_eq!(reliability("user", "hypothesis"), 0);
    }

    #[test]
    fn secrets_and_bad_keys_are_refused() {
        let base = NewMemory {
            layer: "semantic".into(),
            status: "inferred".into(),
            author: "agent".into(),
            content: "The wifi password: hunter2026".into(),
            ..Default::default()
        };
        assert_eq!(validate(&base).unwrap_err().fields[0].code, "contains_secret");
        let bad_key = NewMemory {
            content: "Lives in Lyon".into(),
            fact_key: Some("home city!".into()),
            ..base.clone()
        };
        assert_eq!(validate(&bad_key).unwrap_err().fields[0].code, "invalid");
        let ok = NewMemory {
            content: "Lives in Lyon".into(),
            fact_key: Some("Home City".into()),
            ..base
        };
        assert_eq!(validate(&ok).unwrap().1.as_deref(), Some("home_city"));
    }
}
