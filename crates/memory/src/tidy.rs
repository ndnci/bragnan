//! Tidying the memory (ADR-0191): memories that say the same thing become one, those that contradict each other are put
//! to their owner, and so are those that no longer hold. Finding them takes no model; saying whether two alike memories
//! mean the same does, and is done by `bragnan_agent::memory_tidy`.
//!
//! Nothing is lost: what was put together stays behind what it became, and can be taken apart again. Forgetting that one
//! forgets them all.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_core::redact::looks_like_secret;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::forget;
use crate::store::{self, ITEM_COLUMNS, MAX_CONTENT_CHARS, MemoryItem, reliability};

/// Memories compared with each other, the latest ones.
const COMPARED: i64 = 1500;
/// Groups looked at in one go, the closest first.
pub const GROUPS: usize = 12;
/// Memories in one group.
pub const TOGETHER: usize = 5;
/// From this share of their words on, two memories are alike.
const WORDS: f32 = 0.55;
/// The same by their vectors: a low bar, since a model then says whether they mean the same.
const CLOSE: f64 = 0.09;
/// Proposals that wait at the same time: a longer list is one nobody reads.
pub const WAITING: i64 = 20;
/// A date that passed this long ago makes a memory one of the past.
const PAST_DAYS: i32 = 30;
/// Something unsure that never served for this long.
const UNSURE_DAYS: i32 = 90;
/// How long what was put together can be taken apart.
const UNDO_DAYS: i32 = 30;
/// How long what was decided is kept: to take it apart, and not to ask the same again.
const KEPT_DAYS: i32 = 180;

/// A memory in a proposal.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = MemoryTidyItem)]
pub struct Memory {
    pub id: Uuid,
    pub content: String,
    /// `user`, `agent`, `document` or `import`.
    pub author: String,
    #[serde(with = "time::serde::rfc3339")]
    pub observed_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = MemoryTidy)]
pub struct Tidy {
    pub id: Uuid,
    /// `merge`: one text for all of them. `forget`: it goes.
    pub kind: String,
    /// `same`, `past` (its date is over) or `unsure` (a guess that never served).
    pub why: String,
    /// `proposed` or `done`.
    pub status: String,
    pub by_itself: bool,
    pub memories: Vec<Memory>,
    pub content: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    items: Vec<Uuid>,
    content: Option<String>,
    why: String,
    status: String,
    by_itself: bool,
    result_id: Option<Uuid>,
    created_at: OffsetDateTime,
    decided_at: Option<OffsetDateTime>,
}

const COLUMNS: &str = "id, kind, items, content, why, status, by_itself, result_id, created_at, decided_at";

/// The person's own memories that count now, the latest first.
async fn current(tx: &mut Tx) -> Result<Vec<MemoryItem>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM memory_items m
         WHERE m.user_id = app_user() AND m.superseded_at IS NULL AND m.conflicts_with IS NULL
           AND NOT EXISTS (SELECT 1 FROM memory_items o WHERE o.conflicts_with = m.id AND o.superseded_at IS NULL)
         ORDER BY m.updated_at DESC, m.id LIMIT $1"
    )))
    .bind(COMPARED)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The words of each text, as numbers in order: a thousand texts are compared with each other in an instant.
fn words(items: &[MemoryItem]) -> Vec<Vec<usize>> {
    let mut known: HashMap<String, usize> = HashMap::new();
    items
        .iter()
        .map(|m| {
            let mut of: Vec<usize> = m
                .content
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(|w| {
                    let new = known.len();
                    *known.entry(w.to_lowercase()).or_insert(new)
                })
                .collect();
            of.sort_unstable();
            of.dedup();
            of
        })
        .collect()
}

/// The share of their words two texts have in common.
fn shared(a: &[usize], b: &[usize]) -> f32 {
    let (mut i, mut j, mut both) = (0, 0, 0usize);
    while let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
        both += usize::from(x == y);
        i += usize::from(x <= y);
        j += usize::from(y <= x);
    }
    both as f32 / (a.len() + b.len() - both).max(1) as f32
}

fn pair(a: Uuid, b: Uuid) -> (Uuid, Uuid) {
    if a < b { (a, b) } else { (b, a) }
}

