//! What Bragnan proposes to put together or to forget in a person's memory (ADR-0191).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::memory_tidy::{self, FEATURE, How, ONE_KIND};
use bragnan_core::{Error, error::ErrorKind};
use bragnan_db::{db_err, sqlx};
use bragnan_memory::tidy::{self, Tidy};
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
#[schema(as = MemoryTidying)]
pub struct ListDto {
    /// What waits for an answer first, then what was put together in the last 30 days.
    pub proposals: Vec<Tidy>,
    /// The memory can be looked over: the instance allows it, and the person did not turn it off.
    pub on: bool,
    /// A look asked from here is under way.
    pub looking: bool,
}

#[utoipa::path(get, operation_id = "listMemoryTidying", path = "/api/v1/memory/tidy", tag = "memory",
    responses((status = 200, body = ListDto)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ListDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let proposals = tidy::list(&mut tx).await?;
    let on = state.cfg.features.has(FEATURE) && memory_tidy::how(&mut tx).await? != How::Off;
    tx.commit().await.map_err(db_err)?;
    let looking: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = $1 AND payload ->> 'user_id' = $2
                          AND status IN ('queued', 'running') AND created_at > now() - interval '10 minutes')",
    )
    .bind(ONE_KIND)
    .bind(ctx.scope().user_id.to_string())
    .fetch_one(state.db.system())
    .await
    .map_err(db_err)?;
    Ok(Json(ListDto {
        proposals,
        on,
        looking,
    }))
}

/// Looks over the memory now: once a minute at most.
#[utoipa::path(post, operation_id = "lookOverMemory", path = "/api/v1/memory/tidy", tag = "memory",
    responses((status = 202), (status = 403, body = Problem)))]
pub async fn look(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    if !state.cfg.features.has(FEATURE) || memory_tidy::how(&mut tx).await? == How::Off {
        return Err(Error::new(ErrorKind::Forbidden, "looking over the memory is turned off").into());
    }
    let minute = OffsetDateTime::now_utc().unix_timestamp() / 60;
    memory_tidy::request(&mut tx, ctx.scope(), &format!("asked:{minute}")).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AnswerMemoryTidying)]
pub struct AnswerRequest {
    pub accept: bool,
    /// The text of the memory that stays, as the person changed it.
    pub content: Option<String>,
}

#[utoipa::path(post, operation_id = "answerMemoryTidying", path = "/api/v1/memory/tidy/{id}", tag = "memory",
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
        tidy::accept(&mut tx, ctx.scope(), id, req.content.as_deref(), false).await?;
    } else {
        tidy::refuse(&mut tx, id).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes apart what was put together.
#[utoipa::path(post, operation_id = "undoMemoryTidying", path = "/api/v1/memory/tidy/{id}/undo", tag = "memory",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn undo(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    tidy::undo(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
