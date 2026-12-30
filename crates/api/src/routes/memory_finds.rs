//! What Bragnan found when it read again what a person wrote during the day (ADR-0256).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::memory_night::{self, FEATURE, How, ONE_KIND};
use bragnan_core::{Error, error::ErrorKind};
use bragnan_db::{db_err, sqlx};
use bragnan_memory::finds::{self, Find};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = MemoryFinds)]
pub struct ListDto {
    /// What waits for an answer first, then what was kept in the last 30 days.
    pub finds: Vec<Find>,
    /// The day is read again at night: the instance allows it, and the person did not turn it off.
    pub on: bool,
    /// A reading asked from here is under way.
    pub looking: bool,
}

#[utoipa::path(get, operation_id = "listMemoryFinds", path = "/api/v1/memory/finds", tag = "memory",
    responses((status = 200, body = ListDto)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ListDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let finds = finds::list(&mut tx).await?;
    let on = state.cfg.features.has(FEATURE) && memory_night::how(&mut tx).await? != How::Off;
    tx.commit().await.map_err(db_err)?;
    let looking: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = $1 AND payload ->> 'user_id' = $2 AND payload ->> 'asked' = 'true'
                          AND status IN ('queued', 'running') AND created_at > now() - interval '10 minutes')",
    )
    .bind(ONE_KIND)
    .bind(ctx.scope().user_id.to_string())
    .fetch_one(state.db.system())
    .await
    .map_err(db_err)?;
    Ok(Json(ListDto {
        finds,
        on,
        looking,
    }))
}

/// Reads now what was written since the last time: once a minute at most.
#[utoipa::path(post, operation_id = "readDayAgain", path = "/api/v1/memory/finds", tag = "memory",
    responses((status = 202), (status = 403, body = Problem)))]
pub async fn look(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    if !state.cfg.features.has(FEATURE) || memory_night::how(&mut tx).await? == How::Off {
        return Err(Error::new(ErrorKind::Forbidden, "reading the day again is turned off").into());
    }
    let minute = OffsetDateTime::now_utc().unix_timestamp() / 60;
    memory_night::request(&mut tx, ctx.scope(), &format!("asked:{minute}"), true).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AnswerMemoryFind)]
pub struct AnswerRequest {
    pub accept: bool,
    /// What is remembered, as the person changed it.
    pub content: Option<String>,
}

#[utoipa::path(post, operation_id = "answerMemoryFind", path = "/api/v1/memory/finds/{id}", tag = "memory",
    params(("id" = Uuid, Path)), request_body = AnswerRequest,
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn answer(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<AnswerRequest>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    if req.accept {
        finds::accept(&mut tx, ctx.scope(), id, req.content.as_deref()).await?;
    } else {
        finds::refuse(&mut tx, id).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes back what was kept.
#[utoipa::path(post, operation_id = "undoMemoryFind", path = "/api/v1/memory/finds/{id}/undo", tag = "memory",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn undo(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    finds::undo(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
