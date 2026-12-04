//! Run lifecycle. API-side: `start` (user message → queued run + job, one transaction) and `cancel`.
//! Worker-side: `begin`, `finish` and `cancel_requested`, always inside the run owner's scope (RLS).

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_queue::{NewJob, Queue};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::events;
use crate::protocol::{EventType, RunStatus};
use crate::{RUN_JOB_KIND, RUN_QUEUE};

pub const MAX_INPUT_CHARS: usize = 32_000;
/// Queued + running runs a user may have at once.
pub const MAX_ACTIVE_RUNS: i64 = 5;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Run {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub input_message_id: Option<Uuid>,
    pub status: String,
    pub cancel_requested: bool,
    pub model: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_micros: i64,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub last_seq: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

impl Run {
    pub fn status(&self) -> RunStatus {
        RunStatus::parse(&self.status).unwrap_or(RunStatus::Failed)
    }
}

const RUN_COLUMNS: &str = "id, conversation_id, input_message_id, status::text AS status, cancel_requested, model,
     tokens_in, tokens_out, cost_micros, error_code, error_message, last_seq, created_at, started_at, finished_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Message {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub role: String,
    pub content: String,
    pub run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const MESSAGE_COLUMNS: &str = "id, conversation_id, role::text AS role, content, run_id, created_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Conversation {
    pub id: Uuid,
    pub title: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, Default)]
pub struct StartRun {
    pub text: String,
    /// Continue this conversation. When absent the most recent one is continued.
    pub conversation_id: Option<Uuid>,
    /// Force a new conversation (the composer's "new topic").
    pub new_topic: bool,
}

/// Payload of the `agent.run` job.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct RunJob {
    pub run_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
}

fn title_from(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let mut t: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        t.push('…');
    }
    t
}

/// Records the user's message and queues a run for it. Everything commits atomically, including
/// the job, so a run is never created without being scheduled (and vice versa).
pub async fn start(db: &Db, scope: Scope, input: StartRun) -> Result<(Run, Message), Error> {
    let text = input.text.trim();
    if text.is_empty() {
        return Err(Error::field("text", "required"));
    }
    if text.chars().count() > MAX_INPUT_CHARS {
        return Err(Error::field("text", "too_long"));
    }
    let mut tx = db.scoped(scope).await?;

    let (active,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM runs WHERE user_id = $1 AND status IN ('queued', 'running')")
            .bind(scope.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    if active >= MAX_ACTIVE_RUNS {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many requests are in progress. Wait for one to finish or stop it.",
        ));
    }

    let (agent_id, workspace_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT id, workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Error::new(ErrorKind::Conflict, "Your agent has not been set up yet."))?;

    let existing = match (input.conversation_id, input.new_topic) {
        (_, true) => None,
        (Some(id), false) => Some(
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM conversations WHERE id = $1 AND archived_at IS NULL")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_err)?
                .ok_or_else(Error::not_found)?,
        ),
        (None, false) => sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM conversations WHERE user_id = $1 AND archived_at IS NULL ORDER BY updated_at DESC LIMIT 1",
        )
        .bind(scope.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?,
    };
    let conversation_id = match existing {
        Some(id) => {
            sqlx::query("UPDATE conversations SET updated_at = now() WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            id
        }
        None => {
            let id = new_id();
            sqlx::query(
                "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title) VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(id)
            .bind(scope.tenant_id)
            .bind(workspace_id)
            .bind(scope.user_id)
            .bind(agent_id)
            .bind(title_from(text))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            id
        }
    };

    let message_id = new_id();
    let run_id = new_id();
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content) VALUES ($1, $2, $3, $4, 'user', $5)",
    )
    .bind(message_id)
    .bind(scope.tenant_id)
    .bind(conversation_id)
    .bind(scope.user_id)
    .bind(text)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, input_message_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {RUN_COLUMNS}"
    )))
    .bind(run_id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(agent_id)
    .bind(conversation_id)
    .bind(message_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let message = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "UPDATE messages SET run_id = $2 WHERE id = $1 RETURNING {MESSAGE_COLUMNS}"
    )))
    .bind(message_id)
    .bind(run_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run_id,
        None,
        EventType::RunStatus,
        json!({ "status": "queued" }),
    )
    .await?;
    let job = NewJob::new(
        RUN_QUEUE,
        RUN_JOB_KIND,
        serde_json::to_value(RunJob {
            run_id,
            tenant_id: scope.tenant_id,
            user_id: scope.user_id,
        })
        .map_err(Error::internal)?,
    )
    .tenant(scope.tenant_id)
    .max_attempts(3)
    .idempotency_key(format!("run:{run_id}"));
    Queue::enqueue_in(&mut tx, job).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((Run { last_seq: 1, ..run }, message))
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Run, Error> {
    sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM runs WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn list(tx: &mut Tx, conversation_id: Option<Uuid>, limit: i64) -> Result<Vec<Run>, Error> {
    sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM runs WHERE ($1::uuid IS NULL OR conversation_id = $1)
         ORDER BY created_at DESC LIMIT $2"
    )))
    .bind(conversation_id)
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn conversations(tx: &mut Tx, limit: i64) -> Result<Vec<Conversation>, Error> {
    sqlx::query_as::<_, Conversation>(
        "SELECT id, title, created_at, updated_at FROM conversations WHERE archived_at IS NULL
         ORDER BY updated_at DESC LIMIT $1",
    )
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Messages of a conversation, oldest first, optionally only those before a message (paging back).
pub async fn messages(tx: &mut Tx, conversation_id: Uuid, limit: i64) -> Result<Vec<Message>, Error> {
    let mut rows = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages WHERE conversation_id = $1 ORDER BY created_at DESC LIMIT $2"
    )))
    .bind(conversation_id)
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    rows.reverse();
    Ok(rows)
}

