//! Goals the assistant keeps at (ADR-0193): given, followed, paused, resumed, given up. The caller only ever sees
//! their own.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::goals::{self, FEATURE, Goal, NewGoal};
use bragnan_core::Error;
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Begins the turn that was just asked for, rather than at the next pass. A failure costs a minute, nothing else.
async fn begin(state: &AppState) {
    if let Err(e) = goals::start(&state.db, OffsetDateTime::now_utc()).await {
        tracing::warn!(error = %e.message, "a goal could not be begun at once");
    }
}

async fn read(state: &AppState, scope: bragnan_db::Scope, id: Uuid) -> Result<Goal, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let goal = goals::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(goal)
}

#[derive(Serialize, ToSchema)]
#[schema(as = Goals)]
pub struct GoalsDto {
    /// Those that are not over first, then the latest ones.
    pub goals: Vec<Goal>,
    /// Off: those there were stay, and none goes on.
    pub on: bool,
}

#[utoipa::path(get, operation_id = "listGoals", path = "/api/v1/goals", tag = "goals",
    responses((status = 200, body = GoalsDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<GoalsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let goals = goals::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(GoalsDto {
        goals,
        on: state.cfg.features.has(FEATURE),
    }))
}

/// Gives the assistant a goal: its first turn begins at once, in a conversation of its own.
#[utoipa::path(post, operation_id = "createGoal", path = "/api/v1/goals", tag = "goals", request_body = NewGoal,
    responses((status = 201, body = Goal), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(new): Json<NewGoal>,
) -> ApiResult<(StatusCode, Json<Goal>)> {
    let scope = ctx.scope();
    let on = state.cfg.features.has(FEATURE);
    let mut tx = state.db.scoped(scope).await?;
    let id = goals::create(&mut tx, scope, new, None, on).await?;
    tx.commit().await.map_err(db_err)?;
    begin(&state).await;
    Ok((StatusCode::CREATED, Json(read(&state, scope, id).await?)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = GoalAction)]
pub enum Action {
    /// It goes no further for now; the turn under way ends.
    Pause,
    /// It goes on, with ten more turns when they are used up.
    Resume,
    /// It is given up, and what it was doing stops.
    Stop,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = GoalChange)]
pub struct Change {
    #[serde(default)]
    pub action: Option<Action>,
    /// How many turns it may take at most, those already used included.
    #[serde(default)]
    pub turns: Option<i16>,
}

#[utoipa::path(patch, operation_id = "changeGoal", path = "/api/v1/goals/{id}", tag = "goals",
    params(("id" = Uuid, Path)), request_body = Change,
    responses((status = 200, body = Goal), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn change(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Change>,
) -> ApiResult<Json<Goal>> {
    let scope = ctx.scope();
    let on = state.cfg.features.has(FEATURE);
    let mut tx = state.db.scoped(scope).await?;
    if let Some(turns) = req.turns {
        goals::allow(&mut tx, id, turns).await?;
    }
    match req.action {
        Some(Action::Pause) => drop(goals::pause(&mut tx, id).await?),
        Some(Action::Resume) => drop(goals::resume(&mut tx, id, on).await?),
        Some(Action::Stop) | None => {}
    }
    tx.commit().await.map_err(db_err)?;
    match req.action {
        Some(Action::Resume) => begin(&state).await,
        Some(Action::Stop) => drop(goals::stop(&state.db, scope, id).await?),
        _ => {}
    }
    Ok(Json(read(&state, scope, id).await?))
}

/// Forgets a goal that is over; what was done stays in its conversation.
#[utoipa::path(delete, operation_id = "deleteGoal", path = "/api/v1/goals/{id}", tag = "goals",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    goals::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
