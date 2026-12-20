//! Statistics (H-004, W-012): totals, breakdowns and exports of model usage, runs and storage.

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    extract::{Query, State},
    http::header,
    response::IntoResponse,
};
use bragnan_agent::{
    stats::{self, Labels, UsageRow},
    usage,
};
use bragnan_core::access::Capability;
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::{Date, Duration, OffsetDateTime};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct StatsQuery {
    /// Days to cover, today included (1 to 731; 30 by default).
    pub days: Option<u32>,
    /// Everyone on the instance instead of only you (instance administrators only).
    pub everyone: Option<bool>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExportQuery {
    pub days: Option<u32>,
    pub everyone: Option<bool>,
    /// `csv` (default) or `json`.
    pub format: Option<String>,
}

#[derive(Serialize, ToSchema, Default)]
pub struct UsageTotalsDto {
    pub calls: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cached_tokens: i64,
    pub reasoning_tokens: i64,
    /// Known costs, in millionths of the instance currency.
    pub cost_micros: i64,
    /// Calls without a known price in the instance currency: their cost is unknown, not zero.
    pub unpriced_calls: i64,
    /// Calls whose tokens Bragnan estimated because the provider reported none.
    pub estimated_calls: i64,
    pub estimated_cost_micros: i64,
    /// What cached input tokens saved: cached tokens × (input price − cached input price).
    pub savings_micros: i64,
}

impl UsageTotalsDto {
    fn add(&mut self, r: &UsageRow) {
        self.calls += r.calls;
        self.tokens_in += r.tokens_in;
        self.tokens_out += r.tokens_out;
        self.cached_tokens += r.cached_tokens;
        self.reasoning_tokens += r.reasoning_tokens;
        self.cost_micros += r.cost_micros;
        self.unpriced_calls += r.unpriced_calls;
        self.estimated_calls += r.estimated_calls;
        self.estimated_cost_micros += r.estimated_cost_micros;
        self.savings_micros += r.savings_micros;
    }
}

#[derive(Serialize, ToSchema)]
pub struct StatsDayDto {
    #[schema(value_type = String, format = Date)]
    pub day: String,
    pub calls: i64,
    pub tokens: i64,
    pub cost_micros: i64,
    pub runs: i64,
    pub failed_runs: i64,
}

#[derive(Serialize, ToSchema)]
pub struct BreakdownDto {
    /// Model name, or the id of the provider, agent, person or workspace; `null` when unknown.
    pub key: Option<String>,
    /// Display name; `null` when it is unknown or was deleted.
    pub label: Option<String>,
    pub calls: i64,
    pub tokens: i64,
    pub cost_micros: i64,
    pub unpriced_calls: i64,
}

#[derive(Serialize, ToSchema)]
pub struct RunStatsDto {
    pub total: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub cancelled: i64,
    pub open: i64,
    pub automation: i64,
    /// Median duration of finished runs, in milliseconds.
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
}

#[derive(Serialize, ToSchema)]
pub struct StatsDto {
    pub currency: String,
    #[schema(value_type = String, format = Date)]
    pub from: String,
    #[schema(value_type = String, format = Date)]
    pub to: String,
    pub everyone: bool,
    /// First day kept call by call; earlier days come from daily totals. `null`: nothing rolled up.
    #[schema(value_type = Option<String>, format = Date)]
    pub detail_from: Option<String>,
    pub totals: UsageTotalsDto,
    /// One entry per day of the period, oldest first, zero-filled.
    pub days: Vec<StatsDayDto>,
    pub by_model: Vec<BreakdownDto>,
    pub by_provider: Vec<BreakdownDto>,
    pub by_agent: Vec<BreakdownDto>,
    pub by_user: Vec<BreakdownDto>,
    pub by_workspace: Vec<BreakdownDto>,
    pub runs: RunStatsDto,
    /// Bytes of files (trash excluded).
    pub storage_bytes: i64,
}

struct Period {
    from: Date,
    to: Date,
    everyone: bool,
}

fn period(days: Option<u32>, everyone: Option<bool>, admin: bool) -> Result<Period, Error> {
    let days = days.unwrap_or(30);
    if !(1..=731).contains(&days) {
        return Err(Error::field("days", "out_of_range"));
    }
    let everyone = everyone.unwrap_or(false);
    if everyone && !admin {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only instance administrators can see everyone's statistics.",
        ));
    }
    let to = OffsetDateTime::now_utc().date();
    Ok(Period {
        from: to - Duration::days(i64::from(days) - 1),
        to,
        everyone,
    })
}