/// Requests cancellation. A queued run is cancelled immediately; a running one is flagged and the
/// executor stops at its next checkpoint (never in the middle of an external side effect).
pub async fn cancel(db: &Db, scope: Scope, id: Uuid) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let (status,): (String,) = sqlx::query_as("SELECT status::text FROM runs WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
    let status = RunStatus::parse(&status).unwrap_or(RunStatus::Failed);
    if status.is_terminal() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request has already finished.",
        ));
    }
    if status == RunStatus::Queued {
        sqlx::query("UPDATE runs SET status = 'cancelled', cancel_requested = true, finished_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        events::append(
            &mut tx,
            scope.tenant_id,
            id,
            None,
            EventType::RunStatus,
            json!({ "status": "cancelled" }),
        )
        .await?;
    } else {
        sqlx::query("UPDATE runs SET cancel_requested = true WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        events::append(
            &mut tx,
            scope.tenant_id,
            id,
            None,
            EventType::RunStatus,
            json!({ "status": status.as_str(), "cancel_requested": true }),
        )
        .await?;
    }
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Worker: moves a queued run to running. Returns `None` when the run must not execute (already
/// cancelled or finished, e.g. a redelivered job after completion).
pub async fn begin(db: &Db, scope: Scope, id: Uuid) -> Result<Option<Run>, Error> {
    let mut tx = db.scoped(scope).await?;
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "UPDATE runs SET status = 'running', started_at = coalesce(started_at, now())
         WHERE id = $1 AND status IN ('queued', 'running') AND NOT cancel_requested RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if let Some(run) = &run {
        events::append(
            &mut tx,
            scope.tenant_id,
            run.id,
            None,
            EventType::RunStatus,
            json!({ "status": "running" }),
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

pub async fn cancel_requested(db: &Db, scope: Scope, id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let flag: bool = sqlx::query_scalar("SELECT cancel_requested FROM runs WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(flag)
}

/// Terminal outcome for `finish`.
#[derive(Debug, Clone)]
pub enum Outcome {
    Succeeded,
    Cancelled,
    /// `code` is stable and machine-readable; `message` is safe to show to the user.
    Failed {
        code: String,
        message: String,
    },
}

/// Worker: records the terminal state (idempotent: an already terminal run is left unchanged).
pub async fn finish(db: &Db, scope: Scope, id: Uuid, outcome: Outcome) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let (status, code, message) = match &outcome {
        Outcome::Succeeded => ("succeeded", None, None),
        Outcome::Cancelled => ("cancelled", None, None),
        Outcome::Failed { code, message } => ("failed", Some(code.as_str()), Some(message.as_str())),
    };
    let updated = sqlx::query(
        "UPDATE runs SET status = $2::run_status, error_code = $3, error_message = $4, finished_at = now()
         WHERE id = $1 AND status NOT IN ('succeeded', 'failed', 'cancelled')",
    )
    .bind(id)
    .bind(status)
    .bind(code)
    .bind(message)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if updated > 0 {
        let mut payload = json!({ "status": status });
        if let (Some(c), Some(m)) = (code, message) {
            payload["error"] = json!({ "code": c, "message": m });
        }
        events::append(&mut tx, scope.tenant_id, id, None, EventType::RunStatus, payload).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// Worker: adds a model call's usage to the run totals and emits a `usage` event.
pub async fn record_usage(
    db: &Db,
    scope: Scope,
    id: Uuid,
    model: &str,
    usage: crate::steps::StepUsage,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "UPDATE runs SET model = $2, tokens_in = tokens_in + $3, tokens_out = tokens_out + $4,
             cost_micros = cost_micros + $5 WHERE id = $1",
    )
    .bind(id)
    .bind(model)
    .bind(usage.tokens_in)
    .bind(usage.tokens_out)
    .bind(usage.cost_micros)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::Usage,
        json!({ "model": model, "tokens_in": usage.tokens_in, "tokens_out": usage.tokens_out, "cost_micros": usage.cost_micros }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// Worker: stores the agent's reply and emits `message.created`.
pub async fn add_agent_message(db: &Db, scope: Scope, run: &Run, content: &str) -> Result<Message, Error> {
    let mut tx = db.scoped(scope).await?;
    let message = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id)
         VALUES ($1, $2, $3, $4, 'agent', $5, $6) RETURNING {MESSAGE_COLUMNS}"
    )))
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(run.conversation_id)
    .bind(scope.user_id)
    .bind(content)
    .bind(run.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run.id,
        None,
        EventType::MessageCreated,
        json!({ "message_id": message.id, "role": "agent", "content": content }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_first_line_and_bounded() {
        assert_eq!(title_from("\n  Plan my week \nmore"), "Plan my week");
        let long = "x".repeat(100);
        assert_eq!(title_from(&long).chars().count(), 81);
    }
}
