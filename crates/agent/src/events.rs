//! Append-only event log. `append` takes the run row lock to allocate the next sequence number, so
//! sequences are gapless per run and readers can resume with `after = last seen seq`.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::protocol::EventType;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RunEvent {
    pub run_id: Uuid,
    pub seq: i64,
    pub step_id: Option<Uuid>,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub kind: String,
    pub payload: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Appends an event; the payload is redacted first (defense in depth: callers only pass public data).
pub async fn append(
    tx: &mut Tx,
    tenant_id: Uuid,
    run_id: Uuid,
    step_id: Option<Uuid>,
    kind: EventType,
    payload: Value,
) -> Result<i64, Error> {
    let payload = bragnan_core::redact::redact_json(&payload);
    let (seq,): (i64,) =
        sqlx::query_as("UPDATE runs SET last_seq = last_seq + 1 WHERE id = $1 RETURNING last_seq")
            .bind(run_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO run_events (run_id, seq, tenant_id, step_id, type, payload) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(run_id)
    .bind(seq)
    .bind(tenant_id)
    .bind(step_id)
    .bind(kind.as_str())
    .bind(payload)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(seq)
}

/// Events with `seq > after`, oldest first. The end of a request that was tried again is left out, and the answer it
/// had begun: whoever reads it from the start would stop there. When it had stopped is said by the event that took it up
/// again (`stopped_at`): the time in between is no work.
pub async fn list_after(tx: &mut Tx, run_id: Uuid, after: i64, limit: i64) -> Result<Vec<RunEvent>, Error> {
    let mut events = sqlx::query_as::<_, RunEvent>(
        "SELECT run_id, seq, step_id, type, payload, created_at FROM run_events
         WHERE run_id = $1 AND seq > $2
           AND NOT (type = 'run.status' AND payload->>'status' IN ('failed', 'cancelled') AND EXISTS (
                  SELECT 1 FROM run_events l
                  WHERE l.run_id = run_events.run_id AND l.seq > run_events.seq AND l.type = 'run.status'))
           AND NOT (type = 'message.created' AND payload->>'role' = 'agent' AND NOT EXISTS (
                  SELECT 1 FROM messages m WHERE m.id = (payload->>'message_id')::uuid))
         ORDER BY seq LIMIT $3",
    )
    .bind(run_id)
    .bind(after)
    .bind(limit.clamp(1, 1000))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    // An answer kept before its views were put right when it is written.
    for e in events
        .iter_mut()
        .filter(|e| e.kind == EventType::MessageCreated.as_str())
    {
        if let Some(Value::String(content)) = e.payload.get_mut("content") {
            *content = bragnan_views::repaired(content);
        }
    }
    let queued = |e: &RunEvent| e.kind == EventType::RunStatus.as_str() && e.payload["status"] == "queued";
    if events.iter().any(queued) {
        let stops: Vec<(i64, OffsetDateTime)> = sqlx::query_as(
            "SELECT taken_up, created_at FROM (
                 SELECT created_at, payload->>'status' AS status, lead(seq) OVER (ORDER BY seq) AS taken_up
                   FROM run_events WHERE run_id = $1 AND type = 'run.status') s
              WHERE status IN ('failed', 'cancelled') AND taken_up IS NOT NULL",
        )
        .bind(run_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        for (seq, at) in stops {
            if let Some(Value::Object(said)) =
                events.iter_mut().find(|e| e.seq == seq).map(|e| &mut e.payload)
                && let Ok(at) = at.format(&Rfc3339)
            {
                said.insert("stopped_at".to_owned(), Value::String(at));
            }
        }
    }
    Ok(events)
}

/// Wakes what follows the run without an event of its own: something kept about it changed (read, put
/// away, its topic renamed), which its own stream does not tell.
pub async fn touch(tx: &mut Tx, run_id: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT pg_notify($1, id::text || ':' || last_seq::text) FROM runs WHERE id = $2")
        .bind(crate::protocol::EVENTS_CHANNEL)
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The same for a topic: its cards and what its requests show change with it.
pub async fn touch_topic(tx: &mut Tx, topic: Uuid) -> Result<(), Error> {
    let last: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM runs WHERE context_id = $1 ORDER BY created_at DESC LIMIT 1")
            .bind(topic)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    match last {
        Some(run) => touch(tx, run).await,
        None => Ok(()),
    }
}

/// Publishes a piece of the answer being written, for those who follow the run now, and keeps it for
/// those who come later, until the answer is a message ([`written`]). It says how many characters come
/// before it (`at`). The payload must stay under PostgreSQL's 8000-byte NOTIFY limit, so long pieces are
/// split by the caller. `after` is the last event there was: what was said before some actions leaves the answer with
/// an event of its own ([`aloud`]), and a piece from before it is no longer part of the answer.
pub async fn publish_delta(pool: &sqlx::PgPool, run_id: Uuid, text: &str) -> Result<(), Error> {
    if text.len() > 1000 {
        return Err(Error::new(
            bragnan_core::error::ErrorKind::BadRequest,
            "delta too large",
        ));
    }
    sqlx::query(
        "WITH piece AS (
             INSERT INTO run_writing (run_id, at, tenant_id, text)
             SELECT r.id, coalesce((SELECT w.at + char_length(w.text) FROM run_writing w
                                     WHERE w.run_id = r.id ORDER BY w.at DESC LIMIT 1), 0), r.tenant_id, $2::text
               FROM runs r WHERE r.id = $1
             RETURNING at)
         SELECT pg_notify($3, json_build_object('run_id', $1::uuid, 'data',
                                                json_build_object('text', $2::text, 'at', piece.at,
                                                                  'after', r.last_seq))::text)
           FROM piece, runs r WHERE r.id = $1",
    )
    .bind(run_id)
    .bind(text)
    .bind(crate::protocol::DELTAS_CHANNEL)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Publishes a piece of what the model thinks, for those who follow the run now. It is kept whole, once, by [`aloud`].
pub async fn publish_thought(pool: &sqlx::PgPool, run_id: Uuid, text: &str) -> Result<(), Error> {
    sqlx::query(
        "SELECT pg_notify($1, json_build_object('run_id', $2::uuid, 'data', json_build_object('thought', $3::text))::text)",
    )
    .bind(crate::protocol::DELTAS_CHANNEL)
    .bind(run_id)
    .bind(text)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// The longest text of one event of what it said or thought, in characters.
pub const MAX_ALOUD: usize = 6_000;

/// What a model writes on the way to its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aloud {
    /// Before its actions: it was shown as the answer, and is not.
    Said,
    Thought,
}

/// Keeps what the run said or thought. What was said leaves the answer; an empty text only takes it out.
pub async fn aloud(tx: &mut Tx, tenant_id: Uuid, run_id: Uuid, kind: Aloud, text: &str) -> Result<(), Error> {
    let text = text.trim();
    let kept: String = text.chars().take(MAX_ALOUD).collect();
    let (name, cut) = (
        match kind {
            Aloud::Said => "said",
            Aloud::Thought => "thought",
        },
        kept.len() < text.len(),
    );
    if kind == Aloud::Said {
        forget_written(tx, run_id).await?;
    }
    append(
        tx,
        tenant_id,
        run_id,
        None,
        EventType::RunAloud,
        serde_json::json!({ "kind": name, "text": kept, "cut": cut }),
    )
    .await?;
    Ok(())
}

/// What the run wrote of its answer so far; empty once it is a message.
pub async fn written(tx: &mut Tx, run_id: Uuid) -> Result<String, Error> {
    sqlx::query_scalar(
        "SELECT coalesce(string_agg(text, '' ORDER BY at), '') FROM run_writing WHERE run_id = $1",
    )
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Forgets the pieces: the answer is a message. The database does it when a run ends without one.
pub(crate) async fn forget_written(tx: &mut Tx, run_id: Uuid) -> Result<(), Error> {
    sqlx::query("DELETE FROM run_writing WHERE run_id = $1")
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}
