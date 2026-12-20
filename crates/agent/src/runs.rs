//! Run lifecycle. API-side: `start` (user message → queued run + job, one transaction) and `cancel`.
//! Worker-side: `begin`, `finish` and `cancel_requested`, always inside the run owner's scope (RLS).

use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_queue::{NewJob, Queue};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::events;
use crate::model_choice::{self, ChosenBy, Refusal};
use crate::protocol::{EventType, RunStatus};
use crate::{RUN_JOB_KIND, RUN_QUEUE};

pub const MAX_INPUT_CHARS: usize = 32_000;
/// Queued + running runs a user may have at once, unless their role says otherwise.
pub const MAX_ACTIVE_RUNS: i64 = 5;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Run {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub agent_id: Uuid,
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
    pub parent_run_id: Option<Uuid>,
    pub depth: i16,
    pub pause_requested: bool,
    /// The agent's current plan (`update_plan` tool), shown in Activity.
    pub plan: Option<serde_json::Value>,
    /// Why the loop stopped early (loop detected, step limit, budget...), when it did.
    pub stop_reason: Option<String>,
    /// The context (topic) the run works in.
    pub context_id: Option<Uuid>,
    /// The model the person chose for it (ADR-0076), and its provider.
    pub chosen_provider_id: Option<Uuid>,
    pub chosen_model: Option<String>,
    /// `message` (for this message only) or `kept` (the person's choice for every message).
    pub model_chosen_by: Option<String>,
    /// The space whose setting allowed the choice.
    pub choice_workspace_id: Option<Uuid>,
    /// Why it moved to the performance models: `writes_code` or `code_helper`.
    pub performance_reason: Option<String>,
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

const RUN_COLUMNS: &str = "id, workspace_id, agent_id, conversation_id, input_message_id, status::text AS status, cancel_requested, model,
     tokens_in, tokens_out, cost_micros, error_code, error_message, last_seq, parent_run_id, depth, pause_requested,
     plan, stop_reason, context_id, chosen_provider_id, chosen_model, model_chosen_by, choice_workspace_id,
     performance_reason, created_at, started_at, finished_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Message {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub role: String,
    pub content: String,
    pub run_id: Option<Uuid>,
    /// The context (topic) it was routed to.
    pub context_id: Option<Uuid>,
    /// Written in private mode: not remembered, deleted after a day.
    pub ephemeral: bool,
    /// Attached files, in order (those the sender can still read).
    pub attachments: Vec<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const MESSAGE_COLUMNS: &str =
    "id, conversation_id, role::text AS role, content, run_id, context_id, ephemeral,
    ARRAY(SELECT a.file_id FROM message_attachments a WHERE a.message_id = messages.id ORDER BY a.position)
        AS attachments,
    created_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Conversation {
    pub id: Uuid,
    pub title: Option<String>,
    /// The agent it was imported from (`openclaw`, `hermes`, `claude_code`, `chatgpt`): read only
    /// (ADR-0055).
    pub imported_from: Option<String>,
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
    /// Work in this context (the user picked a topic); otherwise the router decides.
    pub context_id: Option<Uuid>,
    /// Started by an automation: (automation, automation run). At most one agent run per
    /// automation run: a second start returns `Conflict`.
    pub automation: Option<(Uuid, Uuid)>,
    /// Files (from Files) attached to the message, in order. At most [`MAX_ATTACHMENTS`].
    pub attachments: Vec<Uuid>,
    /// The screen it was written on can show a guide (`show_in_app`).
    pub shows_guides: bool,
    /// The model the person chose for this message only: (provider, model) (ADR-0076).
    pub model: Option<(Uuid, String)>,
    /// The space the person is working in (the one open in the app), whose setting says whether
    /// a model may be chosen. Without it: the run's own space.
    pub workspace_id: Option<Uuid>,
}

/// Files one message can carry.
pub const MAX_ATTACHMENTS: usize = 10;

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
    if text.is_empty() && input.attachments.is_empty() {
        return Err(Error::field("text", "required"));
    }
    let mut attachments: Vec<Uuid> = Vec::new();
    for id in &input.attachments {
        if !attachments.contains(id) {
            attachments.push(*id);
        }
    }
    if attachments.len() > MAX_ATTACHMENTS {
        return Err(Error::field("attachments", "too_many"));
    }
    if text.chars().count() > MAX_INPUT_CHARS {
        return Err(Error::field("text", "too_long"));
    }
    let mut tx = db.scoped(scope).await?;

    let role = bragnan_db::capabilities(&mut tx).await?;
    role.require(Capability::Ask)?;
    if input.automation.is_some() {
        role.require(Capability::Automations)?;
    }
    let at_once: Option<i16> = sqlx::query_scalar("SELECT runs_at_once FROM roles WHERE id = app_role()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;

    let (active,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM runs WHERE user_id = $1 AND status IN ('queued', 'running')")
            .bind(scope.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    if active >= at_once.map_or(MAX_ACTIVE_RUNS, i64::from) {
        let mut e = Error::new(
            ErrorKind::RateLimited,
            "Too many requests are in progress. Wait for one to finish or stop it.",
        );
        e.fields = vec![bragnan_core::error::FieldError {
            field: "runs".into(),
            code: "at_once".into(),
        }];
        return Err(e);
    }

    let (agent_id, workspace_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT id, workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Error::new(ErrorKind::Conflict, "Your agent has not been set up yet."))?;

    let chosen = match choose(&mut tx, &input, workspace_id).await? {
        Chosen::Model(c) => c,
        Chosen::KeptCleared(refusal) => {
            // Said once, here; the next message follows the settings.
            tx.commit().await.map_err(db_err)?;
            return Err(kept_cleared(refusal));
        }
    };

    let existing = match (input.conversation_id, input.new_topic) {
        (_, true) => None,
        (Some(id), false) => {
            let (id, imported): (Uuid, bool) = sqlx::query_as(
                "SELECT id, imported_from IS NOT NULL FROM conversations WHERE id = $1 AND archived_at IS NULL",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
            // Another assistant's words are never replayed as the person's context (ADR-0055).
            if imported {
                return Err(Error::new(
                    ErrorKind::Conflict,
                    "An imported conversation is read only: start a new one.",
                ));
            }
            Some(id)
        }
        (None, false) => sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM conversations WHERE user_id = $1 AND archived_at IS NULL AND imported_from IS NULL
             ORDER BY updated_at DESC LIMIT 1",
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
    if let Some(c) = input.context_id {
        let ok: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM contexts WHERE id = $1 AND user_id = $2 AND merged_into IS NULL)",
        )
        .bind(c)
        .bind(scope.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        if !ok {
            return Err(Error::field("context_id", "invalid"));
        }
    }
    // In private mode the message is ephemeral: never remembered, deleted after a day.
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, ephemeral)
         VALUES ($1, $2, $3, $4, 'user', $5, (SELECT private_mode FROM users WHERE id = $4))",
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
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, input_message_id, context_id,
                           trigger, automation_id, automation_run_id, shows_guides,
                           chosen_provider_id, chosen_model, model_chosen_by, choice_workspace_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) RETURNING {RUN_COLUMNS}"
    )))
    .bind(run_id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(agent_id)
    .bind(conversation_id)
    .bind(message_id)
    .bind(input.context_id)
    .bind(if input.automation.is_some() { "automation" } else { "user" })
    .bind(input.automation.map(|a| a.0))
    .bind(input.automation.map(|a| a.1))
    .bind(input.shows_guides)
    .bind(chosen.as_ref().map(|c| c.provider_id))
    .bind(chosen.as_ref().map(|c| c.model.clone()))
    .bind(chosen.as_ref().map(|c| c.by.as_str()))
    .bind(chosen.as_ref().map(|c| c.workspace_id))
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if !attachments.is_empty() {
        // Only files the sender can read now, outside the trash and not quarantined.
        let usable: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM files WHERE id = ANY ($1) AND deleted_at IS NULL AND scan_status <> 'infected'",
        )
        .bind(&attachments)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        if usable != attachments.len() as i64 {
            return Err(Error::field("attachments", "invalid"));
        }
        sqlx::query(
            "INSERT INTO message_attachments (message_id, file_id, tenant_id, position)
             SELECT $1, f, $2, (o - 1)::smallint FROM unnest($3::uuid[]) WITH ORDINALITY AS t(f, o)",
        )
        .bind(message_id)
        .bind(scope.tenant_id)
        .bind(&attachments)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }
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
    enqueue(&mut tx, scope, run_id, &format!("run:{run_id}")).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((Run { last_seq: 1, ..run }, message))
}

