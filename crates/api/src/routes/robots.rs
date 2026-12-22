//! Robots that learn in a simulation (ADR-0114, level 3): how each one learns, what it is worth and one of its
//! tries. The worker does the work; the screen asks again while something is going on.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::robots::{self, New, Robot};
use bragnan_agent::training::Missing;
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_core::error::ErrorKind;
use bragnan_db::db_err;
use bragnan_identity::session::AuthContext;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct Robots {
    /// What keeps a robot from learning here now.
    pub missing: Option<Missing>,
    /// Latest first.
    pub robots: Vec<Robot>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RenameRobot)]
pub struct Rename {
    pub name: String,
}

async fn missing(state: &AppState, ctx: &AuthContext) -> Result<Option<Missing>, Error> {
    let on = super::sandbox::features_on(state, ctx.scope()).await?;
    Ok(robots::kit(&state.db, on.workshop).await?.err())
}

#[utoipa::path(get, operation_id = "listRobots", path = "/api/v1/robots", tag = "agent",
    responses((status = 200, body = Robots)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Robots>> {
    let missing = missing(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let robots = robots::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(Robots { missing, robots }))
}

/// Has a robot learn. The answer comes at once: `status` says when it is finished.
#[utoipa::path(post, operation_id = "startRobot", path = "/api/v1/robots", tag = "agent", request_body = New,
    responses((status = 202, body = Robot), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn start(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<New>,
) -> ApiResult<(StatusCode, Json<Robot>)> {
    // It runs programs of the workshop: the same role, and what it needs must be there.
    if !ctx.can(Capability::Workshop) {
        return Err(Error::forbidden().into());
    }
    if missing(&state, &ctx).await?.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "A robot needs the workshop and its simulation kit to learn.",
        )
        .into());
    }
    let r = robots::start(&state.db, ctx.scope(), &req).await?;
    Ok((StatusCode::ACCEPTED, Json(r)))
}

#[utoipa::path(get, operation_id = "getRobot", path = "/api/v1/robots/{id}", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Robot), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Robot>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = robots::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(r))
}

#[utoipa::path(patch, operation_id = "renameRobot", path = "/api/v1/robots/{id}", tag = "agent",
    params(("id" = Uuid, Path)), request_body = Rename,
    responses((status = 200, body = Robot), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn rename(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Rename>,
) -> ApiResult<Json<Robot>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = robots::rename(&mut tx, id, &req.name).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(r))
}

/// Deletes it with its report. What it left in Files stays there.
#[utoipa::path(delete, operation_id = "deleteRobot", path = "/api/v1/robots/{id}", tag = "agent",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    robots::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "stopRobot", path = "/api/v1/robots/{id}/stop", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Robot), (status = 404, body = Problem)))]
pub async fn stop(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Robot>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = robots::stop(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(r))
}
