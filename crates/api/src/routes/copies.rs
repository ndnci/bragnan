//! What connected services hold, copied into tables (ADR-0243): where each copy is, and stopping it or letting it go on. The
//! assistant starts them.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use bragnan_agent::copying::{self, Copy};
use bragnan_core::error::{Error, ErrorKind};
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::runs::CreatedRun;
use crate::auth::Authed;
use crate::error::{ApiResult, Problem};
use crate::state::AppState;

/// Characters of what the person asks.
const ASKED: usize = 4_000;

/// The caller's copies, the newest first.
#[utoipa::path(get, operation_id = "listDataCopies", path = "/api/v1/copies", tag = "copies",
    responses((status = 200, body = Vec<Copy>)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Copy>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = copying::list(&mut tx).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(all))
}

/// Stops a copy: what is copied stays, and it can go on later.
#[utoipa::path(post, operation_id = "stopDataCopy", path = "/api/v1/copies/{id}/stop", tag = "copies",
    params(("id" = Uuid, Path)), responses((status = 200, body = Copy), (status = 404, body = Problem)))]
pub async fn stop(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Copy>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let copy = copying::stop(&mut tx, id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(copy))
}

/// Does not show a copy any more that is done or stopped. What it copied stays.
#[utoipa::path(delete, operation_id = "forgetDataCopy", path = "/api/v1/copies/{id}", tag = "copies",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn forget(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    copying::forget(&mut tx, id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Goes on with a copy from its last row, now: one that is stuck, that was stopped, or that waits.
#[utoipa::path(post, operation_id = "resumeDataCopy", path = "/api/v1/copies/{id}/resume", tag = "copies",
    params(("id" = Uuid, Path)), responses((status = 200, body = Copy), (status = 404, body = Problem)))]
pub async fn resume(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Copy>> {
    Ok(Json(copying::go_on(&state.db, ctx.scope(), id).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AskDataCopy)]
pub struct AskRequest {
    /// What the person asks, in their language.
    pub text: String,
}

/// Asks the assistant to look at a copy that is stuck, in the conversation that started it.
#[utoipa::path(post, operation_id = "askDataCopy", path = "/api/v1/copies/{id}/ask", tag = "copies",
    params(("id" = Uuid, Path)), request_body = AskRequest,
    responses((status = 201, body = CreatedRun), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem)))]
pub async fn ask(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<AskRequest>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    if req.text.trim().is_empty() || req.text.chars().count() > ASKED {
        return Err(Error::field("text", "invalid").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let copy = copying::one(&mut tx, id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    if copy.status != "stuck" {
        return Err(Error::new(ErrorKind::Conflict, "This copy is not stuck.").into());
    }
    let (run, message) = bragnan_agent::runs::start(
        &state.db,
        ctx.scope(),
        bragnan_agent::runs::StartRun {
            text: req.text,
            conversation_id: copy.conversation_id,
            new_topic: copy.conversation_id.is_none(),
            ..bragnan_agent::runs::StartRun::default()
        },
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedRun {
            run: run.into(),
            message: message.into(),
        }),
    ))
}
