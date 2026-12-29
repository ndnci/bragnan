//! What a person's corrections teach besides the topics (ADR-0134): what was learned, line by line, and
//! what is proposed to them once.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use bragnan_agent::habits::{self, Habit, Proposal, ProposalKind};
use bragnan_agent::limits::{self, LimitAdvice};
use bragnan_agent::proposals::{self, Thing};
use bragnan_agent::tools::ToolDef;
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{db_err, sqlx};
use bragnan_notify::text;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct Habits {
    /// What was learned, the latest first.
    pub learned: Vec<Habit>,
    /// What they could decide once instead of each time.
    pub proposals: Vec<Proposal>,
}

/// The tools there are for this person, with those of their apps.
async fn tools(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<BTreeMap<String, ToolDef>, Error> {
    let apps = bragnan_agent::tools::apps::tool_defs(&state.db, ctx.scope()).await?;
    Ok(state
        .tools
        .defs()
        .cloned()
        .chain(apps)
        .map(|d| (d.name.to_owned(), d))
        .collect())
}

/// Better limits, unless whoever runs the server keeps them.
async fn better_limits(state: &AppState, tx: &mut bragnan_db::Tx) -> Result<Vec<Proposal>, Error> {
    let mut found = limits::proposals(tx, &state.cfg.requests).await?;
    found.retain(|p| {
        p.limit
            .as_ref()
            .and_then(|l| bragnan_settings::catalog::unit(&l.unit))
            .is_some_and(|unit| state.environment.editable(unit).is_ok())
    });
    Ok(found)
}

#[utoipa::path(get, operation_id = "listHabits", path = "/api/v1/habits", tag = "agent",
    responses((status = 200, body = Habits), (status = 401, body = Problem)))]
/// What the files, tasks and drafts they correct taught, and what is proposed to them.
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Habits>> {
    let tools = tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let learned = habits::list(&mut tx).await?;
    let mut proposals = habits::proposals(&mut tx, &tools).await?;
    proposals.extend(better_limits(&state, &mut tx).await?);
    tx.commit().await.map_err(db_err)?;
    Ok(Json(Habits { learned, proposals }))
}

#[utoipa::path(delete, operation_id = "forgetHabit", path = "/api/v1/habits/{id}", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 401, body = Problem), (status = 404, body = Problem)))]
/// Forgets one: the file, the task or the email stays as it is.
pub async fn forget(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    if habits::forget(&mut tx, Some(id)).await? == 0 {
        return Err(Error::not_found().into());
    }
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, operation_id = "forgetHabits", path = "/api/v1/habits", tag = "agent",
    responses((status = 204), (status = 401, body = Problem)))]
/// Forgets all of them.
pub async fn forget_all(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    habits::forget(&mut tx, None).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct AnswerProposal {
    pub kind: ProposalKind,
    pub key: String,
    /// `false`: it goes on as before, and is never proposed again.
    pub accept: bool,
    /// For a limit, by field: other values than those proposed.
    #[serde(default)]
    pub values: BTreeMap<String, u32>,
}

/// Accepting better limits saves the setting, with the checks of its screen, or sends it to the
/// administrators when the person's role does not cover it.
async fn raise(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    advice: &LimitAdvice,
    times: i64,
    values: &BTreeMap<String, u32>,
) -> Result<(), Error> {
    let unit = bragnan_settings::catalog::unit(&advice.unit).ok_or_else(Error::not_found)?;
    let wanted = limits::wanted(advice, values)?;
    if ctx.can(unit.capability()) {
        let stored = super::instance_settings::stored(state).await?;
        let typed = proposals::filled(&state.environment, unit, &stored, &wanted);
        super::instance_settings::save(state, ctx, unit, &typed, None).await?;
        return Ok(());
    }
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(ctx.user_id)
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)?;
    let note = text::fill(
        text::texts(&locale).limit_ask_note,
        &[("count", &times.to_string())],
    );
    let thing = Thing::Instance(unit);
    // None: they asked for it already, and wait for the answer.
    let made = proposals::propose(
        &state.db,
        ctx.scope(),
        Some(advice.run_id),
        thing,
        &wanted,
        &note,
        false,
    )
    .await?;
    if let Some(id) = made {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let p = proposals::get(&mut tx, id).await?.ok_or_else(Error::not_found)?;
        tx.commit().await.map_err(db_err)?;
        proposals::ask(&state.db, ctx.scope(), &p).await?;
    }
    Ok(())
}

#[utoipa::path(post, operation_id = "answerHabitProposal", path = "/api/v1/habits/proposals", tag = "agent",
    request_body = AnswerProposal,
    responses((status = 204), (status = 401, body = Problem), (status = 404, body = Problem),
              (status = 422, body = Problem)))]
/// Yes or no to what is proposed: a tool that stops asking, messages that stay in the app, better limits.
pub async fn answer(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<AnswerProposal>,
) -> ApiResult<StatusCode> {
    if req.kind == ProposalKind::Limit {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let found = better_limits(&state, &mut tx).await?;
        tx.commit().await.map_err(db_err)?;
        let Some(p) = found.into_iter().find(|p| p.key == req.key) else {
            return Err(Error::new(ErrorKind::NotFound, "This is not proposed any more.").into());
        };
        if let (true, Some(advice)) = (req.accept, &p.limit) {
            raise(&state, &ctx, advice, p.times, &req.values).await?;
        }
        let mut tx = state.db.scoped(ctx.scope()).await?;
        limits::answered(&mut tx, ctx.scope(), &req.key, req.accept).await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(StatusCode::NO_CONTENT);
    }
    let tools = tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    habits::answer(&mut tx, ctx.scope(), &tools, req.kind, &req.key, req.accept).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
