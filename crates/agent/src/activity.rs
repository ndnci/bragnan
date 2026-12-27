//! Activity (Mission Control): the person's runs, past and present, and the steps of one run with
//! the helper runs it delegated to.
//!
//! Only what the run log already exposes is returned: titles, public summaries, tools, models,
//! timings, tokens and costs. Model transcripts and raw tool results stay private to the worker.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// A run as listed in Activity.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = ActivityRun)]
pub struct RunSummary {
    pub id: Uuid,
    pub parent_run_id: Option<Uuid>,
    /// `queued`, `running`, `waiting_user`, `paused`, `succeeded`, `failed` or `cancelled`.
    pub status: String,
    /// The request (start of the message), the automation's name, the part of a helper, or the first
    /// step's title (a call from another app has no message).
    pub title: String,
    /// `user`, `automation`, `channel` (a chat app or email), `mcp` (another app) or `system`
    /// (helpers).
    pub trigger: String,
    pub automation_id: Option<Uuid>,
    pub conversation_id: Uuid,
    pub model: Option<String>,
    /// The person chose the model: `message` (this message only) or `kept` (every message).
    pub model_chosen_by: Option<String>,
    /// Why it, or one of its helpers, moved to the performance models: `writes_code`,
    /// `code_helper` (ADR-0076) or `stuck` (ADR-0085).
    pub performance_reason: Option<String>,
    pub tokens: i64,
    /// Millionths of the instance currency unit, helpers included.
    pub cost_micros: i64,
    pub steps: i64,
    pub helpers: i64,
    /// Approvals waiting for an answer.
    pub pending_approvals: i64,
    pub pause_requested: bool,
    /// The person's other requests give way to it (ADR-0172).
    pub urgent: bool,
    /// It stops to let an urgent request go first, and goes on by itself after it.
    pub gives_way: bool,
    /// The request that handed it over (ADR-0173).
    pub handed_by: Option<Uuid>,
    pub cancel_requested: bool,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub stop_reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

const SUMMARY: &str = "SELECT r.id, r.parent_run_id, r.status::text AS status,
    coalesce(nullif(left(m.content, 160), ''), a.name, r.goal,
        (SELECT left(s.title, 160) FROM run_steps s WHERE s.run_id = r.id ORDER BY s.created_at, s.id LIMIT 1), '') AS title,
    r.trigger, r.automation_id, r.conversation_id, r.model, r.model_chosen_by,
    coalesce(r.performance_reason, (SELECT x.performance_reason FROM runs x
        WHERE x.parent_run_id = r.id AND x.performance_reason IS NOT NULL LIMIT 1)) AS performance_reason,
    (SELECT coalesce(sum(x.tokens_in + x.tokens_out), 0)::bigint FROM runs x WHERE x.id = r.id OR x.parent_run_id = r.id) AS tokens,
    (SELECT coalesce(sum(x.cost_micros), 0)::bigint FROM runs x WHERE x.id = r.id OR x.parent_run_id = r.id) AS cost_micros,
    (SELECT count(*) FROM run_steps s WHERE s.run_id = r.id) AS steps,
    (SELECT count(*) FROM runs x WHERE x.parent_run_id = r.id) AS helpers,
    (SELECT count(*) FROM approvals p WHERE p.run_id = r.id AND p.status = 'pending') AS pending_approvals,
    r.pause_requested, r.urgent, (r.gives_way_to IS NOT NULL OR r.waits_for IS NOT NULL) AS gives_way, r.handed_by,
    r.cancel_requested, r.error_code, r.error_message, r.stop_reason,
    r.created_at, r.started_at, r.finished_at
    FROM runs r LEFT JOIN messages m ON m.id = r.input_message_id
    LEFT JOIN automations a ON a.id = r.automation_id";

/// Which runs to list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ActivityFilter)]
pub enum Filter {
    /// Queued, running or paused.
    Active,
    /// Waiting for an answer (an approval or a question), or for more at a limit.
    Attention,
    Succeeded,
    /// Failed or cancelled.
    Failed,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct Query {
    pub filter: Option<Filter>,
    /// Words of the request or the automation's name.
    pub q: Option<String>,
    /// Runs started before this one (paging).
    pub before: Option<Uuid>,
    /// 1–100, default 40.
    pub limit: Option<i64>,
}

/// The person's top-level runs, newest first.
pub async fn list(tx: &mut Tx, q: &Query) -> Result<Vec<RunSummary>, Error> {
    let statuses: Option<&[&str]> = q.filter.map(|f| match f {
        Filter::Active => &["queued", "running", "paused"][..],
        Filter::Attention => &["waiting_user"][..],
        Filter::Succeeded => &["succeeded"][..],
        Filter::Failed => &["failed", "cancelled"][..],
    });
    let pattern = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        format!(
            "%{}%",
            s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        )
    });
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SUMMARY} WHERE r.parent_run_id IS NULL
           AND NOT EXISTS (SELECT 1 FROM conversations v WHERE v.id = r.conversation_id AND v.private IS NOT NULL)
           AND ($1::text[] IS NULL OR r.status::text = ANY ($1)
                -- Waiting at a limit for the person to give it more (ADR-0098).
                OR ($5 AND r.status = 'paused' AND r.stop_reason IS NOT NULL))
           AND ($2::text IS NULL OR m.content ILIKE $2 OR a.name ILIKE $2)
           AND ($3::uuid IS NULL OR (r.created_at, r.id) < (SELECT created_at, id FROM runs WHERE id = $3))
         ORDER BY r.created_at DESC, r.id DESC LIMIT $4"
    )))
    .bind(statuses.map(|s| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>()))
    .bind(pattern)
    .bind(q.before)
    .bind(q.limit.unwrap_or(40).clamp(1, 100))
    .bind(q.filter == Some(Filter::Attention))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// One step of a run, as public as the run log.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = ActivityStep)]
