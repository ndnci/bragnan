//! Forgetting (M-007).
//!
//! Forgetting an item removes every version of it, its vectors, the relations derived from it,
//! entities the agent created only for it, and marks the summaries that covered it as stale. A
//! tombstone (content hash only) keeps the same statement from being learned again from other
//! material; the user can still add it back explicitly. Forgetting a source or a message removes
//! what was derived from it the same way. Everything happens in the caller's transaction, so a
//! failure leaves nothing half-deleted.

use std::collections::HashSet;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Forgotten {
    pub items: u64,
    pub sources: u64,
    pub chunks: u64,
    pub entities: u64,
    pub messages: u64,
}

impl Forgotten {
    fn add(&mut self, o: Forgotten) {
        self.items += o.items;
        self.sources += o.sources;
        self.chunks += o.chunks;
        self.entities += o.entities;
        self.messages += o.messages;
    }
}

async fn tombstone_and_collect(
    tx: &mut Tx,
    item_ids: &[Uuid],
) -> Result<(HashSet<Uuid>, HashSet<Uuid>), Error> {
    if item_ids.is_empty() {
        return Ok(Default::default());
    }
    sqlx::query(
        "INSERT INTO memory_tombstones (tenant_id, user_id, content_hash)
         SELECT tenant_id, user_id, content_hash FROM memory_items WHERE id = ANY($1) AND user_id = app_user()
         ON CONFLICT DO NOTHING",
    )
    .bind(item_ids)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    collect(tx, item_ids).await
}

