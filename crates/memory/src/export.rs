//! Export and import of a user's memory (M-008).
//!
//! The export is a self-describing JSON document: contexts, current memory items with their
//! history, entities, relations, people cards and documents (extracted text, not the original
//! bytes). Vectors are not exported: they are recomputed by whichever model the target instance
//! uses. Import is additive and idempotent: duplicates are recognized by content hash and names.

use std::collections::HashMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::graph::EntityRef;
use crate::store::{NewMemory, Remembered};

pub const FORMAT: &str = "bragnan.memory";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExportContext {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ExportItem {
    pub id: Uuid,
    pub context_id: Option<Uuid>,
    pub layer: String,
    pub content: String,
    pub fact_key: Option<String>,
    pub status: String,
    pub confidence: f32,
    pub importance: f32,
    pub sensitivity: String,
    pub author: String,
    pub source_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub valid_from: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub valid_to: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub observed_at: OffsetDateTime,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub superseded_at: Option<OffsetDateTime>,
    /// Entities it mentions (ids in this export).
    #[sqlx(skip)]
    #[serde(default)]
    pub about: Vec<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ExportEntity {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ExportRelation {
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub kind: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ExportPerson {
    pub entity_id: Uuid,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub nickname: Option<String>,
    pub relationship: Option<String>,
    pub birth_day: Option<i16>,
    pub birth_month: Option<i16>,
    pub birth_year: Option<i16>,
    pub notes: Option<String>,
    pub remind_birthday: bool,
    /// Their own card. Exports made before there was one do not say it.
    #[serde(default)]
    pub is_self: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ExportSource {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub origin: Option<String>,
    pub mime: String,
    pub text: Option<String>,
    pub context_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Export {
    pub format: String,
    pub version: u32,
    #[serde(with = "time::serde::rfc3339")]
    pub exported_at: OffsetDateTime,
    pub contexts: Vec<ExportContext>,
    pub items: Vec<ExportItem>,
    pub entities: Vec<ExportEntity>,
    pub relations: Vec<ExportRelation>,
    pub people: Vec<ExportPerson>,
    pub sources: Vec<ExportSource>,
}

/// Everything the caller owns (shared items of others are not theirs to export).
pub async fn export(tx: &mut Tx) -> Result<Export, Error> {
    let contexts: Vec<(Uuid, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, kind::text, title, summary FROM contexts WHERE user_id = app_user() AND merged_into IS NULL",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut items: Vec<ExportItem> = sqlx::query_as(
        "SELECT id, context_id, layer::text AS layer, content, fact_key, status::text AS status, confidence, importance,
                sensitivity::text AS sensitivity, author, source_id, valid_from, valid_to, observed_at, version, superseded_at
         FROM memory_items WHERE user_id = app_user() ORDER BY created_at",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mentions: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT memory_id, entity_id FROM memory_mentions WHERE user_id = app_user()")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    let mut by_item: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for (m, e) in mentions {
        by_item.entry(m).or_default().push(e);
    }
    for i in items.iter_mut() {
        i.about = by_item.remove(&i.id).unwrap_or_default();
    }
    let entities: Vec<ExportEntity> = sqlx::query_as(
        "SELECT id, kind::text AS kind, name, aliases, description FROM entities WHERE user_id = app_user()",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let relations: Vec<ExportRelation> = sqlx::query_as(
        "SELECT from_id, to_id, kind, status::text AS status FROM relations WHERE user_id = app_user()",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let people: Vec<ExportPerson> = sqlx::query_as(
        "SELECT entity_id, first_name, last_name, nickname, relationship, birth_day, birth_month, birth_year, notes,
                remind_birthday, is_self FROM people WHERE user_id = app_user()",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let sources: Vec<ExportSource> = sqlx::query_as(
        "SELECT id, kind::text AS kind, title, origin, mime, text, context_id FROM sources
         WHERE user_id = app_user() AND status = 'indexed'",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Export {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: OffsetDateTime::now_utc(),
        contexts: contexts
            .into_iter()
            .map(|(id, kind, title, summary)| ExportContext {
                id,
                kind,
                title,
                summary,
            })
            .collect(),
        items,
        entities,
        relations,
        people,
        sources,
    })
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct ImportReport {
    pub contexts: usize,
    pub items: usize,
    pub duplicates: usize,
    pub skipped: usize,
    pub entities: usize,
    pub relations: usize,
    pub sources: usize,
}

/// Imports an export into the caller's memory. Imported statements keep their status but are
/// authored `import`; documents are re-indexed from their text.
pub async fn import(tx: &mut Tx, scope: Scope, e: Export) -> Result<ImportReport, Error> {
    if e.format != FORMAT || e.version != VERSION {
        return Err(Error::new(
            ErrorKind::BadRequest,
            "This file is not a Bragnan memory export (version 1).",
        ));
    }
    let limits = [
        e.items.len() <= 50_000,
        e.entities.len() <= 20_000,
        e.sources.len() <= 2_000,
        e.contexts.len() <= 5_000,
    ];
    if limits.iter().any(|ok| !ok) {
        return Err(Error::new(
            ErrorKind::PayloadTooLarge,
            "This export is too large to import at once.",
        ));
    }
    let ws = crate::store::personal_workspace(tx).await?;
    let locale = crate::store::user_locale(tx).await?;
    let mut report = ImportReport::default();

    let mut ctx_map: HashMap<Uuid, Uuid> = HashMap::new();
    for c in &e.contexts {
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM contexts WHERE user_id = app_user() AND lower(title) = lower($1) AND merged_into IS NULL LIMIT 1",
        )
        .bind(&c.title)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
        let id = match existing {
            Some(id) => id,
            None => {
                let kind = if crate::contexts::KINDS.contains(&c.kind.as_str()) {
                    c.kind.as_str()
                } else {
                    "topic"
                };
                let created = crate::contexts::create(
                    tx,
                    scope,
                    ws,
                    &c.title,
                    kind,
                    crate::lang::ts_config(&locale),
                    "user",
                )
                .await?;
                report.contexts += 1;
                created.id
            }
        };
        ctx_map.insert(c.id, id);
    }

    let mut ent_map: HashMap<Uuid, Uuid> = HashMap::new();
    for en in &e.entities {
        let r = EntityRef {
            name: en.name.clone(),
            kind: en.kind.clone(),
        };
        match crate::graph::ensure_entity(tx, scope, ws, &r, "import").await {
            Ok(id) => {
                ent_map.insert(en.id, id);
                report.entities += 1;
            }
            Err(_) => report.skipped += 1,
        }
    }
    for p in &e.people {
        let Some(id) = ent_map.get(&p.entity_id) else {
            continue;
        };
        let fields = crate::people::PersonFields {
            first_name: p.first_name.clone().map(Some),
            last_name: p.last_name.clone().map(Some),
            nickname: p.nickname.clone().map(Some),
            relationship: p.relationship.clone().map(Some),
            birthday: match (p.birth_day, p.birth_month) {
                (Some(d), Some(m)) => Some(Some((d, m, p.birth_year))),
                _ => None,
            },
            notes: p.notes.clone().map(Some),
            remind_birthday: None,
            ..Default::default()
        };
        if crate::people::apply(tx, *id, fields, "agent").await.is_err() {
            report.skipped += 1;
        } else if p.is_self {
            crate::people::mark_self_if_none(tx, *id).await?;
        }
    }
    for r in &e.relations {
        if let (Some(a), Some(b)) = (ent_map.get(&r.from_id), ent_map.get(&r.to_id)) {
            let status = if crate::store::STATUSES.contains(&r.status.as_str()) {
                r.status.as_str()
            } else {
                "inferred"
            };
            if crate::graph::relate(tx, scope, *a, *b, &r.kind, status, None, None)
                .await
                .is_ok()
            {
                report.relations += 1;
            }
        }
    }
    let mut src_map: HashMap<Uuid, Uuid> = HashMap::new();
    for s in &e.sources {
        let Some(text) = &s.text else { continue };
        let added = crate::ingest::add(
            tx,
            scope,
            crate::ingest::NewSource {
                workspace_id: Some(ws),
                context_id: s.context_id.and_then(|c| ctx_map.get(&c).copied()),
                kind: "import".into(),
                title: Some(s.title.clone()),
                origin: s.origin.clone(),
                mime: if s.mime == "text/markdown" {
                    "text/markdown".into()
                } else {
                    "text/plain".into()
                },
                bytes: text.as_bytes().to_vec(),
                shared: false,
                knowledge: false,
            },
        )
        .await;
        match added {
            Ok(a) => {
                src_map.insert(s.id, a.source().id);
                report.sources += 1;
            }
            Err(_) => report.skipped += 1,
        }
    }
    // Current items only; history is kept in the export file itself.
    for i in e.items.iter().filter(|i| i.superseded_at.is_none()) {
        let about: Vec<EntityRef> = i
            .about
            .iter()
            .filter_map(|id| e.entities.iter().find(|x| x.id == *id))
            .map(|x| EntityRef {
                name: x.name.clone(),
                kind: x.kind.clone(),
            })
            .collect();
        let new = NewMemory {
            workspace_id: Some(ws),
            context_id: i.context_id.and_then(|c| ctx_map.get(&c).copied()),
            layer: i.layer.clone(),
            content: i.content.clone(),
            fact_key: i.fact_key.clone(),
            about,
            status: i.status.clone(),
            confidence: Some(i.confidence),
            importance: Some(i.importance),
            sensitivity: Some(i.sensitivity.clone()),
            author: "import".into(),
            source_id: i.source_id.and_then(|s| src_map.get(&s).copied()),
            chunk_id: None,
            message_id: None,
            run_id: None,
            valid_from: i.valid_from,
            valid_to: i.valid_to,
            shared: false,
        };
        match crate::store::remember(tx, scope, new).await {
            Ok(Remembered::Duplicate { .. }) => report.duplicates += 1,
            Ok(r) if r.item().is_some() => report.items += 1,
            _ => report.skipped += 1,
        }
    }
    Ok(report)
}
