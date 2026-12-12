//! Statistics (H-004): model usage, runs and storage over a period, for one person or (for
//! instance administrators) everyone on the instance.
//!
//! Model usage reads the daily roll-ups before the retention watermark and the detailed calls
//! after it (see the `usage_rollup` migration), so a period may reach back further than the detail
//! window. Days are UTC days.

use std::collections::HashMap;

use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use time::Date;
use uuid::Uuid;

/// Model usage for one day, workspace, person, agent, provider and model.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UsageRow {
    pub day: Date,
    pub workspace_id: Uuid,
    pub user_id: Uuid,
    pub agent_id: Option<Uuid>,
    pub provider_id: Option<Uuid>,
    pub model: String,
    pub calls: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cached_tokens: i64,
    pub reasoning_tokens: i64,
    /// Known costs in the instance currency. Calls priced in another currency (before a currency
    /// change) or without a price count in `unpriced_calls` instead.
    pub cost_micros: i64,
    pub unpriced_calls: i64,
    pub estimated_calls: i64,
    pub estimated_cost_micros: i64,
    pub savings_micros: i64,
}

/// Usage rows since `from` (inclusive). Row-level security limits them to the caller unless the
/// caller is an instance administrator; `everyone` widens an administrator's view to the instance.
pub async fn usage(
    tx: &mut Tx,
    scope: Scope,
    from: Date,
    everyone: bool,
    currency: &str,
) -> Result<Vec<UsageRow>, Error> {
    sqlx::query_as::<_, UsageRow>(
        "WITH wm AS (SELECT detail_from FROM usage_retention),
         src AS (
            SELECT (r.created_at AT TIME ZONE 'UTC')::date AS day, r.workspace_id, r.user_id,
                   r.agent_id, r.provider_id, r.model, 1::bigint AS calls, r.tokens_in, r.tokens_out,
                   r.cached_tokens, r.reasoning_tokens,
                   CASE WHEN r.currency = $3 THEN coalesce(r.cost_micros, 0) ELSE 0 END AS cost,
                   (r.cost_micros IS NULL OR r.currency <> $3)::int::bigint AS unpriced,
                   r.estimated::int::bigint AS est_calls,
                   CASE WHEN r.estimated AND r.currency = $3 THEN coalesce(r.cost_micros, 0) ELSE 0 END AS est_cost,
                   CASE WHEN r.currency = $3 THEN usage_savings_micros(r.cached_tokens, p) ELSE 0 END AS savings
            FROM usage_records r
            LEFT JOIN model_prices p ON p.id = r.price_id
            WHERE r.created_at >= ($1::date)::timestamp AT TIME ZONE 'UTC'
              AND ($4 OR r.user_id = $2)
            UNION ALL
            SELECT d.day, d.workspace_id, d.user_id, d.agent_id, d.provider_id, d.model, d.calls,
                   d.tokens_in, d.tokens_out, d.cached_tokens, d.reasoning_tokens,
                   CASE WHEN d.currency = $3 THEN d.cost_micros ELSE 0 END,
                   CASE WHEN d.currency = $3 THEN d.unpriced_calls ELSE d.calls END,
                   d.estimated_calls,
                   CASE WHEN d.currency = $3 THEN d.estimated_cost_micros ELSE 0 END,
                   CASE WHEN d.currency = $3 THEN d.savings_micros ELSE 0 END
            FROM usage_daily d, wm
            WHERE d.day >= $1 AND d.day < (wm.detail_from AT TIME ZONE 'UTC')::date
              AND ($4 OR d.user_id = $2)
         )
         SELECT day, workspace_id, user_id, agent_id, provider_id, model,
                sum(calls)::bigint AS calls, sum(tokens_in)::bigint AS tokens_in,
                sum(tokens_out)::bigint AS tokens_out, sum(cached_tokens)::bigint AS cached_tokens,
                sum(reasoning_tokens)::bigint AS reasoning_tokens, sum(cost)::bigint AS cost_micros,
                sum(unpriced)::bigint AS unpriced_calls, sum(est_calls)::bigint AS estimated_calls,
                sum(est_cost)::bigint AS estimated_cost_micros, sum(savings)::bigint AS savings_micros
         FROM src
         GROUP BY day, workspace_id, user_id, agent_id, provider_id, model
         ORDER BY day, model",
    )
    .bind(from)
    .bind(scope.user_id)
    .bind(currency)
    .bind(everyone)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Names for the ids that appear in `rows`, within the caller's tenant. Only ids the caller's
/// rows already reference are looked up, so no other name is revealed.
#[derive(Debug, Default)]
pub struct Labels {
    pub workspaces: HashMap<Uuid, String>,
    pub users: HashMap<Uuid, String>,
    pub agents: HashMap<Uuid, String>,
    pub providers: HashMap<Uuid, String>,
}

pub async fn labels(db: &Db, tenant: Uuid, rows: &[UsageRow]) -> Result<Labels, Error> {
    fn ids(it: impl Iterator<Item = Uuid>) -> Vec<Uuid> {
        let mut v: Vec<Uuid> = it.collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    async fn names(
        db: &Db,
        sql: &'static str,
        tenant: Uuid,
        ids: Vec<Uuid>,
    ) -> Result<HashMap<Uuid, String>, Error> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(Uuid, String)> = sqlx::query_as(sql)
            .bind(tenant)
            .bind(ids)
            .fetch_all(db.system())
            .await
            .map_err(db_err)?;
        Ok(rows.into_iter().collect())
    }
    Ok(Labels {
        workspaces: names(
            db,
            "SELECT id, name FROM workspaces WHERE tenant_id = $1 AND id = ANY ($2)",
            tenant,
            ids(rows.iter().map(|r| r.workspace_id)),
        )
        .await?,
        users: names(
            db,
            "SELECT id, display_name FROM users WHERE tenant_id = $1 AND id = ANY ($2)",
            tenant,
            ids(rows.iter().map(|r| r.user_id)),
        )
        .await?,
        agents: names(
            db,
            "SELECT a.id, u.display_name FROM agents a JOIN users u ON u.id = a.owner_user_id
             WHERE a.tenant_id = $1 AND a.id = ANY ($2)",
            tenant,
            ids(rows.iter().filter_map(|r| r.agent_id)),
        )
        .await?,
        providers: names(
            db,
            "SELECT id, label FROM model_providers WHERE tenant_id = $1 AND id = ANY ($2)",
            tenant,
            ids(rows.iter().filter_map(|r| r.provider_id)),
        )
        .await?,
    })
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RunDay {
    pub day: Date,
    pub runs: i64,
    pub failed: i64,
}

#[derive(Debug, Clone, Default)]
pub struct RunStats {
    pub total: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub cancelled: i64,
    /// Still queued, running, paused or waiting for the person.
    pub open: i64,
    /// Median and 95th percentile of finished runs' durations, in milliseconds.
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub automation: i64,
    pub days: Vec<RunDay>,
}

/// Runs started since `from`. Counts only: no content. `everyone` (administrators) counts every
/// run of the tenant, which row-level security would otherwise hide.
pub async fn runs(db: &Db, scope: Scope, from: Date, everyone: bool) -> Result<RunStats, Error> {
    type Totals = (i64, i64, i64, i64, i64, Option<f64>, Option<f64>, i64);
    let pool = db.system();
    let t: Totals = sqlx::query_as(
        "SELECT count(*),
                count(*) FILTER (WHERE status = 'succeeded'),
                count(*) FILTER (WHERE status = 'failed'),
                count(*) FILTER (WHERE status = 'cancelled'),
                count(*) FILTER (WHERE status IN ('queued', 'running', 'waiting_user', 'paused')),
                percentile_cont(0.5) WITHIN GROUP (ORDER BY extract(epoch FROM finished_at - started_at) * 1000)
                    FILTER (WHERE finished_at IS NOT NULL AND started_at IS NOT NULL),
                percentile_cont(0.95) WITHIN GROUP (ORDER BY extract(epoch FROM finished_at - started_at) * 1000)
                    FILTER (WHERE finished_at IS NOT NULL AND started_at IS NOT NULL),
                count(*) FILTER (WHERE trigger = 'automation')
         FROM runs
         WHERE tenant_id = $1 AND ($3 OR user_id = $2)
           AND created_at >= ($4::date)::timestamp AT TIME ZONE 'UTC'",
    )
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(everyone)
    .bind(from)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    let days = sqlx::query_as::<_, RunDay>(
        "SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*) AS runs,
                count(*) FILTER (WHERE status = 'failed') AS failed
         FROM runs
         WHERE tenant_id = $1 AND ($3 OR user_id = $2)
           AND created_at >= ($4::date)::timestamp AT TIME ZONE 'UTC'
         GROUP BY 1 ORDER BY 1",
    )
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(everyone)
    .bind(from)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    Ok(RunStats {
        total: t.0,
        succeeded: t.1,
        failed: t.2,
        cancelled: t.3,
        open: t.4,
        p50_ms: t.5,
        p95_ms: t.6,
        automation: t.7,
        days,
    })
}

/// Bytes of the files the person created (or, with `everyone`, of every file of the tenant),
/// trash excluded.
pub async fn storage_bytes(db: &Db, scope: Scope, everyone: bool) -> Result<i64, Error> {
    sqlx::query_scalar(
        "SELECT coalesce(sum(size), 0)::bigint FROM files
         WHERE tenant_id = $1 AND deleted_at IS NULL AND ($3 OR created_by = $2)",
    )
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(everyone)
    .fetch_one(db.system())
    .await
    .map_err(db_err)
}

/// Rolls up detailed usage older than `detail_days` (whole UTC days) and deletes it. Returns the
/// number of calls rolled up. Run by the maintenance job.
pub async fn rollup(db: &Db, detail_days: u32) -> Result<i64, Error> {
    sqlx::query_scalar(
        "SELECT usage_rollup(date_trunc('day', now() AT TIME ZONE 'UTC' - make_interval(days => $1)) AT TIME ZONE 'UTC')",
    )
    .bind(i32::try_from(detail_days).unwrap_or(i32::MAX))
    .fetch_one(db.system())
    .await
    .map_err(db_err)
}