pub struct Step {
    pub id: Uuid,
    pub run_id: Uuid,
    pub parent_step_id: Option<Uuid>,
    /// `interpret`, `context`, `plan`, `model`, `tool`, `approval`, `delegate`, `verify` or `respond`.
    pub kind: String,
    /// `pending`, `running`, `waiting_user`, `paused`, `succeeded`, `failed`, `cancelled` or `uncertain`.
    pub status: String,
    pub title: String,
    /// What happened, redacted for display.
    pub summary: Option<String>,
    pub tool: Option<String>,
    pub model: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_micros: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    #[schema(value_type = Option<crate::steps::StepCode>)]
    pub code: Option<sqlx::types::Json<crate::steps::StepCode>>,
}

/// A helper run and the step of its parent that started it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = ActivityHelper)]
pub struct Helper {
    pub run: RunSummary,
    /// The parent's `delegate` step running when the helper was created.
    pub from_step_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = ActivityGraph)]
pub struct Graph {
    pub run: RunSummary,
    /// The agent's plan: `[{title, status}]`.
    #[schema(value_type = Option<Object>)]
    pub plan: Option<serde_json::Value>,
    /// Steps of the run and of its helpers, oldest first.
    pub steps: Vec<Step>,
    pub helpers: Vec<Helper>,
}

/// Steps kept per graph; older ones of very long runs are left out (the count says so).
const MAX_STEPS: i64 = 500;

async fn summary(tx: &mut Tx, id: Uuid) -> Result<RunSummary, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SUMMARY} WHERE r.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

/// A run with its steps and helpers (at most two levels below it).
pub async fn graph(tx: &mut Tx, id: Uuid) -> Result<Graph, Error> {
    let run = summary(tx, id).await?;
    let plan: Option<serde_json::Value> = sqlx::query_scalar("SELECT plan FROM runs WHERE id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let helper_ids: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "WITH RECURSIVE down AS (
             SELECT id, parent_step_id, created_at, 1 AS depth FROM runs WHERE parent_run_id = $1
             UNION ALL SELECT r.id, r.parent_step_id, r.created_at, d.depth + 1 FROM runs r
                 JOIN down d ON r.parent_run_id = d.id WHERE d.depth < 2)
         SELECT id, parent_step_id FROM down ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut all = vec![id];
    all.extend(helper_ids.iter().map(|(h, _)| *h));
    let steps: Vec<Step> = sqlx::query_as(
        "SELECT * FROM (
             SELECT id, run_id, parent_step_id, kind, status::text AS status, title, public_summary AS summary, tool,
                    model, tokens_in, tokens_out, cost_micros, created_at, started_at, finished_at, code
             FROM run_steps WHERE run_id = ANY ($1) ORDER BY created_at DESC, id DESC LIMIT $2) s
         ORDER BY created_at, id",
    )
    .bind(&all)
    .bind(MAX_STEPS)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut helpers = Vec::with_capacity(helper_ids.len());
    for (h, from) in helper_ids {
        let run = summary(tx, h).await?;
        // Helpers from before ADR-0098 do not name their step: the delegation that came before.
        let from_step_id = from.or_else(|| {
            let parent = run.parent_run_id?;
            steps
                .iter()
                .filter(|s| s.run_id == parent && s.kind == "delegate" && s.created_at <= run.created_at)
                .max_by_key(|s| (s.created_at, s.id))
                .map(|s| s.id)
        });
        helpers.push(Helper { run, from_step_id });
    }
    Ok(Graph {
        run,
        plan,
        steps,
        helpers,
    })
}