/// Groups of memories that may say the same, the closest first, those looked at before left out. `model`: whose vectors
/// to compare; without any, their words alone.
pub async fn alike(tx: &mut Tx, model: Option<&str>) -> Result<Vec<Vec<MemoryItem>>, Error> {
    let items = current(tx).await?;
    let ids: Vec<Uuid> = items.iter().map(|m| m.id).collect();
    let mut close: BTreeMap<(Uuid, Uuid), f64> = BTreeMap::new();
    let said = words(&items);
    for i in 0..items.len() {
        for j in i + 1..items.len() {
            let share = shared(&said[i], &said[j]);
            if share >= WORDS {
                close.insert(pair(items[i].id, items[j].id), f64::from(share));
            }
        }
    }
    if let Some(model) = model {
        let near: Vec<(Uuid, Uuid, f64)> = sqlx::query_as(
            "SELECT a.target_id, b.target_id, (a.embedding <=> b.embedding)::float8 AS far
             FROM embeddings a JOIN embeddings b ON b.target_kind = 'memory' AND b.model = a.model AND b.dim = a.dim
                  AND b.target_id = ANY($2) AND b.target_id > a.target_id
             WHERE a.target_kind = 'memory' AND a.model = $1 AND a.target_id = ANY($2)
               AND (a.embedding <=> b.embedding) < $3
             ORDER BY far LIMIT 200",
        )
        .bind(model)
        .bind(&ids)
        .bind(CLOSE)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        for (a, b, far) in near {
            let c = close.entry(pair(a, b)).or_default();
            *c = c.max(1.0 - far);
        }
    }
    let seen: HashSet<(Uuid, Uuid)> =
        sqlx::query_as("SELECT a, b FROM memory_tidy_seen WHERE a = ANY($1) AND b = ANY($1)")
            .bind(&ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?
            .into_iter()
            .collect();
    let waiting: HashSet<Uuid> =
        sqlx::query_scalar("SELECT unnest(items) FROM memory_tidy WHERE status = 'proposed'")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?
            .into_iter()
            .collect();
    let mut close: Vec<((Uuid, Uuid), f64)> = close
        .into_iter()
        .filter(|((a, b), _)| !seen.contains(&(*a, *b)) && !waiting.contains(a) && !waiting.contains(b))
        .collect();
    close.sort_by(|x, y| y.1.total_cmp(&x.1));
    let mut by_id: HashMap<Uuid, MemoryItem> = items.into_iter().map(|m| (m.id, m)).collect();
    Ok(groups(close.into_iter().map(|(p, _)| p))
        .into_iter()
        .take(GROUPS)
        .map(|g| {
            g.into_iter()
                .filter_map(|id| by_id.remove(&id))
                .collect::<Vec<_>>()
        })
        .filter(|g| g.len() > 1)
        .collect())
}

/// Pairs put together when they have a memory in common, up to [`TOGETHER`]; each memory is in one group.
fn groups(pairs: impl Iterator<Item = (Uuid, Uuid)>) -> Vec<Vec<Uuid>> {
    let mut out: Vec<Vec<Uuid>> = Vec::new();
    for (a, b) in pairs {
        let at = |id: Uuid, out: &[Vec<Uuid>]| out.iter().position(|g| g.contains(&id));
        match (at(a, &out), at(b, &out)) {
            (None, None) => out.push(vec![a, b]),
            (Some(g), None) if out[g].len() < TOGETHER => out[g].push(b),
            (None, Some(g)) if out[g].len() < TOGETHER => out[g].push(a),
            _ => {}
        }
    }
    out
}

/// These were looked at together: not again, until one of them changes.
pub async fn seen(tx: &mut Tx, scope: Scope, group: &[Uuid]) -> Result<(), Error> {
    for (i, a) in group.iter().enumerate() {
        for b in &group[i + 1..] {
            let (a, b) = pair(*a, *b);
            sqlx::query(
                "INSERT INTO memory_tidy_seen (tenant_id, user_id, a, b) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
            )
            .bind(scope.tenant_id)
            .bind(scope.user_id)
            .bind(a)
            .bind(b)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        }
    }
    Ok(())
}

async fn waiting(tx: &mut Tx) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT count(*) FROM memory_tidy WHERE status = 'proposed'")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Proposes to forget what no longer holds: a date that is over, a guess that never served. Returns how many.
pub async fn past(tx: &mut Tx, scope: Scope) -> Result<u64, Error> {
    // What was decided long ago is asked again, if it still applies.
    sqlx::query("DELETE FROM memory_tidy WHERE status <> 'proposed' AND decided_at < now() - make_interval(days => $1)")
        .bind(KEPT_DAYS)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let room = WAITING - waiting(tx).await?;
    if room <= 0 {
        return Ok(0);
    }
    let found: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT m.id, CASE WHEN m.valid_to < now() - make_interval(days => $1) THEN 'past' ELSE 'unsure' END
         FROM memory_items m
         WHERE m.user_id = app_user() AND m.superseded_at IS NULL AND m.conflicts_with IS NULL AND m.importance < 0.8
           AND NOT EXISTS (SELECT 1 FROM memory_tidy t WHERE t.items @> ARRAY[m.id])
           AND (m.valid_to < now() - make_interval(days => $1)
                OR (m.status = 'hypothesis' AND m.mentions = 1
                    AND greatest(m.updated_at, coalesce(m.last_used_at, m.updated_at)) < now() - make_interval(days => $2)))
         ORDER BY m.updated_at LIMIT $3",
    )
    .bind(PAST_DAYS)
    .bind(UNSURE_DAYS)
    .bind(room)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (id, why) in &found {
        insert(tx, scope, "forget", &[*id], None, why).await?;
    }
    Ok(found.len() as u64)
}

