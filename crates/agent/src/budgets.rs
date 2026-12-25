//! Budgets (P-006, ADR-0010): limits in money and/or tokens per instance, workspace, user or agent,
//! per day, week, month (UTC) or in total. Enforcement lives in [`crate::usage`]; this module is the
//! management side. Who may change what is enforced by row-level security:
//! - instance budgets: administrators;
//! - workspace budgets: the workspace's owners and admins (unless an administrator set it);
//! - user and agent budgets: the user for themself (unless an administrator set it).

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Budget {
    pub id: Uuid,
    pub scope: String,
    pub workspace_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub agent_id: Option<Uuid>,
    pub period: String,
    pub limit_micros: Option<i64>,
    pub limit_tokens: Option<i64>,
    pub alert_percent: i16,
    pub hard_stop: bool,
    pub set_by_admin: bool,
    /// Spent plus currently held, in the current period.
    pub spent_micros: i64,
    pub spent_tokens: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub period_start: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const SELECT: &str =
    "SELECT b.id, b.scope::text AS scope, b.workspace_id, b.user_id, b.agent_id, b.period::text AS period,
            b.limit_micros, b.limit_tokens, b.alert_percent, b.hard_stop, b.set_by_admin,
            o.spent_micros, o.spent_tokens,
            CASE WHEN o.period_start = '-infinity' THEN b.created_at ELSE o.period_start END AS period_start,
            b.created_at
     FROM budgets b JOIN budget_overview() o ON o.id = b.id";

pub async fn list(tx: &mut Tx) -> Result<Vec<Budget>, Error> {
    sqlx::query_as::<_, Budget>(sqlx::AssertSqlSafe(format!(
        "{SELECT} ORDER BY array_position(ARRAY['instance','workspace','user','agent'], b.scope::text), b.created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Whether a budget that stops the caller's assistant is spent, among those they can see.
pub async fn spent(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM budgets b JOIN budget_overview() o ON o.id = b.id
             WHERE b.hard_stop AND (o.spent_micros >= b.limit_micros OR o.spent_tokens >= b.limit_tokens)
               AND (b.scope = 'instance' OR b.user_id = app_user()
                    OR EXISTS (SELECT 1 FROM agents a WHERE a.owner_user_id = app_user()
                               AND (b.agent_id = a.id OR b.workspace_id = a.workspace_id))))",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

async fn get(tx: &mut Tx, id: Uuid) -> Result<Budget, Error> {
    sqlx::query_as::<_, Budget>(sqlx::AssertSqlSafe(format!("{SELECT} WHERE b.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

#[derive(Debug, Clone)]
pub struct BudgetInput {
    /// `instance`, `workspace`, `user` or `agent`.
    pub scope: String,
    pub workspace_id: Option<Uuid>,
    /// For `user` budgets set by an administrator on someone else; defaults to the caller.
    pub user_id: Option<Uuid>,
    /// `day`, `week`, `month` or `total`.
    pub period: String,
    pub limit_micros: Option<i64>,
    pub limit_tokens: Option<i64>,
    pub alert_percent: Option<i16>,
    pub hard_stop: Option<bool>,
}

fn forbidden() -> Error {
    Error::new(
        ErrorKind::Forbidden,
        "You cannot change this budget. Ask an administrator or the workspace's owner.",
    )
}

fn map_write(e: sqlx::Error) -> Error {
    match e.as_database_error().and_then(|d| d.code()) {
        Some(code) if code == "42501" => forbidden(),
        _ => db_err(e),
    }
}

fn validate_limits(limit_micros: Option<i64>, limit_tokens: Option<i64>, alert: i16) -> Result<(), Error> {
    if limit_micros.is_none() && limit_tokens.is_none() {
        return Err(Error::field("limit_micros", "required"));
    }
    if limit_micros.is_some_and(|v| v <= 0) {
        return Err(Error::field("limit_micros", "out_of_range"));
    }
    if limit_tokens.is_some_and(|v| v <= 0) {
        return Err(Error::field("limit_tokens", "out_of_range"));
    }
    if !(1..=100).contains(&alert) {
        return Err(Error::field("alert_percent", "out_of_range"));
    }
    Ok(())
}

pub async fn create(tx: &mut Tx, scope: Scope, is_admin: bool, b: BudgetInput) -> Result<Budget, Error> {
    if !["day", "week", "month", "total"].contains(&b.period.as_str()) {
        return Err(Error::field("period", "invalid"));
    }
    let alert = b.alert_percent.unwrap_or(80);
    validate_limits(b.limit_micros, b.limit_tokens, alert)?;
    let target = b.user_id.unwrap_or(scope.user_id);
    if target != scope.user_id && !is_admin {
        return Err(forbidden());
    }
    let (workspace_id, user_id, agent_id) = match b.scope.as_str() {
        "instance" => (None, None, None),
        "workspace" => (
            Some(
                b.workspace_id
                    .ok_or_else(|| Error::field("workspace_id", "required"))?,
            ),
            None,
            None,
        ),
        "user" => (None, Some(target), None),
        "agent" => {
            let agent: Uuid = sqlx::query_scalar("SELECT id FROM agents WHERE owner_user_id = $1")
                .bind(scope.user_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_err)?
                .ok_or_else(Error::not_found)?;
            (None, None, Some(agent))
        }
        _ => return Err(Error::field("scope", "invalid")),
    };
    // An administrator's limit on someone else cannot be lifted by that person.
    let set_by_admin = is_admin && b.scope == "user" && target != scope.user_id;
    let id = new_id();
    sqlx::query(
        "INSERT INTO budgets (id, tenant_id, scope, workspace_id, user_id, agent_id, period, limit_micros,
                              limit_tokens, alert_percent, hard_stop, set_by_admin, created_by)
         VALUES ($1, $2, $3::budget_scope, $4, $5, $6, $7::budget_period, $8, $9, $10, $11, $12, $13)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(&b.scope)
    .bind(workspace_id)
    .bind(user_id)
    .bind(agent_id)
    .bind(&b.period)
    .bind(b.limit_micros)
    .bind(b.limit_tokens)
    .bind(alert)
    .bind(b.hard_stop.unwrap_or(true))
    .bind(set_by_admin)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(map_write)?;
    get(tx, id).await
}

#[derive(Debug, Clone, Default)]
pub struct BudgetPatch {
    pub period: Option<String>,
    /// `Some(None)` removes the money limit.
    pub limit_micros: Option<Option<i64>>,
    pub limit_tokens: Option<Option<i64>>,
    pub alert_percent: Option<i16>,
    pub hard_stop: Option<bool>,
}

pub async fn update(tx: &mut Tx, id: Uuid, p: BudgetPatch) -> Result<Budget, Error> {
    let current = get(tx, id).await?;
    let period = p.period.unwrap_or(current.period);
    if !["day", "week", "month", "total"].contains(&period.as_str()) {
        return Err(Error::field("period", "invalid"));
    }
    let limit_micros = p.limit_micros.unwrap_or(current.limit_micros);
    let limit_tokens = p.limit_tokens.unwrap_or(current.limit_tokens);
    let alert = p.alert_percent.unwrap_or(current.alert_percent);
    validate_limits(limit_micros, limit_tokens, alert)?;
    let n = sqlx::query(
        "UPDATE budgets SET period = $2::budget_period, limit_micros = $3, limit_tokens = $4, alert_percent = $5,
                            hard_stop = $6, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&period)
    .bind(limit_micros)
    .bind(limit_tokens)
    .bind(alert)
    .bind(p.hard_stop.unwrap_or(current.hard_stop))
    .execute(&mut **tx)
    .await
    .map_err(map_write)?
    .rows_affected();
    if n == 0 {
        return Err(forbidden()); // visible but not writable
    }
    get(tx, id).await
}

pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    get(tx, id).await?;
    let n = sqlx::query("DELETE FROM budgets WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(map_write)?
        .rows_affected();
    if n == 0 {
        return Err(forbidden());
    }
    Ok(())
}

/// The caller's usage, summed per day over the last `days` days (for Settings and Stats).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct UsageDay {
    pub day: time::Date,
    pub model: String,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cached_tokens: i64,
    pub reasoning_tokens: i64,
    /// Sum of known costs; `unpriced_calls` counts the calls whose cost is unknown.
    pub cost_micros: i64,
    pub unpriced_calls: i64,
    pub estimated_calls: i64,
    pub calls: i64,
}

pub async fn usage_by_day(tx: &mut Tx, scope: Scope, days: i64) -> Result<Vec<UsageDay>, Error> {
    sqlx::query_as::<_, UsageDay>(
        "SELECT (created_at AT TIME ZONE 'UTC')::date AS day, model,
                sum(tokens_in)::bigint AS tokens_in, sum(tokens_out)::bigint AS tokens_out,
                sum(cached_tokens)::bigint AS cached_tokens, sum(reasoning_tokens)::bigint AS reasoning_tokens,
                coalesce(sum(cost_micros), 0)::bigint AS cost_micros,
                count(*) FILTER (WHERE cost_micros IS NULL) AS unpriced_calls,
                count(*) FILTER (WHERE estimated) AS estimated_calls,
                count(*) AS calls
         FROM usage_records
         WHERE user_id = $1 AND created_at >= now() - make_interval(days => $2::int)
         GROUP BY 1, 2 ORDER BY 1 DESC, 2",
    )
    .bind(scope.user_id)
    .bind(days.clamp(1, 366))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}
