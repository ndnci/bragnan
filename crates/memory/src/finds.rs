// Words of a test in French. cspell:ignore déménagé mois peux trouver médecin
//! What was found while the conversations of the day were read again at night (ADR-0256). Which messages are read, and what
//! becomes of a find, is here; reading them takes a model, and is done by `bragnan_agent::memory_night`.
//!
//! Only what a person wrote themselves is read, never what is private, nor what a program or an import wrote for them. A find
//! has the words it comes from: they are in that message, or it is not one.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::store::{self, NewMemory, Remembered};
use crate::{forget, normalize};

/// How far back a night goes, whatever was missed: a server that was off for a month does not read a month.
const BACK_DAYS: i32 = 7;
/// A conversation still going on is left for the next night.
const SETTLED_MINUTES: i32 = 10;
/// Messages of one night.
const MESSAGES: i64 = 400;
/// Characters of the answer a message follows: enough to understand a "yes, that one".
const BEFORE_CHARS: i32 = 400;
/// Finds that wait at the same time: a longer list is one nobody reads.
pub const WAITING: i64 = 20;
/// How long what was kept can be taken back.
const UNDO_DAYS: i32 = 30;
/// How long what was decided is kept.
const KEPT_DAYS: i32 = 180;
/// The shortest words that say where a find comes from.
const QUOTE_LEAST: usize = 3;
const QUOTE_MOST: usize = 500;

/// A message to read again.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Written {
    pub id: Uuid,
    pub content: String,
    pub context_id: Option<Uuid>,
    /// The end of the answer it follows, when there is one.
    pub before: Option<String>,
    pub created_at: OffsetDateTime,
}

