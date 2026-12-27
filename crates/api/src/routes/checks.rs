//! The checks people write themselves (ADR-0212): a few lines of JavaScript that run before or after an action of the
//! assistant. One of the instance is for everyone, and only those who set the instance up write it.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::own_checks::{self as checks, FEATURE, OwnCheck, Trial, Tried, Written};
use bragnan_core::access::Capability;
use bragnan_core::{Error, ErrorKind};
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
#[schema(as = OwnCheckList)]
pub struct ListDto {
    /// Whether they run on this instance.
    pub on: bool,
    /// The caller's own first, then those of the instance, without their program for those who may not change them.
    pub checks: Vec<OwnCheck>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = OwnCheckEnabled)]
pub struct EnabledDto {
    pub enabled: bool,
}

/// A program runs to be read or tried: only where the instance lets them, and not without end.
fn may_run(state: &AppState, ctx: &AuthContext) -> Result<(), Error> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Your own checks are off on this instance.",
        ));
    }
    if !state.app_call_limiter.check(&format!("{}:checks", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many tries. Wait a minute.",
        ));
    }
    Ok(())
}

#[utoipa::path(get, operation_id = "listOwnChecks", path = "/api/v1/checks", tag = "checks",
    responses((status = 200, body = ListDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ListDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let checks = checks::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(ListDto {
        on: state.cfg.features.has(FEATURE),
        checks,
    }))
}

/// Its program is started once, to see which of its two functions it has.
#[utoipa::path(post, operation_id = "addOwnCheck", path = "/api/v1/checks", tag = "checks",
    request_body = Written,
    responses((status = 201, body = OwnCheck), (status = 403, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(new): Json<Written>,
) -> ApiResult<(StatusCode, Json<OwnCheck>)> {
    if new.instance && !ctx.can(Capability::Features) {
        return Err(Error::forbidden().into());
    }
    may_run(&state, &ctx)?;
    let runtime = state.app_runtime()?;
    let made = checks::create(&state.db, ctx.scope(), &runtime, new).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// `instance` is not looked at: whose it is stays.
#[utoipa::path(put, operation_id = "changeOwnCheck", path = "/api/v1/checks/{id}", tag = "checks",
    params(("id" = Uuid, Path)), request_body = Written,
    responses((status = 200, body = OwnCheck), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn change(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(new): Json<Written>,
) -> ApiResult<Json<OwnCheck>> {
    may_run(&state, &ctx)?;
    let runtime = state.app_runtime()?;
    Ok(Json(
        checks::update(&state.db, ctx.scope(), &runtime, id, new).await?,
    ))
}

#[utoipa::path(put, operation_id = "enableOwnCheck", path = "/api/v1/checks/{id}/enabled", tag = "checks",
    params(("id" = Uuid, Path)), request_body = EnabledDto,
    responses((status = 200, body = OwnCheck), (status = 404, body = Problem)))]
pub async fn enable(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<EnabledDto>,
) -> ApiResult<Json<OwnCheck>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let now = checks::set_enabled(&mut tx, ctx.scope(), id, body.enabled).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(now))
}

#[utoipa::path(delete, operation_id = "deleteOwnCheck", path = "/api/v1/checks/{id}", tag = "checks",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    checks::remove(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Runs a program on an action that is only imagined: nothing is done, and nothing is kept.
#[utoipa::path(post, operation_id = "tryOwnCheck", path = "/api/v1/checks/try", tag = "checks",
    request_body = Trial,
    responses((status = 200, body = Tried), (status = 409, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn attempt(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(trial): Json<Trial>,
) -> ApiResult<Json<Tried>> {
    may_run(&state, &ctx)?;
    let runtime = state.app_runtime()?;
    let tool = state.tools.get(&trial.tool).cloned();
    let def = tool.as_ref().map(|t| t.def());
    Ok(Json(
        checks::attempt(&state.db, ctx.scope(), &runtime, def, trial).await?,
    ))
}