async fn load(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    p: &Period,
) -> Result<(String, Option<OffsetDateTime>, Vec<UsageRow>, Labels), Error> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let currency = usage::instance_currency(&mut tx).await?;
    let rows = stats::usage(&mut tx, scope, p.from, p.everyone, &currency).await?;
    // '-infinity' (nothing rolled up yet) has no Rust value: it comes back as NULL.
    let detail_from: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT CASE WHEN isfinite(detail_from) THEN detail_from END FROM usage_retention",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let labels = stats::labels(&state.db, scope.tenant_id, &rows).await?;
    Ok((currency, detail_from, rows, labels))
}

fn breakdown<K: Ord + Clone>(
    rows: &[UsageRow],
    key: impl Fn(&UsageRow) -> Option<K>,
    show: impl Fn(&K) -> (String, Option<String>),
) -> Vec<BreakdownDto> {
    let mut groups: BTreeMap<Option<K>, BreakdownDto> = BTreeMap::new();
    for r in rows {
        let k = key(r);
        let e = groups.entry(k.clone()).or_insert_with(|| {
            let (key, label) = k.as_ref().map(&show).map_or((None, None), |(k, l)| (Some(k), l));
            BreakdownDto {
                key,
                label,
                calls: 0,
                tokens: 0,
                cost_micros: 0,
                unpriced_calls: 0,
            }
        });
        e.calls += r.calls;
        e.tokens += r.tokens_in + r.tokens_out;
        e.cost_micros += r.cost_micros;
        e.unpriced_calls += r.unpriced_calls;
    }
    let mut out: Vec<BreakdownDto> = groups.into_values().collect();
    out.sort_by(|a, b| b.cost_micros.cmp(&a.cost_micros).then(b.tokens.cmp(&a.tokens)));
    out
}

fn named(map: &HashMap<Uuid, String>) -> impl Fn(&Uuid) -> (String, Option<String>) + '_ {
    |id| (id.to_string(), map.get(id).cloned())
}

#[utoipa::path(get, operation_id = "getStats", path = "/api/v1/stats", tag = "stats", params(StatsQuery),
    responses((status = 200, body = StatsDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn get_stats(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<StatsQuery>,
) -> ApiResult<Json<StatsDto>> {
    let p = period(q.days, q.everyone, ctx.can(Capability::Limits))?;
    let (currency, detail_from, rows, labels) = load(&state, &ctx, &p).await?;
    let runs = stats::runs(&state.db, ctx.scope(), p.from, p.everyone).await?;
    let storage_bytes = stats::storage_bytes(&state.db, ctx.scope(), p.everyone).await?;

    let mut totals = UsageTotalsDto::default();
    let mut days: BTreeMap<Date, StatsDayDto> = BTreeMap::new();
    let mut d = Some(p.from);
    while let Some(day) = d.filter(|day| *day <= p.to) {
        days.insert(
            day,
            StatsDayDto {
                day: day.to_string(),
                calls: 0,
                tokens: 0,
                cost_micros: 0,
                runs: 0,
                failed_runs: 0,
            },
        );
        d = day.next_day();
    }
    for r in &rows {
        totals.add(r);
        if let Some(e) = days.get_mut(&r.day) {
            e.calls += r.calls;
            e.tokens += r.tokens_in + r.tokens_out;
            e.cost_micros += r.cost_micros;
        }
    }
    for r in &runs.days {
        if let Some(e) = days.get_mut(&r.day) {
            e.runs = r.runs;
            e.failed_runs = r.failed;
        }
    }

    Ok(Json(StatsDto {
        currency,
        from: p.from.to_string(),
        to: p.to.to_string(),
        everyone: p.everyone,
        detail_from: detail_from.map(|t| t.date().to_string()),
        by_model: breakdown(&rows, |r| Some(r.model.clone()), |m| (m.clone(), Some(m.clone()))),
        by_provider: breakdown(&rows, |r| r.provider_id, named(&labels.providers)),
        by_agent: breakdown(&rows, |r| r.agent_id, named(&labels.agents)),
        by_user: breakdown(&rows, |r| Some(r.user_id), named(&labels.users)),
        by_workspace: breakdown(&rows, |r| Some(r.workspace_id), named(&labels.workspaces)),
        totals,
        days: days.into_values().collect(),
        runs: RunStatsDto {
            total: runs.total,
            succeeded: runs.succeeded,
            failed: runs.failed,
            cancelled: runs.cancelled,
            open: runs.open,
            automation: runs.automation,
            p50_ms: runs.p50_ms,
            p95_ms: runs.p95_ms,
        },
        storage_bytes,
    }))
}

#[derive(Serialize)]
struct ExportRow<'a> {
    day: String,
    workspace: &'a str,
    person: &'a str,
    agent: &'a str,
    provider: &'a str,
    model: &'a str,
    calls: i64,
    tokens_in: i64,
    tokens_out: i64,
    cached_tokens: i64,
    reasoning_tokens: i64,
    /// Decimal amount in `currency`; calls in `unpriced_calls` are not included.
    cost: String,
    currency: &'a str,
    unpriced_calls: i64,
    estimated_calls: i64,
    savings: String,
}

fn amount(micros: i64) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let m = micros.unsigned_abs();
    format!("{sign}{}.{:06}", m / 1_000_000, m % 1_000_000)
}

