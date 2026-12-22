//! Append-only event log. `append` takes the run row lock to allocate the next sequence number, so
//! sequences are gapless per run and readers can resume with `after = last seen seq`.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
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

/// Events with `seq > after`, oldest first.
pub async fn list_after(tx: &mut Tx, run_id: Uuid, after: i64, limit: i64) -> Result<Vec<RunEvent>, Error> {
    sqlx::query_as::<_, RunEvent>(
        "SELECT run_id, seq, step_id, type, payload, created_at FROM run_events
         WHERE run_id = $1 AND seq > $2 ORDER BY seq LIMIT $3",
    )
    .bind(run_id)
    .bind(after)
    .bind(limit.clamp(1, 1000))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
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

/// Publishes an ephemeral delta (streamed text) for live subscribers. Never persisted; payload
/// must stay under PostgreSQL's 8000-byte NOTIFY limit, so long chunks are split by the caller.
pub async fn publish_delta(pool: &sqlx::PgPool, run_id: Uuid, payload: &Value) -> Result<(), Error> {
    let body = serde_json::json!({ "run_id": run_id, "data": payload }).to_string();
    if body.len() > 7900 {
        return Err(Error::new(
            bragnan_core::error::ErrorKind::BadRequest,
            "delta too large",
        ));
    }
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(crate::protocol::DELTAS_CHANNEL)
        .bind(body)
        .execute(pool)
        .await
        .map_err(db_err)?;
    Ok(())
}