/// What the person wrote since the last night, the oldest first.
pub async fn written(tx: &mut Tx) -> Result<Vec<Written>, Error> {
    sqlx::query_as(
        "SELECT m.id, m.content, coalesce(r.context_id, m.context_id) AS context_id, before.content AS before, m.created_at
         FROM messages m
         JOIN conversations v ON v.id = m.conversation_id
         JOIN runs r ON r.id = coalesce(m.run_id, (SELECT i.id FROM runs i WHERE i.input_message_id = m.id
                                                    ORDER BY i.created_at LIMIT 1))
         LEFT JOIN LATERAL (
             SELECT right(b.content, $3) AS content FROM messages b
             WHERE b.conversation_id = m.conversation_id AND b.role = 'agent' AND b.created_at < m.created_at
               AND b.created_at > m.created_at - interval '1 day'
             ORDER BY b.created_at DESC LIMIT 1
         ) before ON true
         WHERE m.user_id = app_user() AND m.role = 'user' AND NOT m.ephemeral AND m.imported IS NULL
           AND v.private IS NULL AND v.imported_from IS NULL AND v.program_history IS NULL
           AND r.trigger IN ('user', 'channel') AND r.parent_run_id IS NULL
           AND m.created_at > greatest((SELECT read_until FROM memory_nights WHERE user_id = app_user()),
                                       now() - make_interval(days => $1))
           AND m.created_at < now() - make_interval(mins => $2)
         ORDER BY m.created_at, m.id LIMIT $4",
    )
    .bind(BACK_DAYS)
    .bind(SETTLED_MINUTES)
    .bind(BEFORE_CHARS)
    .bind(MESSAGES)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Everything written until then was read again.
pub async fn read_until(tx: &mut Tx, at: OffsetDateTime) -> Result<(), Error> {
    sqlx::query("UPDATE memory_nights SET read_until = greatest(read_until, $1) WHERE user_id = app_user()")
        .bind(at)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// A person whose night has come.
#[derive(Debug, Clone, Copy, sqlx::FromRow)]
pub struct Due {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
}

/// The people whose night has come where they are, and those whose night was missed because the server was off. Somebody
/// seen for the first time is only written down: nothing from before is read again.
pub async fn due(pool: &sqlx::PgPool, now: OffsetDateTime) -> Result<Vec<Due>, Error> {
    sqlx::query(
        "INSERT INTO memory_nights (user_id, tenant_id, read_until, looked_at, tidied_at)
         SELECT id, tenant_id, $1, $1, $1 FROM users WHERE disabled_at IS NULL ON CONFLICT DO NOTHING",
    )
    .bind(now)
    .execute(pool)
    .await
    .map_err(db_err)?;
    sqlx::query_as(
        "SELECT n.tenant_id, n.user_id FROM memory_nights n JOIN users u ON u.id = n.user_id
         WHERE u.disabled_at IS NULL AND NOT u.private_mode
           AND ((extract(hour FROM $1 AT TIME ZONE u.timezone) BETWEEN 3 AND 5 AND n.looked_at < $1 - interval '20 hours')
                OR n.looked_at < $1 - interval '30 hours')
         ORDER BY n.looked_at LIMIT 500",
    )
    .bind(now)
    .fetch_all(pool)
    .await
    .map_err(db_err)
}

/// This night is being looked at: not again before the next one, however it ends. Returns when the memory was last tidied.
pub async fn begin(tx: &mut Tx) -> Result<OffsetDateTime, Error> {
    sqlx::query_scalar(
        "UPDATE memory_nights SET looked_at = now() WHERE user_id = app_user() RETURNING tidied_at",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn tidied(tx: &mut Tx) -> Result<(), Error> {
    sqlx::query("UPDATE memory_nights SET tidied_at = now() WHERE user_id = app_user()")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// What was read in a message.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub message_id: Uuid,
    pub context_id: Option<Uuid>,
    pub quote: String,
    pub layer: String,
    pub content: String,
    pub fact_key: Option<String>,
    pub sensitivity: String,
}

/// Whether these words are in that text: the same ones in the same order, whatever the capitals, the spaces and the quotes.
pub fn says(text: &str, quote: &str) -> bool {
    let plain = |s: &str| -> String {
        let s: String = s
            .chars()
            .map(|c| match c {
                '’' | '‘' | 'ʼ' => '\'',
                '“' | '”' | '«' | '»' => '"',
                c => c,
            })
            .collect();
        normalize(&s)
    };
    let quote = plain(quote);
    (QUOTE_LEAST..=QUOTE_MOST).contains(&quote.chars().count()) && plain(text).contains(&quote)
}

fn new_memory(r: &Read, run_id: Option<Uuid>, author: &str, status: &str) -> NewMemory {
    NewMemory {
        context_id: r.context_id,
        layer: r.layer.clone(),
        content: r.content.clone(),
        fact_key: r.fact_key.clone(),
        status: status.into(),
        sensitivity: Some(r.sensitivity.clone()),
        author: author.into(),
        message_id: Some(r.message_id),
        run_id,
        ..Default::default()
    }
}

/// What became of a find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// In the memory now.
    Kept,
    /// It waits for the person.
    Asked,
    /// Known already, forgotten by the person, or no room for one more question.
    Nothing,
}

/// Keeps a find at once, or puts it to the person. One that contradicts what is surer waits under **To review**, with the
/// other contradictions.
pub async fn keep(
    tx: &mut Tx,
    scope: Scope,
    r: &Read,
    run_id: Option<Uuid>,
    at_once: bool,
) -> Result<Kept, Error> {
    if !at_once {
        let known: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM memory_items WHERE user_id = app_user() AND content_hash = $1
                              AND superseded_at IS NULL)
                 OR EXISTS (SELECT 1 FROM memory_tombstones WHERE user_id = app_user() AND content_hash = $1)
                 OR EXISTS (SELECT 1 FROM memory_finds WHERE lower(content) = lower($2) AND status <> 'kept')
                 OR (SELECT count(*) FROM memory_finds WHERE status = 'proposed') >= $3",
        )
        .bind(store::content_hash(&r.content))
        .bind(&r.content)
        .bind(WAITING)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if known {
            return Ok(Kept::Nothing);
        }
        insert(tx, scope, r, None).await?;
        return Ok(Kept::Asked);
    }
    match store::remember(tx, scope, new_memory(r, run_id, "agent", "inferred")).await? {
        Remembered::Created { item } | Remembered::Superseded { item, .. } => {
            insert(tx, scope, r, Some(item.id)).await?;
            Ok(Kept::Kept)
        }
        Remembered::Conflict { .. } => Ok(Kept::Asked),
        Remembered::Duplicate { .. } | Remembered::Forgotten | Remembered::Private => Ok(Kept::Nothing),
    }
}

async fn insert(tx: &mut Tx, scope: Scope, r: &Read, memory_id: Option<Uuid>) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO memory_finds (id, tenant_id, user_id, message_id, quote, layer, content, fact_key, sensitivity, status,
                                   by_itself, memory_id, decided_at)
         VALUES ($1, $2, $3, $4, $5, $6::memory_layer, $7, $8, $9::memory_sensitivity,
                 CASE WHEN $10::uuid IS NULL THEN 'proposed' ELSE 'kept' END, $10 IS NOT NULL, $10,
                 CASE WHEN $10 IS NOT NULL THEN now() END)",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(r.message_id)
    .bind(r.quote.trim())
    .bind(&r.layer)
    .bind(r.content.trim())
    .bind(&r.fact_key)
    .bind(&r.sensitivity)
    .bind(memory_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Something found in what a person wrote.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = MemoryFind)]
