//! The morning brief of the caller (ADR-0159): when it comes and what it reads. Its pause, its history and
//! "send one now" are those of the automation it is.

use axum::{Json, extract::State, http::StatusCode};
use bragnan_automations::brief::{self, Brief, FEATURE, NewBrief, Said};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::db_err;
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = MyMorningBrief)]
pub struct MineDto {
    /// None until the person sets one up.
    pub brief: Option<Brief>,
    /// What the last one said, kept when the brief is paused.
    pub last: Option<Said>,
}

fn on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::Forbidden,
            "The morning brief is turned off on this instance.",
        ))
    }
}

#[utoipa::path(get, operation_id = "getMorningBrief", path = "/api/v1/me/brief", tag = "automations",
    responses((status = 200, body = MineDto)))]
pub async fn get(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<MineDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let brief = brief::get(&mut tx).await?;
    let last = brief::last(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(MineDto { brief, last }))
}

/// Sets the brief up or changes it; it is on afterwards.
#[utoipa::path(put, operation_id = "setMorningBrief", path = "/api/v1/me/brief", tag = "automations",
    request_body = NewBrief,
    responses((status = 200, body = Brief), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn set(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewBrief>,
) -> ApiResult<Json<Brief>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let b = brief::set(&mut tx, &req, false, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(b))
}

/// Removes the brief and its history.
#[utoipa::path(delete, operation_id = "removeMorningBrief", path = "/api/v1/me/brief", tag = "automations",
    responses((status = 204)))]
pub async fn remove(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    brief::remove(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
