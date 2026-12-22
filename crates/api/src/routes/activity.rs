//! Activity (Mission Control): the caller's runs with their steps and helper runs (W-007).

use axum::{
    Json,
    extract::{Path, Query, State},
};
use bragnan_agent::activity::{self, Graph, RunSummary};
use bragnan_agent::helpers::{self, Helpers};
use bragnan_db::db_err;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[utoipa::path(get, operation_id = "listActivity", path = "/api/v1/activity/runs", tag = "runs",
    params(activity::Query), responses((status = 200, body = [RunSummary])))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<activity::Query>,
) -> ApiResult<Json<Vec<RunSummary>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let runs = activity::list(&mut tx, &q).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(runs))
}

/// A run with its steps and the helper runs it delegated to.
#[utoipa::path(get, operation_id = "getActivityGraph", path = "/api/v1/activity/runs/{id}", tag = "runs",
    params(("id" = Uuid, Path)), responses((status = 200, body = Graph), (status = 404, body = Problem)))]
pub async fn graph(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Graph>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let g = activity::graph(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(g))
}

/// The helpers of a request: what each was asked, what it does now, and what it used. One of them is
/// stopped like a request (`cancelRun`); the request goes on without it.
#[utoipa::path(get, operation_id = "listHelpers", path = "/api/v1/runs/{id}/helpers", tag = "runs",
    params(("id" = Uuid, Path), helpers::Query),
    responses((status = 200, body = Helpers), (status = 404, body = Problem)))]
pub async fn helpers(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<helpers::Query>,
) -> ApiResult<Json<Helpers>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = helpers::of(&mut tx, id, &q).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(found))
}