async fn insert(
    tx: &mut Tx,
    scope: Scope,
    kind: &str,
    items: &[Uuid],
    content: Option<&str>,
    why: &str,
) -> Result<Uuid, Error> {
    let id = new_id();
    sqlx::query(
        "INSERT INTO memory_tidy (id, tenant_id, user_id, kind, items, content, why) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(kind)
    .bind(items)
    .bind(content)
    .bind(why)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(id)
}

/// The numbers of a text: a date, an amount, a street number.
fn numbers(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_numeric())
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether each number of a text is in one of these.
pub fn numbers_from(text: &str, of: &[&str]) -> bool {
    let known: BTreeSet<String> = of.iter().flat_map(|t| numbers(t)).collect();
    numbers(text).is_subset(&known)
}

/// Whether one text can stand for these: of a length to be kept, no secret, and no number that none of them had.
pub fn holds(content: &str, of: &[MemoryItem]) -> bool {
    let known: BTreeSet<String> = of.iter().flat_map(|m| numbers(&m.content)).collect();
    let chars = content.trim().chars().count();
    (1..=MAX_CONTENT_CHARS).contains(&chars)
        && !looks_like_secret(content)
        && numbers(content).is_subset(&known)
}

/// Proposes one text for these memories. `None`: enough proposals wait already.
pub async fn propose(
    tx: &mut Tx,
    scope: Scope,
    of: &[MemoryItem],
    content: &str,
) -> Result<Option<Uuid>, Error> {
    if waiting(tx).await? >= WAITING {
        return Ok(None);
    }
    let ids: Vec<Uuid> = of.iter().map(|m| m.id).collect();
    insert(tx, scope, "merge", &ids, Some(content.trim()), "same")
        .await
        .map(Some)
}

/// Two memories that cannot both be true: their owner settles it, where contradictions are settled. The one observed last
/// is the one in question, as when it is learned.
pub async fn contradict(tx: &mut Tx, a: &MemoryItem, b: &MemoryItem) -> Result<(), Error> {
    let (old, new) = if (a.observed_at, a.id) < (b.observed_at, b.id) {
        (a, b)
    } else {
        (b, a)
    };
    sqlx::query(
        "UPDATE memory_items SET conflicts_with = $2 WHERE id = $1 AND conflicts_with IS NULL AND superseded_at IS NULL",
    )
    .bind(new.id)
    .bind(old.id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

async fn owned(tx: &mut Tx, id: Uuid) -> Result<Row, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM memory_tidy WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

fn gone() -> Error {
    Error::new(
        ErrorKind::Conflict,
        "One of these memories changed since: this is not proposed any more.",
    )
}

/// The memories of a proposal, when each of them still counts.
async fn still(tx: &mut Tx, ids: &[Uuid]) -> Result<Option<Vec<MemoryItem>>, Error> {
    let found: Vec<MemoryItem> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM memory_items m
         WHERE m.id = ANY($1) AND m.user_id = app_user() AND m.superseded_at IS NULL
         ORDER BY array_position($1, m.id)"
    )))
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok((found.len() == ids.len()).then_some(found))
}

