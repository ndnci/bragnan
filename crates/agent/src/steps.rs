//! Run steps: each creation and change is mirrored in the event log.

use bragnan_core::blocks::Blocked;
use bragnan_core::error::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::events;
use crate::protocol::{EventType, StepKind, StepStatus};
use crate::said;

pub struct NewStep<'a> {
    pub run_id: Uuid,
    pub parent: Option<Uuid>,
    pub kind: StepKind,
    pub title: &'a str,
    pub model: Option<&'a str>,
    pub tool: Option<&'a str>,
}

/// Creates a running step.
pub async fn start(db: &Db, scope: Scope, s: NewStep<'_>) -> Result<Uuid, Error> {
    let id = new_id();
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO run_steps (id, tenant_id, run_id, parent_step_id, kind, status, title, model, tool, started_at)
         VALUES ($1, $2, $3, $4, $5, 'running', $6, $7, $8, now())",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(s.run_id)
    .bind(s.parent)
    .bind(s.kind.as_str())
    .bind(s.title)
    .bind(s.model)
    .bind(s.tool)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        s.run_id,
        Some(id),
        EventType::StepCreated,
        json!({ "step_id": id, "parent_step_id": s.parent, "kind": s.kind.as_str(), "status": "running",
                "title": s.title, "model": s.model, "tool": s.tool }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct StepUsage {
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_micros: i64,
}

/// Moves a step to a terminal status with a public, factual summary.
pub async fn finish(
    db: &Db,
    scope: Scope,
    run_id: Uuid,
    step_id: Uuid,
    status: StepStatus,
    summary: Option<&str>,
    usage: StepUsage,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let locale = language(&mut tx).await?;
    let summary = summary.map(|s| said::line(s, &locale).chars().take(4000).collect::<String>());
    sqlx::query(
        "UPDATE run_steps SET status = $2::step_status, public_summary = $3, tokens_in = $4, tokens_out = $5,
             cost_micros = $6, finished_at = now() WHERE id = $1",
    )
    .bind(step_id)
    .bind(status.as_str())
    .bind(&summary)
    .bind(usage.tokens_in)
    .bind(usage.tokens_out)
    .bind(usage.cost_micros)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run_id,
        Some(step_id),
        EventType::StepUpdated,
        json!({ "step_id": step_id, "status": status.as_str(), "summary": summary,
                "usage": { "tokens_in": usage.tokens_in, "tokens_out": usage.tokens_out, "cost_micros": usage.cost_micros } }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// The language of the person: every sentence of the catalogs is kept in it (ADR-0254).
async fn language(tx: &mut Tx) -> Result<String, Error> {
    let known: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(known.unwrap_or_else(|| "en".into()))
}

/// After a crash, steps left "running" are closed: steps that may have had an external side effect
/// (tools) become `uncertain` (never retried blindly), the others `failed`. Tool steps tied to a
/// model tool call are left to the agent loop, which replays or reconciles them. Returns how many.
pub async fn close_interrupted(db: &Db, scope: Scope, run_id: Uuid) -> Result<u64, Error> {
    let mut tx = db.scoped(scope).await?;
    let locale = language(&mut tx).await?;
    let summary = said::line("Interrupted (the worker stopped).", &locale);
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "UPDATE run_steps SET status = CASE WHEN kind = 'tool' THEN 'uncertain'::step_status ELSE 'failed'::step_status END,
             public_summary = coalesce(public_summary, $2), finished_at = now()
         WHERE run_id = $1 AND status = 'running' AND tool_call_id IS NULL RETURNING id, status::text",
    )
    .bind(run_id)
    .bind(summary)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    for (id, status) in &rows {
        events::append(
            &mut tx,
            scope.tenant_id,
            run_id,
            Some(*id),
            EventType::StepUpdated,
            json!({ "step_id": id, "status": status, "summary": summary }),
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(rows.len() as u64)
}

/// Closes what a stopped request and its helpers left open: a tool may have had its effect, so its
/// outcome is said to be unknown unless it had not started.
pub async fn close_stopped(tx: &mut Tx, scope: Scope, run_id: Uuid) -> Result<(), Error> {
    let locale = language(tx).await?;
    let summary = said::line("Stopped at your request.", &locale);
    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "UPDATE run_steps s SET status = CASE WHEN s.kind = 'tool' AND s.status = 'running'
                 THEN 'uncertain'::step_status ELSE 'cancelled'::step_status END,
             public_summary = coalesce(s.public_summary, $2), finished_at = now()
         FROM runs r
         WHERE r.id = s.run_id AND (r.id = $1 OR r.parent_run_id = $1)
           AND s.status IN ('pending', 'running', 'waiting_user')
         RETURNING s.id, s.run_id, s.status::text",
    )
    .bind(run_id)
    .bind(summary)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (id, run, status) in &rows {
        events::append(
            tx,
            scope.tenant_id,
            *run,
            Some(*id),
            EventType::StepUpdated,
            json!({ "step_id": id, "status": status, "summary": summary }),
        )
        .await?;
    }
    Ok(())
}

/// What a tool call produced, as given back to the model (kept for replay after a crash).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolResultRecord {
    pub content: String,
    pub is_error: bool,
    /// What the call created or changed (shown as a link in the result, never to the model).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<crate::tools::Subject>,
    /// What was full, when that is why it failed: shown with what can be done (ADR-0142).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Blocked>,
    /// What it brought back was made to steer the assistant (ADR-0196).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trap: Option<crate::traps::Trap>,
}

#[derive(Debug, Clone)]
pub struct ToolStep {
    pub id: Uuid,
    pub status: StepStatus,
    pub result: Option<ToolResultRecord>,
    /// Created by this call (false: found from an earlier attempt).
    pub created: bool,
}

/// The step of a model tool call: created on first sight, found again on resume.
pub async fn tool_step(
    db: &Db,
    scope: Scope,
    run_id: Uuid,
    call_id: &str,
    title: &str,
    tool: &str,
) -> Result<ToolStep, Error> {
    let mut tx = db.scoped(scope).await?;
    let id = new_id();
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO run_steps (id, tenant_id, run_id, kind, status, title, tool, tool_call_id, idempotency_key, started_at)
         VALUES ($1, $2, $3, 'tool', 'running', $4, $5, $6, $7, now())
         ON CONFLICT (run_id, tool_call_id) WHERE tool_call_id IS NOT NULL DO NOTHING RETURNING id",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(run_id)
    .bind(title)
    .bind(tool)
    .bind(call_id)
    .bind(format!("{run_id}:{call_id}"))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let step = if let Some(id) = inserted {
        events::append(
            &mut tx,
            scope.tenant_id,
            run_id,
            Some(id),
            EventType::StepCreated,
            json!({ "step_id": id, "parent_step_id": null, "kind": "tool", "status": "running",
                    "title": title, "model": null, "tool": tool }),
        )
        .await?;
        ToolStep {
            id,
            status: StepStatus::Running,
            result: None,
            created: true,
        }
    } else {
        let (id, status, result): (Uuid, String, Option<serde_json::Value>) = sqlx::query_as(
            "SELECT id, status::text, tool_result FROM run_steps WHERE run_id = $1 AND tool_call_id = $2",
        )
        .bind(run_id)
        .bind(call_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        ToolStep {
            id,
            status: StepStatus::parse(&status).unwrap_or(StepStatus::Failed),
            result: result.and_then(|v| serde_json::from_value(v).ok()),
            created: false,
        }
    };
    tx.commit().await.map_err(db_err)?;
    Ok(step)
}

/// Non-terminal status change (running ⇄ waiting for the user).
pub async fn set_status(
    db: &Db,
    scope: Scope,
    run_id: Uuid,
    step_id: Uuid,
    status: StepStatus,
    summary: Option<&str>,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let locale = language(&mut tx).await?;
    let summary = summary.map(|s| said::line(s, &locale));
    sqlx::query("UPDATE run_steps SET status = $2::step_status, public_summary = coalesce($3, public_summary) WHERE id = $1")
        .bind(step_id)
        .bind(status.as_str())
        .bind(summary)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run_id,
        Some(step_id),
        EventType::StepUpdated,
        json!({ "step_id": step_id, "status": status.as_str(), "summary": summary }),
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// Whether a call of an earlier turn of this run gave the model exactly this, `told`. The calls of one turn are written
/// together: none of them knew yet.
pub async fn failed_before(tx: &mut Tx, run: Uuid, told: &str) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM run_steps s
             WHERE s.run_id = $1 AND s.kind = 'tool' AND s.status = 'failed' AND s.tool_result ->> 'content' = $2
               AND s.finished_at < (SELECT max(t.created_at) FROM run_turns t
                                     WHERE t.run_id = $1 AND t.message ->> 'role' = 'assistant'))",
    )
    .bind(run)
    .bind(told)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Terminal status of a tool step, with the result kept for replay (one transaction: a crash never
/// leaves a recorded result on a step that still looks unfinished).
pub async fn finish_tool(
    db: &Db,
    scope: Scope,
    run_id: Uuid,
    step_id: Uuid,
    status: StepStatus,
    summary: &str,
    result: &ToolResultRecord,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let locale = language(&mut tx).await?;
    let summary: String = said::line(summary, &locale).chars().take(4000).collect();
    sqlx::query(
        "UPDATE run_steps SET status = $2::step_status, public_summary = $3, tool_result = $4, finished_at = now()
         WHERE id = $1",
    )
    .bind(step_id)
    .bind(status.as_str())
    .bind(&summary)
    .bind(serde_json::to_value(result).map_err(Error::internal)?)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run_id,
        Some(step_id),
        EventType::StepUpdated,
        json!({ "step_id": step_id, "status": status.as_str(), "summary": summary,
                "subject": result.subject, "blocked": result.blocked, "trap": result.trap }),
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// A step that runs waits for a place, or has it (`None`): said while it does (ADR-0142).
pub async fn waits(
    db: &Db,
    scope: Scope,
    run_id: Uuid,
    step_id: Uuid,
    blocked: Option<&Blocked>,
    since: OffsetDateTime,
) -> Result<(), Error> {
    let since = since.format(&Rfc3339).map_err(Error::internal)?;
    let mut tx = db.scoped(scope).await?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run_id,
        Some(step_id),
        EventType::StepUpdated,
        json!({ "step_id": step_id, "status": StepStatus::Running.as_str(), "blocked": blocked,
                "since": blocked.map(|_| since) }),
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// The program a step ran, shown in Activity. Text the model wrote: vault values never reach it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = StepCode)]
pub struct StepCode {
    /// `python`, `node` or `bash`.
    pub language: String,
    pub source: String,
    /// The source was cut (64 KiB at most are kept).
    pub truncated: bool,
}

/// Longest source kept with a step.
pub const MAX_SHOWN_CODE: usize = 64 * 1024;

impl StepCode {
    pub fn new(language: &str, source: &str) -> Self {
        let truncated = source.chars().count() > MAX_SHOWN_CODE;
        let source = source.chars().take(MAX_SHOWN_CODE).collect();
        Self {
            language: language.into(),
            source,
            truncated,
        }
    }
}

/// Keeps the program a tool step runs with the step.
pub async fn set_code(db: &Db, scope: Scope, step_id: Uuid, code: &StepCode) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE run_steps SET code = $2 WHERE id = $1")
        .bind(step_id)
        .bind(sqlx::types::Json(code))
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}