pub struct Find {
    pub id: Uuid,
    /// What is remembered, or would be.
    pub content: String,
    /// The person's own words it was read in.
    pub quote: String,
    /// `profile`, `episodic` or `semantic`.
    pub layer: String,
    /// `normal`, `personal` or `sensitive`.
    pub sensitivity: String,
    /// `proposed` or `kept`.
    pub status: String,
    pub by_itself: bool,
    /// The memory it became.
    pub memory_id: Option<Uuid>,
    /// What it took the place of, when it says something new about the same thing.
    pub instead_of: Option<String>,
    /// When the person wrote it.
    #[serde(with = "time::serde::rfc3339")]
    pub said_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// What waits for the person, then what was kept lately and can be taken back. What they changed since is theirs, and is
/// not here any more.
pub async fn list(tx: &mut Tx) -> Result<Vec<Find>, Error> {
    sqlx::query_as(
        "SELECT f.id, coalesce(i.content, f.content) AS content, f.quote, f.layer::text AS layer,
                f.sensitivity::text AS sensitivity, f.status, f.by_itself, f.memory_id, p.content AS instead_of,
                m.created_at AS said_at, f.created_at
         FROM memory_finds f JOIN messages m ON m.id = f.message_id
         LEFT JOIN memory_items i ON i.id = f.memory_id
         LEFT JOIN memory_items p ON p.id = i.previous_id
         WHERE f.status = 'proposed'
            OR (f.status = 'kept' AND i.superseded_at IS NULL AND f.decided_at > now() - make_interval(days => $1))
         ORDER BY f.status = 'proposed' DESC, f.created_at DESC, f.id LIMIT 100",
    )
    .bind(UNDO_DAYS)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Erases what a request of the memory answered, once it was used: the memories alone hold it from there.
pub async fn leave_nothing(tx: &mut Tx, run_id: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT memory_night_forget($1)")
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Goes once a night: what was decided long ago is of no use any more.
pub async fn sweep(tx: &mut Tx) -> Result<(), Error> {
    sqlx::query("DELETE FROM memory_finds WHERE status <> 'proposed' AND decided_at < now() - make_interval(days => $1)")
        .bind(KEPT_DAYS)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

fn gone() -> Error {
    Error::new(
        ErrorKind::Conflict,
        "This changed since: it is not proposed any more.",
    )
}

#[derive(sqlx::FromRow)]
struct Row {
    message_id: Uuid,
    context_id: Option<Uuid>,
    quote: String,
    layer: String,
    content: String,
    fact_key: Option<String>,
    sensitivity: String,
    status: String,
    memory_id: Option<Uuid>,
}

async fn owned(tx: &mut Tx, id: Uuid) -> Result<Row, Error> {
    sqlx::query_as(
        "SELECT f.message_id, m.context_id, f.quote, f.layer::text AS layer, f.content, f.fact_key,
                f.sensitivity::text AS sensitivity, f.status, f.memory_id
         FROM memory_finds f JOIN messages m ON m.id = f.message_id WHERE f.id = $1 FOR UPDATE OF f",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// The person keeps what is proposed, as they changed it. It is theirs then: nothing is surer.
pub async fn accept(tx: &mut Tx, scope: Scope, id: Uuid, content: Option<&str>) -> Result<(), Error> {
    let row = owned(tx, id).await?;
    if row.status != "proposed" {
        return Err(gone());
    }
    let read = Read {
        message_id: row.message_id,
        context_id: row.context_id,
        quote: row.quote,
        layer: row.layer,
        content: content.unwrap_or(&row.content).trim().to_owned(),
        fact_key: row.fact_key,
        sensitivity: row.sensitivity,
    };
    let memory = match store::remember(tx, scope, new_memory(&read, None, "user", "confirmed")).await? {
        // Known since: that memory was not made here, and is not taken back from here.
        Remembered::Duplicate { .. } => {
            sqlx::query("DELETE FROM memory_finds WHERE id = $1")
                .bind(id)
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
            return Ok(());
        }
        kept => kept.item().map(|m| m.id).ok_or_else(gone)?,
    };
    sqlx::query(
        "UPDATE memory_finds SET status = 'kept', decided_at = now(), content = $2, memory_id = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(&read.content)
    .bind(memory)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Not to be remembered; it is not proposed again.
pub async fn refuse(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let row = owned(tx, id).await?;
    if row.status != "proposed" {
        return Err(gone());
    }
    refused(tx, id).await
}

async fn refused(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "UPDATE memory_finds SET status = 'refused', decided_at = now(), memory_id = NULL WHERE id = $1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Takes back what was kept: it is not learned again, and what it took the place of counts again.
pub async fn undo(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let row = owned(tx, id).await?;
    let (Some(memory), "kept") = (row.memory_id, row.status.as_str()) else {
        return Err(gone());
    };
    let item = store::get(tx, memory).await?;
    // Changed, or put together with another one since: that is what counts now.
    if item.superseded_at.is_some() {
        return Err(gone());
    }
    refused(tx, id).await?;
    forget::take_away(tx, memory).await?;
    if let Some(previous) = item.previous_id {
        // Its end was the day it was replaced, unless it had one before.
        sqlx::query(
            "UPDATE memory_items SET valid_to = CASE WHEN valid_to = superseded_at THEN NULL ELSE valid_to END,
                    superseded_at = NULL, updated_at = now()
             WHERE id = $1 AND user_id = app_user()",
        )
        .bind(previous)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::says;

    #[test]
    fn a_quote_is_in_the_message_or_is_not_one() {
        let text = "Au fait, j’ai déménagé à  Lyon le mois dernier.\nTu peux me trouver un médecin ?";
        assert!(says(text, "j'ai déménagé à Lyon"));
        assert!(says(text, "J’AI DÉMÉNAGÉ"));
        assert!(
            says(text, "le mois dernier. Tu peux"),
            "a line that ends is a space"
        );
        assert!(!says(text, "j'ai déménagé à Paris"));
        assert!(!says(text, "déménagé Lyon"), "no word is left out");
        assert!(!says(text, " "), "no words at all");
        assert!(!says(text, "à"), "too short to say anything");
        assert!(!says(&"a".repeat(600), &"a".repeat(501)));
    }
}