/// Does what is proposed. `content`: the text as the person changed it.
pub async fn accept(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    content: Option<&str>,
    by_itself: bool,
) -> Result<(), Error> {
    let row = owned(tx, id).await?;
    if row.status != "proposed" {
        return Err(gone());
    }
    let Some(of) = still(tx, &row.items).await? else {
        return Err(gone());
    };
    if row.kind == "forget" {
        // Its proposal goes with it.
        for m in &of {
            forget::forget_item(tx, m.id).await?;
        }
        return Ok(());
    }
    let content = content.or(row.content.as_deref()).unwrap_or_default().trim();
    if content.is_empty() {
        return Err(Error::field("content", "required"));
    }
    if content.chars().count() > MAX_CONTENT_CHARS {
        return Err(Error::field("content", "too_long"));
    }
    if looks_like_secret(content) {
        return Err(Error::field("content", "contains_secret"));
    }
    let made = merge(tx, scope, &of, content).await?;
    sqlx::query(
        "UPDATE memory_tidy SET status = 'done', decided_at = now(), content = $2, result_id = $3, by_itself = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(content)
    .bind(made)
    .bind(by_itself)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Leaves these memories as they are; it is not proposed again.
pub async fn refuse(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let row = owned(tx, id).await?;
    if row.status != "proposed" {
        return Err(gone());
    }
    sqlx::query("UPDATE memory_tidy SET status = 'refused', decided_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// One memory in the place of several. It takes after the most trusted of them, then the latest.
async fn merge(tx: &mut Tx, scope: Scope, of: &[MemoryItem], content: &str) -> Result<Uuid, Error> {
    let first = of
        .iter()
        .max_by_key(|m| (reliability(&m.author, &m.status), m.observed_at, m.id))
        .ok_or_else(gone)?;
    let ids: Vec<Uuid> = of.iter().map(|m| m.id).collect();
    let id = new_id();
    let locale = store::user_locale(tx).await?;
    // Before the new one: a key belongs to one memory at a time.
    sqlx::query("UPDATE memory_items SET superseded_at = now() WHERE id = ANY($1)")
        .bind(&ids)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO memory_items (id, tenant_id, workspace_id, user_id, context_id, layer, content, fact_key, subject_id,
                                   status, confidence, importance, sensitivity, author, source_id, chunk_id, message_id,
                                   run_id, valid_from, valid_to, observed_at, version, mentions, last_used_at, content_hash,
                                   shared, lang)
         SELECT $2, m.tenant_id, m.workspace_id, m.user_id, m.context_id, m.layer, $3,
                (SELECT o.fact_key FROM memory_items o WHERE o.id = ANY($4) AND o.fact_key IS NOT NULL
                  ORDER BY (o.id = m.id) DESC, o.observed_at DESC LIMIT 1),
                m.subject_id, m.status, m.confidence, s.importance, s.sensitivity, m.author,
                -- Of a document only when they all are of that one: otherwise it does not go with the document.
                CASE WHEN s.of_one THEN m.source_id END, CASE WHEN s.of_one THEN m.chunk_id END,
                m.message_id, m.run_id, m.valid_from, m.valid_to, s.observed_at, 1, s.mentions, s.last_used_at, $5,
                -- Shared only when each of them was: nobody reads more than before.
                s.shared, $6::regconfig
         FROM memory_items m, (SELECT max(importance) AS importance, max(sensitivity) AS sensitivity,
                                      max(observed_at) AS observed_at, sum(mentions)::integer AS mentions,
                                      max(last_used_at) AS last_used_at, bool_and(shared) AS shared,
                                      count(source_id) = count(*) AND count(DISTINCT source_id) = 1 AS of_one
                               FROM memory_items WHERE id = ANY($4)) s
         WHERE m.id = $1",
    )
    .bind(first.id)
    .bind(id)
    .bind(content)
    .bind(&ids)
    .bind(store::content_hash(content))
    .bind(store::text_config(content, &locale))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("UPDATE memory_items SET merged_into = $2 WHERE id = ANY($1)")
        .bind(&ids)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO memory_mentions (memory_id, entity_id, tenant_id, user_id)
         SELECT DISTINCT $1::uuid, entity_id, $3::uuid, $4::uuid FROM memory_mentions WHERE memory_id = ANY($2)",
    )
    .bind(id)
    .bind(&ids)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(id)
}

/// Takes apart what was put together: each memory counts again as it was.
pub async fn undo(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let row = owned(tx, id).await?;
    let (Some(made), "merge", "done") = (row.result_id, row.kind.as_str(), row.status.as_str()) else {
        return Err(gone());
    };
    // Changed by the person since: their text is what counts.
    let untouched: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memory_items WHERE id = $1 AND superseded_at IS NULL)",
    )
    .bind(made)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if !untouched {
        return Err(gone());
    }
    sqlx::query(
        "UPDATE memory_tidy SET status = 'refused', decided_at = now(), result_id = NULL WHERE id = $1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("UPDATE memory_items SET merged_into = NULL WHERE merged_into = $1")
        .bind(made)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    // The one that was made goes without a trace: its text was never the person's.
    sqlx::query("DELETE FROM memory_items WHERE id = $1 AND user_id = app_user()")
        .bind(made)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE memory_items SET superseded_at = NULL WHERE id = ANY($1)")
        .bind(&row.items)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    seen(tx, scope, &row.items).await
}

/// What waits for the person, then what was put together lately and can be taken apart.
pub async fn list(tx: &mut Tx) -> Result<Vec<Tidy>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM memory_tidy
         WHERE status = 'proposed' OR (status = 'done' AND decided_at > now() - make_interval(days => {UNDO_DAYS}))
         ORDER BY status = 'proposed' DESC, coalesce(decided_at, created_at) DESC, id LIMIT 100"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let ids: Vec<Uuid> = rows.iter().flat_map(|r| r.items.iter().copied()).collect();
    let memories: HashMap<Uuid, (Memory, bool)> = sqlx::query_as::<
        _,
        (Uuid, String, String, OffsetDateTime, bool),
    >(
        "SELECT id, content, author, observed_at, superseded_at IS NULL FROM memory_items WHERE id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?
    .into_iter()
    .map(|(id, content, author, observed_at, counts)| {
        let m = Memory {
            id,
            content,
            author,
            observed_at,
        };
        (id, (m, counts))
    })
    .collect();
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let of: Vec<&(Memory, bool)> = r.items.iter().filter_map(|id| memories.get(id)).collect();
            // Changed by the person since it was proposed: there is nothing left to propose.
            let stale = r.status == "proposed" && of.iter().any(|(_, counts)| !counts);
            (!stale && of.len() == r.items.len()).then(|| Tidy {
                id: r.id,
                kind: r.kind,
                why: r.why,
                status: r.status,
                by_itself: r.by_itself,
                memories: of.into_iter().map(|(m, _)| m.clone()).collect(),
                content: r.content,
                created_at: r.created_at,
                decided_at: r.decided_at,
            })
        })
        .collect())
}

