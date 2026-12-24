//! What a person's corrections teach besides the topics (ADR-0134): what was learned, line by line, and
//! what is proposed to them once.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use bragnan_agent::habits::{self, Habit, Proposal, ProposalKind};
use bragnan_agent::tools::ToolDef;
use bragnan_core::Error;
use bragnan_db::db_err;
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

#[utoipa::path(get, operation_id = "listHabits", path = "/api/v1/habits", tag = "agent",
    responses((status = 200, body = Habits), (status = 401, body = Problem)))]
/// What the files, tasks and drafts they correct taught, and what is proposed to them.
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Habits>> {
    let tools = tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let learned = habits::list(&mut tx).await?;
    let proposals = habits::proposals(&mut tx, &tools).await?;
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
}

#[utoipa::path(post, operation_id = "answerHabitProposal", path = "/api/v1/habits/proposals", tag = "agent",
    request_body = AnswerProposal,
    responses((status = 204), (status = 401, body = Problem), (status = 404, body = Problem)))]
/// Yes or no to what is proposed: a tool that stops asking, messages that stay in the app.
pub async fn answer(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<AnswerProposal>,
) -> ApiResult<StatusCode> {
    let tools = tools(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    habits::answer(&mut tx, ctx.scope(), &tools, req.kind, &req.key, req.accept).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