/// A model chosen for a run, and the space whose setting allowed it.
#[derive(Debug, Clone)]
struct ChosenModel {
    provider_id: Uuid,
    model: String,
    by: ChosenBy,
    workspace_id: Uuid,
}

enum Chosen {
    Model(Option<ChosenModel>),
    /// The kept choice can no longer be used anywhere: it was cleared.
    KeptCleared(Refusal),
}

/// The model the person chose for this run, checked (ADR-0076): the one sent with the message,
/// else their kept choice (not for automations). A choice sent now that the settings refuse is
/// refused; a kept choice refused by the space only does not apply there; a kept choice that can
/// no longer be used at all is cleared, and the message is refused saying so.
async fn choose(tx: &mut Tx, input: &StartRun, own_workspace: Uuid) -> Result<Chosen, Error> {
    let kept = if input.model.is_none() && input.automation.is_none() {
        model_choice::kept(tx).await?
    } else {
        None
    };
    let Some(((provider_id, model), by)) = model_choice::pick(input.model.clone(), kept) else {
        return Ok(Chosen::Model(None));
    };
    let place = input.workspace_id.unwrap_or(own_workspace);
    let gate = match model_choice::gate(tx, place).await {
        Err(e) if e.kind == ErrorKind::NotFound => return Err(Error::field("workspace_id", "invalid")),
        other => other?,
    };
    match model_choice::check(tx, &gate, provider_id, model.trim()).await? {
        Ok(_) => Ok(Chosen::Model(Some(ChosenModel {
            provider_id,
            model: model.trim().to_string(),
            by,
            workspace_id: place,
        }))),
        Err(r) if by == ChosenBy::Message => Err(r.error("model")),
        Err(r) if r.by_workspace() => Ok(Chosen::Model(None)),
        Err(r) => {
            model_choice::clear_kept(tx, Some((provider_id, &model))).await?;
            Ok(Chosen::KeptCleared(r))
        }
    }
}