/// How many memories of the person count now.
pub async fn count(tx: &mut Tx) -> Result<i64, Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM memory_items WHERE user_id = app_user() AND superseded_at IS NULL",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// The memories a text may be about, those that share the most of their words with it first, then who the person is. No
/// model is asked.
pub async fn near(tx: &mut Tx, text: &str, limit: usize) -> Result<Vec<MemoryItem>, Error> {
    // The words that say something: short ones are in every text.
    let words = |t: &str| -> HashSet<String> {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() > 3)
            .map(str::to_lowercase)
            .collect()
    };
    let of = words(text);
    let mut all: Vec<(usize, bool, MemoryItem)> = current(tx)
        .await?
        .into_iter()
        .map(|m| {
            let share = words(&m.content);
            let both = share.intersection(&of).count() * 100 / share.len().max(1);
            let who = m.layer == "profile" || m.fact_key.is_some();
            (both, who, m)
        })
        .filter(|(both, who, _)| *both > 0 || *who)
        .collect();
    // The order of those that are equal is kept: the latest first.
    all.sort_by_key(|&(both, who, _)| std::cmp::Reverse((both, who)));
    Ok(all.into_iter().take(limit).map(|(_, _, m)| m).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_memory_is_in_one_group_and_groups_stay_small() {
        let ids: Vec<Uuid> = (0..9).map(|n| Uuid::from_u128(n + 1)).collect();
        let g = groups(
            [
                (ids[0], ids[1]),
                (ids[1], ids[2]),
                (ids[3], ids[4]),
                (ids[2], ids[3]),
            ]
            .into_iter(),
        );
        assert_eq!(g, [vec![ids[0], ids[1], ids[2]], vec![ids[3], ids[4]]]);
        let chain = groups(ids.windows(2).map(|w| (w[0], w[1])));
        assert!(chain.iter().all(|g| g.len() <= TOGETHER));
        assert_eq!(
            chain.iter().flatten().collect::<HashSet<_>>().len(),
            chain.iter().flatten().count()
        );
    }

    #[test]
    fn texts_share_words() {
        assert_eq!(shared(&[1, 2, 3], &[1, 2, 3]), 1.0);
        assert_eq!(shared(&[1, 2, 3, 4], &[2, 4, 5]), 0.4);
        assert_eq!((shared(&[], &[]), shared(&[1], &[])), (0.0, 0.0));
    }

    #[test]
    fn numbers_are_read_whole() {
        assert_eq!(
            numbers("Born 14/07/1988, flat 3b"),
            ["07", "14", "1988", "3"].map(str::to_owned).into()
        );
    }
}
