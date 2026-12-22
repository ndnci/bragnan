//! The helpers of a request, in sight (ADR-0123): what each was asked, what it does now, since when,
//! and what it used. A request may have many: totals first, then a page at a time, those at work on top.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Longest goal kept, in characters.
const GOAL_CHARS: usize = 160;

/// What a helper is asked, in a few words: the title the model gave, else the first line of its task.
pub fn goal(title: Option<&str>, task: &str) -> Option<String> {
    let line = title
        .into_iter()
        .chain(task.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())?;
    let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= GOAL_CHARS {
        return Some(words);
    }
    let cut: String = words.chars().take(GOAL_CHARS - 1).collect();
    Some(format!("{}…", cut.trim_end()))
}

/// Given at once, unless fewer are asked for.
pub const PAGE: i64 = 60;

/// Where a helper stands, as people group them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HelperState)]
pub enum State {
    Working,
    /// For an answer, a budget or its turn.
    Waiting,
    Done,
    /// Failed or stopped.
    Failed,
}

impl State {
    fn statuses(self) -> &'static [&'static str] {
        match self {
            Self::Working => &["running"],
            Self::Waiting => &["queued", "paused", "waiting_user"],
            Self::Done => &["succeeded"],
            Self::Failed => &["failed", "cancelled"],
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct Query {
    pub state: Option<State>,
    /// Words of what they were asked.
    pub q: Option<String>,
    /// `state` (those at work first, the default), `cost`, `time` or `tokens`.
    pub sort: Option<String>,
    pub offset: Option<i64>,
    /// 1–200, default 60.
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = RequestHelper)]
pub struct Helper {
    pub id: Uuid,
    /// From 1, in the order they were started.
    pub number: i64,
    /// What it was asked, in a few words; nothing for one started before this was kept.
    pub goal: Option<String>,
    /// `queued`, `running`, `waiting_user`, `paused`, `succeeded`, `failed` or `cancelled`.
    pub status: String,
    pub cancel_requested: bool,
    /// The tool of its latest action, while it works.
    pub tool: Option<String>,
    /// Its latest action, redacted for display.
    pub doing: Option<String>,
    pub model: Option<String>,
    /// Actions so far: tools, not the turns of the model.
    pub actions: i64,
    pub tokens: i64,
    pub cost_micros: i64,
    /// What it read at its latest turn: how full its context is.
    pub context_tokens: i64,
    /// Since it started, until it ended, in milliseconds.
    pub elapsed_ms: i64,
    pub error_message: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = HelperTotals)]
pub struct Totals {
    pub all: i64,
    pub working: i64,
    pub waiting: i64,
    pub done: i64,
    pub failed: i64,
    pub tokens: i64,
    pub cost_micros: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = RequestHelpers)]
pub struct Helpers {
    /// Of every helper of the request, whatever is asked for.
    pub totals: Totals,
    /// How many fit what is asked for.
    pub found: i64,
    pub helpers: Vec<Helper>,
}

/// The helpers of the request `id` of the person.
pub async fn of(tx: &mut Tx, id: Uuid, q: &Query) -> Result<Helpers, Error> {
    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM runs WHERE id = $1)")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if !known {
        return Err(Error::not_found());
    }
    let totals: Totals = sqlx::query_as(
        "SELECT count(*) AS all,
                count(*) FILTER (WHERE status = 'running') AS working,
                count(*) FILTER (WHERE status IN ('queued', 'paused', 'waiting_user')) AS waiting,
                count(*) FILTER (WHERE status = 'succeeded') AS done,
                count(*) FILTER (WHERE status IN ('failed', 'cancelled')) AS failed,
                coalesce(sum(tokens_in + tokens_out), 0)::bigint AS tokens,
                coalesce(sum(cost_micros), 0)::bigint AS cost_micros
         FROM runs WHERE parent_run_id = $1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    // A closed list: nothing of what is asked is written in the query.
    let order = match q.sort.as_deref() {
        Some("cost") => "h.cost_micros DESC",
        Some("time") => "h.elapsed_ms DESC",
        Some("tokens") => "h.tokens DESC",
        _ => {
            "CASE h.status WHEN 'running' THEN 0 WHEN 'succeeded' THEN 2 WHEN 'failed' THEN 3
             WHEN 'cancelled' THEN 3 ELSE 1 END"
        }
    };
    let statuses = q
        .state
        .map(|s| s.statuses().iter().map(|x| (*x).to_owned()).collect::<Vec<_>>());
    let words =
        q.q.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(200).collect::<String>().to_lowercase());
    let numbered = "WITH h AS (
        SELECT r.id, row_number() OVER (ORDER BY r.created_at, r.id) AS number, r.goal, r.status::text AS status,
               r.cancel_requested, r.model, r.tokens_in + r.tokens_out AS tokens, r.cost_micros,
               (extract(epoch FROM coalesce(r.finished_at, now()) - coalesce(r.started_at, r.created_at)) * 1000)::bigint AS elapsed_ms, r.error_message, r.created_at, r.finished_at
        FROM runs r WHERE r.parent_run_id = $1)";
    let fits = "($2::text[] IS NULL OR h.status = ANY ($2))
           AND ($3::text IS NULL OR strpos(lower(coalesce(h.goal, '')), $3) > 0)";
    let found: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "{numbered} SELECT count(*) FROM h WHERE {fits}"
    )))
    .bind(id)
    .bind(statuses.as_deref())
    .bind(words.as_deref())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    // Their steps are read for the page alone, never for all of them.
    let helpers: Vec<Helper> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{numbered}, page AS (
             SELECT h.*, row_number() OVER (ORDER BY {order}, h.number) AS place
             FROM h WHERE {fits} ORDER BY place LIMIT $4 OFFSET $5)
         SELECT p.*, last.tool, last.doing, coalesce(turn.context_tokens, 0) AS context_tokens,
                (SELECT count(*) FROM run_steps s WHERE s.run_id = p.id AND s.kind = 'tool') AS actions
         FROM page p
         LEFT JOIN LATERAL (
             SELECT s.tool, left(coalesce(s.public_summary, s.title), 300) AS doing FROM run_steps s
             WHERE s.run_id = p.id AND s.kind = 'tool' ORDER BY s.created_at DESC, s.id DESC LIMIT 1) last ON true
         LEFT JOIN LATERAL (
             SELECT s.tokens_in AS context_tokens FROM run_steps s
             WHERE s.run_id = p.id AND s.kind = 'model' ORDER BY s.created_at DESC, s.id DESC LIMIT 1) turn ON true
         ORDER BY p.place"
    )))
    .bind(id)
    .bind(statuses.as_deref())
    .bind(words.as_deref())
    .bind(q.limit.unwrap_or(PAGE).clamp(1, 200))
    .bind(q.offset.unwrap_or(0).max(0))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Helpers {
        totals,
        found,
        helpers,
    })
}

#[cfg(test)]
mod tests {
    use super::goal;

    #[test]
    fn the_goal_is_the_title_else_the_first_line_and_never_too_long() {
        assert_eq!(
            goal(Some(" Compare  prices "), "x").as_deref(),
            Some("Compare prices")
        );
        assert_eq!(
            goal(Some("  "), "\n\n Read the guide\nthen sum it up").as_deref(),
            Some("Read the guide")
        );
        assert_eq!(goal(None, " \n "), None);
        let long = goal(None, &"é".repeat(400)).expect("a goal");
        assert_eq!(long.chars().count(), 160);
        assert!(long.ends_with('…'));
    }
}