/// The message is refused because the kept choice was cleared.
pub fn kept_cleared(r: Refusal) -> Error {
    Error {
        fields: vec![bragnan_core::error::FieldError {
            field: "kept_model".into(),
            code: r.code().into(),
        }],
        ..Error::new(
            ErrorKind::Conflict,
            format!(
                "The model you chose for every message can no longer be used ({}), so that choice was \
                 removed. Send your message again: your settings apply.",
                r.message().trim_end_matches('.')
            ),
        )
    }
}

/// Worker: records why the run moved to the performance models.
pub async fn set_performance_reason(db: &Db, scope: Scope, run_id: Uuid, reason: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE runs SET performance_reason = $2 WHERE id = $1")
        .bind(run_id)
        .bind(reason)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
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

/// A request the person made, for the composer's history.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Recent {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    /// What the person asked.
    pub question: String,
    pub status: String,
    pub context_id: Option<Uuid>,
    pub context_title: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The person's latest requests (not helper runs, automations or calls from other apps), newest
/// first, optionally only those whose words contain `search`.
pub async fn recent(tx: &mut Tx, search: Option<&str>, limit: i64) -> Result<Vec<Recent>, Error> {
    let pattern = search
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(crate::tools::builtin::like_pattern);
    sqlx::query_as::<_, Recent>(
        "SELECT r.id AS run_id, r.conversation_id, left(m.content, 300) AS question, r.status::text AS status,
                r.context_id, c.title AS context_title, r.created_at
         FROM runs r
         JOIN messages m ON m.id = r.input_message_id
         JOIN conversations cv ON cv.id = r.conversation_id AND cv.archived_at IS NULL
         LEFT JOIN contexts c ON c.id = r.context_id
         WHERE r.parent_run_id IS NULL AND r.trigger IN ('user', 'channel')
           AND ($1::text IS NULL OR m.content ILIKE $1 ESCAPE '\\')
         ORDER BY r.created_at DESC LIMIT $2",
    )
    .bind(pattern)
    .bind(limit.clamp(1, 100))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// What was asked to start a run: the person's message, whole, with its files.
pub async fn question(tx: &mut Tx, run: &Run) -> Result<Option<Message>, Error> {
    let Some(message) = run.input_message_id else {
        return Ok(None);
    };
    sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = $1"
    )))
    .bind(message)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn conversations(tx: &mut Tx, limit: i64) -> Result<Vec<Conversation>, Error> {
    sqlx::query_as::<_, Conversation>(
        "SELECT id, title, imported_from, created_at, updated_at FROM conversations WHERE archived_at IS NULL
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

/// Schedules (or reschedules) the execution of a run. `key` makes the enqueue idempotent.
pub async fn enqueue(tx: &mut Tx, scope: Scope, run_id: Uuid, key: &str) -> Result<(), Error> {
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
    .idempotency_key(key.to_string());
    Queue::enqueue_in(tx, job).await?;
    Ok(())
}

async fn status_for_update(tx: &mut Tx, id: Uuid) -> Result<RunStatus, Error> {
    let (status,): (String,) = sqlx::query_as("SELECT status::text FROM runs WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
    Ok(RunStatus::parse(&status).unwrap_or(RunStatus::Failed))
}

async fn set_status(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    status: RunStatus,
    extra: serde_json::Value,
) -> Result<(), Error> {
    sqlx::query("UPDATE runs SET status = $2::run_status WHERE id = $1")
        .bind(id)
        .bind(status.as_str())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let mut payload = json!({ "status": status.as_str() });
    if let (Some(p), Some(e)) = (payload.as_object_mut(), extra.as_object()) {
        p.extend(e.clone());
    }
    events::append(tx, scope.tenant_id, id, None, EventType::RunStatus, payload).await?;
    Ok(())
}

/// Asks a run to pause at its next checkpoint (a queued run pauses at once).
pub async fn pause(db: &Db, scope: Scope, id: Uuid) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    match status {
        RunStatus::Queued => {
            sqlx::query("UPDATE runs SET pause_requested = true WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            set_status(&mut tx, scope, id, RunStatus::Paused, json!({})).await?;
        }
        RunStatus::Running => {
            sqlx::query("UPDATE runs SET pause_requested = true WHERE id = $1")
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
                json!({ "status": "running", "pause_requested": true }),
            )
            .await?;
        }
        _ => {
            return Err(Error::new(
                ErrorKind::Conflict,
                "Only a request in progress can be paused.",
            ));
        }
    }
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Resumes a paused run.
pub async fn resume(db: &Db, scope: Scope, id: Uuid) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    if status != RunStatus::Paused {
        return Err(Error::new(ErrorKind::Conflict, "This request is not paused."));
    }
    sqlx::query("UPDATE runs SET pause_requested = false WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    set_status(&mut tx, scope, id, RunStatus::Queued, json!({})).await?;
    let seq: i64 = sqlx::query_scalar("SELECT last_seq FROM runs WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    enqueue(&mut tx, scope, id, &format!("run:{id}:resume:{seq}")).await?;
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Adds an instruction from the user to a run in progress ("replan"). The agent reads it before
/// its next model call; the message is also kept in the conversation.
pub async fn steer(db: &Db, scope: Scope, id: Uuid, text: &str) -> Result<Message, Error> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::field("text", "required"));
    }
    if text.chars().count() > MAX_INPUT_CHARS {
        return Err(Error::field("text", "too_long"));
    }
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    if status.is_terminal() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request has already finished.",
        ));
    }
    let run = get(&mut tx, id).await?;
    let message = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id)
         VALUES ($1, $2, $3, $4, 'user', $5, $6) RETURNING {MESSAGE_COLUMNS}"
    )))
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(run.conversation_id)
    .bind(scope.user_id)
    .bind(text)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    crate::turns::append(
        &mut tx,
        scope,
        id,
        &bragnan_providers::ChatMessage::text(
            bragnan_providers::Role::User,
            format!("[New instruction from the user while you were working] {text}"),
        ),
    )
    .await?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::MessageCreated,
        json!({ "message_id": message.id, "role": "user", "content": text }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(message)
}