/// Names are written by people: a cell starting with a formula character is prefixed with `'` so
/// spreadsheets show it as text instead of running it.
fn cell(s: &str) -> String {
    match s.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{s}"),
        _ => s.to_owned(),
    }
}

#[utoipa::path(get, operation_id = "exportStats", path = "/api/v1/stats/export", tag = "stats", params(ExportQuery),
    responses((status = 200, description = "Usage per day, person, agent and model (CSV or JSON download)", content_type = "text/csv"),
              (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn export_stats(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ExportQuery>,
) -> ApiResult<impl IntoResponse> {
    let p = period(q.days, q.everyone, ctx.can(Capability::Limits))?;
    let json = match q.format.as_deref() {
        None | Some("csv") => false,
        Some("json") => true,
        Some(_) => return Err(Error::field("format", "invalid").into()),
    };
    let (currency, _, rows, labels) = load(&state, &ctx, &p).await?;
    let unknown = "";
    let name = |m: &HashMap<Uuid, String>, id: Option<Uuid>| {
        id.and_then(|i| m.get(&i).cloned())
            .unwrap_or_else(|| unknown.to_owned())
    };
    let named: Vec<[String; 4]> = rows
        .iter()
        .map(|r| {
            [
                name(&labels.workspaces, Some(r.workspace_id)),
                name(&labels.users, Some(r.user_id)),
                name(&labels.agents, r.agent_id),
                name(&labels.providers, r.provider_id),
            ]
        })
        .collect();
    let out: Vec<ExportRow<'_>> = rows
        .iter()
        .zip(&named)
        .map(|(r, n)| ExportRow {
            day: r.day.to_string(),
            workspace: &n[0],
            person: &n[1],
            agent: &n[2],
            provider: &n[3],
            model: &r.model,
            calls: r.calls,
            tokens_in: r.tokens_in,
            tokens_out: r.tokens_out,
            cached_tokens: r.cached_tokens,
            reasoning_tokens: r.reasoning_tokens,
            cost: amount(r.cost_micros),
            currency: &currency,
            unpriced_calls: r.unpriced_calls,
            estimated_calls: r.estimated_calls,
            savings: amount(r.savings_micros),
        })
        .collect();
    let file = format!("bragnan-usage-{}-{}", p.from, p.to);
    let (body, kind, ext) = if json {
        let body = serde_json::to_vec_pretty(&out).map_err(Error::internal)?;
        (body, "application/json", "json")
    } else {
        let mut w = csv::Writer::from_writer(Vec::new());
        for r in &out {
            let safe = ExportRow {
                workspace: &cell(r.workspace),
                person: &cell(r.person),
                agent: &cell(r.agent),
                provider: &cell(r.provider),
                model: &cell(r.model),
                day: r.day.clone(),
                cost: r.cost.clone(),
                savings: r.savings.clone(),
                ..*r
            };
            w.serialize(&safe).map_err(Error::internal)?;
        }
        if out.is_empty() {
            w.write_record([
                "day",
                "workspace",
                "person",
                "agent",
                "provider",
                "model",
                "calls",
                "tokens_in",
                "tokens_out",
                "cached_tokens",
                "reasoning_tokens",
                "cost",
                "currency",
                "unpriced_calls",
                "estimated_calls",
                "savings",
            ])
            .map_err(Error::internal)?;
        }
        let body = w.into_inner().map_err(Error::internal)?;
        (body, "text/csv; charset=utf-8", "csv")
    };
    Ok((
        [
            (header::CONTENT_TYPE, kind.to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{file}.{ext}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        body,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_and_formula_cells() {
        assert_eq!(amount(1_234_567), "1.234567");
        assert_eq!(amount(5), "0.000005");
        assert_eq!(amount(0), "0.000000");
        assert_eq!(cell("=HYPERLINK(\"x\")"), "'=HYPERLINK(\"x\")");
        assert_eq!(cell("-1"), "'-1");
        assert_eq!(cell("Ada"), "Ada");
    }
}
