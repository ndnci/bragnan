//! The calls the assistant joins for a person (ADR-0222): where it is, making it leave, and what became of the others. A call
//! is asked for in a conversation, where the person approves it. The caller only ever sees their own.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::meetings::{self, AttendedCall, FEATURE};
use bragnan_db::db_err;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = AttendedCalls)]
pub struct AttendedCallsDto {
    /// The newest first.
    pub calls: Vec<AttendedCall>,
    /// Off: those there were stay, and no other is joined.
    pub on: bool,
}

#[utoipa::path(get, operation_id = "listAttendedCalls", path = "/api/v1/attended-calls", tag = "calls",
    responses((status = 200, body = AttendedCallsDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<AttendedCallsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let calls = meetings::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(AttendedCallsDto {
        calls,
        on: state.cfg.features.has(FEATURE),
    }))
}

/// The assistant leaves within half a minute; what was said until then is kept.
#[utoipa::path(post, operation_id = "leaveAttendedCall", path = "/api/v1/attended-calls/{id}/leave", tag = "calls",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = AttendedCall), (status = 404, body = Problem)))]
pub async fn leave(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AttendedCall>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let call = meetings::leave(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(call))
}

/// Puts the words of a call in Files once more, when there was no room for them.
#[utoipa::path(post, operation_id = "keepAttendedCall", path = "/api/v1/attended-calls/{id}/keep", tag = "calls",
    params(("id" = Uuid, Path)),
    responses((status = 202), (status = 404, body = Problem)))]
pub async fn keep(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    meetings::write_again(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::ACCEPTED)
}

/// Takes a call that is over out of the list. The file of its words and its notes stay.
#[utoipa::path(delete, operation_id = "forgetAttendedCall", path = "/api/v1/attended-calls/{id}", tag = "calls",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn forget(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    meetings::forget(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