/// The topics and the people or things that items are about.
async fn collect(tx: &mut Tx, item_ids: &[Uuid]) -> Result<(HashSet<Uuid>, HashSet<Uuid>), Error> {
    let contexts: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT context_id FROM memory_items WHERE id = ANY($1) AND context_id IS NOT NULL",
    )
    .bind(item_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let entities: Vec<Uuid> = sqlx::query_scalar(
        "SELECT entity_id FROM memory_mentions WHERE memory_id = ANY($1)
         UNION SELECT subject_id FROM memory_items WHERE id = ANY($1) AND subject_id IS NOT NULL",
    )
    .bind(item_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok((contexts.into_iter().collect(), entities.into_iter().collect()))
}

/// Entities the agent created that nothing refers to any more.
async fn drop_orphans(tx: &mut Tx, candidates: &HashSet<Uuid>) -> Result<u64, Error> {
    if candidates.is_empty() {
        return Ok(0);
    }
    let ids: Vec<Uuid> = candidates.iter().copied().collect();
    let n = sqlx::query(
        "DELETE FROM entities e WHERE e.id = ANY($1) AND e.user_id = app_user() AND e.author <> 'user'
           AND NOT EXISTS (SELECT 1 FROM memory_mentions mm WHERE mm.entity_id = e.id)
           AND NOT EXISTS (SELECT 1 FROM memory_items m WHERE m.subject_id = e.id)
           AND NOT EXISTS (SELECT 1 FROM relations r WHERE r.from_id = e.id OR r.to_id = e.id)
           AND NOT EXISTS (SELECT 1 FROM people p WHERE p.entity_id = e.id
                           AND (p.notes IS NOT NULL OR p.birth_day IS NOT NULL OR p.remind_birthday))",
    )
    .bind(&ids)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    Ok(n)
}

async fn mark_stale(tx: &mut Tx, contexts: &HashSet<Uuid>) -> Result<(), Error> {
    if contexts.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = contexts.iter().copied().collect();
    sqlx::query("UPDATE contexts SET summary_stale = true, updated_at = now() WHERE id = ANY($1)")
        .bind(&ids)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

async fn owned_item(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let owner: Option<bool> =
        sqlx::query_scalar("SELECT user_id = app_user() FROM memory_items WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    match owner {
        None => Err(Error::not_found()),
        Some(false) => Err(Error::new(
            ErrorKind::Forbidden,
            "This memory was shared with you: only its owner can delete it.",
        )),
        Some(true) => Ok(()),
    }
}

/// Forgets an item and all its versions.
pub async fn forget_item(tx: &mut Tx, id: Uuid) -> Result<Forgotten, Error> {
    owned_item(tx, id).await?;
    let ids: Vec<Uuid> = crate::store::versions(tx, id)
        .await?
        .into_iter()
        .map(|v| v.id)
        .collect();
    // Items in conflict with one of these are about the same thing: they go too.
    let conflicting: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM memory_items WHERE conflicts_with = ANY($1)")
            .bind(&ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    let all: Vec<Uuid> = ids.into_iter().chain(conflicting).collect();
    let (contexts, entities) = tombstone_and_collect(tx, &all).await?;
    let items = sqlx::query("DELETE FROM memory_items WHERE id = ANY($1) AND user_id = app_user()")
        .bind(&all)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    mark_stale(tx, &contexts).await?;
    let entities = drop_orphans(tx, &entities).await?;
    Ok(Forgotten {
        items,
        entities,
        ..Default::default()
    })
}

/// Takes one memory away without those it came after: what it says is not learned again.
pub(crate) async fn take_away(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let (contexts, entities) = tombstone_and_collect(tx, &[id]).await?;
    sqlx::query("DELETE FROM memory_items WHERE id = $1 AND user_id = app_user()")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    mark_stale(tx, &contexts).await?;
    drop_orphans(tx, &entities).await?;
    Ok(())
}

/// Forgets a document (and its earlier versions): text, chunks, vectors and what was learned from it.
pub async fn forget_source(tx: &mut Tx, id: Uuid) -> Result<Forgotten, Error> {
    let owner: Option<(bool, bool)> =
        sqlx::query_as("SELECT user_id = app_user(), knowledge FROM sources WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    match owner {
        None => return Err(Error::not_found()),
        Some((_, true)) => {
            return Err(Error::new(
                ErrorKind::Forbidden,
                "This document is in a knowledge base: its space's administrators remove it there.",
            ));
        }
        Some((false, _)) => {
            return Err(Error::new(
                ErrorKind::Forbidden,
                "Only its owner can delete this document.",
            ));
        }
        Some((true, false)) => {}
    }
    let sources: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE chain(id, replaces_id) AS (
             SELECT id, replaces_id FROM sources WHERE id = $1
             UNION SELECT s.id, s.replaces_id FROM sources s JOIN chain c ON s.id = c.replaces_id
         ) SELECT id FROM chain",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let items: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM memory_items WHERE source_id = ANY($1)")
        .bind(&sources)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    let (mut contexts, entities) = tombstone_and_collect(tx, &items).await?;
    let ctx: Vec<Uuid> =
        sqlx::query_scalar("SELECT context_id FROM sources WHERE id = ANY($1) AND context_id IS NOT NULL")
            .bind(&sources)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    contexts.extend(ctx);
    let chunks: i64 = sqlx::query_scalar("SELECT count(*) FROM chunks WHERE source_id = ANY($1)")
        .bind(&sources)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    // Memory items, chunks, vectors (trigger) and relations go with the source (cascade).
    let n = sqlx::query("DELETE FROM sources WHERE id = ANY($1) AND user_id = app_user()")
        .bind(&sources)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    mark_stale(tx, &contexts).await?;
    let entities = drop_orphans(tx, &entities).await?;
    Ok(Forgotten {
        items: items.len() as u64,
        sources: n,
        chunks: chunks as u64,
        entities,
        messages: 0,
    })
}

/// Takes documents and what a conversation taught away, as if they had never been: unlike forgetting, the
/// same can be learned again, and what it had replaced counts again. `since`: when they came, so that only
/// the people and things known from then on go with them.
pub async fn take_back(
    tx: &mut Tx,
    documents: &[Uuid],
    conversation: Option<Uuid>,
    since: OffsetDateTime,
) -> Result<Forgotten, Error> {
    let items: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM memory_items WHERE user_id = app_user()
           AND (source_id = ANY ($1) OR run_id IN (SELECT id FROM runs WHERE conversation_id = $2))",
    )
    .bind(documents)
    .bind(conversation)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    // Each version that stays is linked to the last one before those that go.
    let links: Vec<(Uuid, Option<Uuid>, bool)> = sqlx::query_as(
        "WITH RECURSIVE back(id, before, alone) AS (
             SELECT m.id, m.previous_id, m.superseded_at IS NULL AND m.conflicts_with IS NULL
               FROM memory_items m WHERE m.id = ANY ($1)
             UNION ALL
             SELECT b.id, p.previous_id, b.alone FROM back b JOIN memory_items p ON p.id = b.before
              WHERE p.id = ANY ($1)
         ) SELECT id, before, alone FROM back WHERE before IS NULL OR before <> ALL ($1)",
    )
    .bind(&items)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (id, before, _) in &links {
        sqlx::query("UPDATE memory_items SET previous_id = $2 WHERE previous_id = $1 AND id <> ALL ($3)")
            .bind(id)
            .bind(before)
            .bind(&items)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    let (contexts, known) = collect(tx, &items).await?;
    let known: Vec<Uuid> = known.into_iter().collect();
    let gone = sqlx::query("DELETE FROM memory_items WHERE id = ANY ($1) AND user_id = app_user()")
        .bind(&items)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    let again: Vec<Uuid> = links
        .into_iter()
        .filter_map(|(_, before, alone)| before.filter(|_| alone))
        .collect();
    sqlx::query(
        "UPDATE memory_items SET valid_to = CASE WHEN valid_to = superseded_at THEN NULL ELSE valid_to END,
                superseded_at = NULL, updated_at = now()
         WHERE id = ANY ($1) AND user_id = app_user()",
    )
    .bind(&again)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let chunks: i64 = sqlx::query_scalar("SELECT count(*) FROM chunks WHERE source_id = ANY ($1)")
        .bind(documents)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let sources =
        sqlx::query("DELETE FROM sources WHERE id = ANY ($1) AND user_id = app_user() AND NOT knowledge")
            .bind(documents)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?
            .rows_affected();
    mark_stale(tx, &contexts).await?;
    // Whom and what was only known from there. Relations go with them.
    let entities = sqlx::query(
        "DELETE FROM entities e WHERE e.user_id = app_user() AND e.author <> 'user' AND e.created_at >= $1
           AND e.id = ANY ($2)
           AND NOT EXISTS (SELECT 1 FROM memory_mentions mm WHERE mm.entity_id = e.id)
           AND NOT EXISTS (SELECT 1 FROM memory_items m WHERE m.subject_id = e.id)",
    )
    .bind(since)
    .bind(&known)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    Ok(Forgotten {
        items: gone,
        sources,
        chunks: chunks as u64,
        entities,
        messages: 0,
    })
}

/// Deletes a message and what was learned from it; the context's routing words are rebuilt.
pub async fn forget_message(tx: &mut Tx, id: Uuid) -> Result<Forgotten, Error> {
    let row: Option<(bool, Option<Uuid>)> =
        sqlx::query_as("SELECT user_id = app_user(), context_id FROM messages WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let Some((true, context)) = row else {
        return Err(Error::not_found());
    };
    let items: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM memory_items WHERE message_id = $1")
        .bind(id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    let mut out = Forgotten::default();
    for item in items {
        if let Ok(f) = forget_item(tx, item).await {
            out.add(f);
        }
    }
    out.messages = sqlx::query("DELETE FROM messages WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if let Some(c) = context {
        crate::contexts::rebuild_keywords(tx, c).await?;
        mark_stale(tx, &HashSet::from([c])).await?;
    }
    Ok(out)
}

/// Forgets a context: its memories, its documents and, when asked, its messages.
pub async fn forget_context(tx: &mut Tx, id: Uuid, with_messages: bool) -> Result<Forgotten, Error> {
    let owned: Option<bool> = sqlx::query_scalar("SELECT user_id = app_user() FROM contexts WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    if owned != Some(true) {
        return Err(Error::not_found());
    }
    let mut out = Forgotten::default();
    let items: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM memory_items WHERE context_id = $1 AND superseded_at IS NULL AND user_id = app_user()",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for item in items {
        if let Ok(f) = forget_item(tx, item).await {
            out.add(f);
        }
    }
    let sources: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sources WHERE context_id = $1 AND user_id = app_user()")
            .bind(id)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    for s in sources {
        if let Ok(f) = forget_source(tx, s).await {
            out.add(f);
        }
    }
    if with_messages {
        out.messages = sqlx::query("DELETE FROM messages WHERE context_id = $1 AND user_id = app_user()")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?
            .rows_affected();
    }
    sqlx::query("DELETE FROM contexts WHERE id = $1 OR merged_into = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(out)
}

/// Erases the user's whole memory (items, documents, entities, contexts, vectors, tombstones).
/// Conversations stay unless deleted separately.
pub async fn forget_everything(tx: &mut Tx) -> Result<Forgotten, Error> {
    let mut out = Forgotten::default();
    for (sql, slot) in [
        ("DELETE FROM memory_items WHERE user_id = app_user()", 0),
        // What was read again and still waits for an answer.
        ("DELETE FROM memory_finds WHERE user_id = app_user()", 9),
        ("DELETE FROM chunks WHERE user_id = app_user()", 2),
        ("DELETE FROM sources WHERE user_id = app_user()", 1),
        ("DELETE FROM entities WHERE user_id = app_user()", 3),
        (
            "UPDATE messages SET context_id = NULL WHERE user_id = app_user()",
            9,
        ),
        (
            "UPDATE conversations SET context_id = NULL WHERE user_id = app_user()",
            9,
        ),
        ("DELETE FROM contexts WHERE user_id = app_user()", 9),
        ("DELETE FROM embeddings WHERE user_id = app_user()", 9),
        ("DELETE FROM memory_tombstones WHERE user_id = app_user()", 9),
    ] {
        let n = sqlx::query(sql)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?
            .rows_affected();
        match slot {
            0 => out.items = n,
            1 => out.sources = n,
            2 => out.chunks = n,
            3 => out.entities = n,
            _ => {}
        }
    }
    Ok(out)
}