/// A run for one tool call made by another program through Bragnan's MCP endpoint (ADR-0023):
/// already running, with no message. These runs share one archived conversation, so the person's
/// chat is untouched; Activity lists them like any other run.
pub async fn start_mcp(db: &Db, scope: Scope) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let (agent_id, workspace_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT id, workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Error::new(ErrorKind::Conflict, "Your agent has not been set up yet."))?;
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT conversation_id FROM runs WHERE user_id = $1 AND trigger = 'mcp' ORDER BY created_at DESC LIMIT 1",
    )
    .bind(scope.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let conversation_id = match existing {
        Some(id) => id,
        None => {
            let id = new_id();
            sqlx::query(
                "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, archived_at)
                 VALUES ($1, $2, $3, $4, $5, 'Other apps (MCP)', now())",
            )
            .bind(id)
            .bind(scope.tenant_id)
            .bind(workspace_id)
            .bind(scope.user_id)
            .bind(agent_id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            id
        }
    };
    let id = new_id();
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, trigger, status, started_at)
         VALUES ($1, $2, $3, $4, $5, $6, 'mcp', 'running', now()) RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(agent_id)
    .bind(conversation_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::RunStatus,
        json!({ "status": "running", "trigger": "mcp" }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Worker: a run that reads something by itself, already running, in an archived conversation:
/// `import`, one piece of an import (ADR-0056), or `learning`, a finished request (ADR-0095). Activity
/// lists it like any run.
pub async fn start_reading(
    db: &Db,
    scope: Scope,
    conversation_id: Uuid,
    context_id: Option<Uuid>,
    trigger: &str,
) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let id = new_id();
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, trigger, status,
                           context_id, started_at)
         SELECT $1, $2, c.workspace_id, $3, c.agent_id, c.id, $6, 'running', $5, now()
         FROM conversations c WHERE c.id = $4 RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(conversation_id)
    .bind(context_id)
    .bind(trigger)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::RunStatus,
        json!({ "status": "running", "trigger": trigger }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Worker: creates the run of a helper agent (`delegate`), already running, one level deeper.
pub async fn create_child(db: &Db, scope: Scope, parent: &Run) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let id = new_id();
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, trigger, status,
                           parent_run_id, depth, started_at,
                           chosen_provider_id, chosen_model, model_chosen_by, choice_workspace_id)
         SELECT $1, tenant_id, workspace_id, user_id, agent_id, conversation_id, 'system', 'running', id, depth + 1, now(),
                chosen_provider_id, chosen_model, model_chosen_by, choice_workspace_id
         FROM runs WHERE id = $2 RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .bind(parent.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::RunStatus,
        json!({ "status": "running", "parent_run_id": parent.id }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Worker: what the user asked since the run started (checked between steps).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Controls {
    pub cancel: bool,
    pub pause: bool,
}

pub async fn controls(db: &Db, scope: Scope, id: Uuid) -> Result<Controls, Error> {
    let mut tx = db.scoped(scope).await?;
    let (cancel, pause): (bool, bool) =
        sqlx::query_as("SELECT cancel_requested, pause_requested FROM runs WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Controls { cancel, pause })
}

/// Worker: parks the run (paused, or waiting for the user's approval). The job ends; resuming or
/// answering the approval schedules it again.
pub async fn park(
    db: &Db,
    scope: Scope,
    id: Uuid,
    status: RunStatus,
    extra: serde_json::Value,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    set_status(&mut tx, scope, id, status, extra).await?;
    tx.commit().await.map_err(db_err)
}

/// Worker: records why the loop stopped early.
pub async fn set_stop_reason(db: &Db, scope: Scope, id: Uuid, reason: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE runs SET stop_reason = $2 WHERE id = $1")
        .bind(id)
        .bind(reason)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// Requests cancellation. A run that is not executing (queued, paused, waiting for the user) is
/// cancelled immediately; a running one is flagged and the executor stops at its next checkpoint
/// (never in the middle of an external side effect).
pub async fn cancel(db: &Db, scope: Scope, id: Uuid) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    if status.is_terminal() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request has already finished.",
        ));
    }
    if matches!(
        status,
        RunStatus::Queued | RunStatus::Paused | RunStatus::WaitingUser
    ) {
        sqlx::query("UPDATE runs SET status = 'cancelled', cancel_requested = true, finished_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query("UPDATE approvals SET status = 'cancelled', decided_at = now() WHERE run_id = $1 AND status = 'pending'")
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
    if run.status().is_terminal() {
        bragnan_vault::broker::revoke_run(&mut tx, id).await?;
    }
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
        crate::learning::settle(&mut tx, id, status).await?;
    }
    // Credential handles never outlive their run.
    bragnan_vault::broker::revoke_run(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// Worker: stores the agent's reply and emits `message.created`.
pub async fn add_agent_message(db: &Db, scope: Scope, run: &Run, content: &str) -> Result<Message, Error> {
    let mut tx = db.scoped(scope).await?;
    let message = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id, context_id, ephemeral)
         SELECT $1, $2, $3, $4, 'agent', $5, $6, r.context_id,
                coalesce((SELECT ephemeral FROM messages i WHERE i.id = r.input_message_id), u.private_mode)
         FROM runs r JOIN users u ON u.id = r.user_id WHERE r.id = $6
         RETURNING {MESSAGE_COLUMNS}"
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
