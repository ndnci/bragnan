//! Notes that name each other, and comments beside files (ADR-0218).

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_core::Error;
use bragnan_db::db_err;
use bragnan_files::{
    comments::{self, Comment, New, Patch},
    notes::{self, Around, FEATURE, Ref},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Off: nothing is shown nor written; what is there stays.
fn on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        bragnan_core::ErrorKind::Forbidden,
        "Linked notes and comments are turned off on this instance.",
    ))
}

/// The names a Markdown file writes between double brackets, and the files that name this one.
#[utoipa::path(get, operation_id = "getNoteLinks", path = "/api/v1/files/{id}/notes", tag = "files",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Around), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn around(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Around>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let out = notes::around(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(out))
}

#[derive(Deserialize, IntoParams)]
pub struct FollowQuery {
    /// What is written between the brackets.
    pub name: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = NoteTarget)]
pub struct TargetDto {
    /// `null` when no file of the space has this name.
    pub file: Option<Ref>,
}

/// Where a name written in this file leads.
#[utoipa::path(get, operation_id = "followNoteLink", path = "/api/v1/files/{id}/notes/follow", tag = "files",
    params(("id" = Uuid, Path), FollowQuery),
    responses((status = 200, body = TargetDto), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn follow(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<FollowQuery>,
) -> ApiResult<Json<TargetDto>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let file = notes::follow(&mut tx, id, &q.name).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(TargetDto { file }))
}

#[utoipa::path(get, operation_id = "listFileComments", path = "/api/v1/files/{id}/comments", tag = "files",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = [Comment], description = "The first written first, answers included"),
        (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn comments(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<Comment>>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let out = comments::list(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(out))
}

/// Writes a comment on a file, or an answer to one.
#[utoipa::path(post, operation_id = "createFileComment", path = "/api/v1/files/{id}/comments", tag = "files",
    params(("id" = Uuid, Path)), request_body = New,
    responses((status = 201, body = Comment), (status = 403, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem)))]
pub async fn comment(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(new): Json<New>,
) -> ApiResult<(StatusCode, Json<Comment>)> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let out = comments::add(&mut tx, id, &new, false).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// Changes one's own comment, or says that one is settled.
#[utoipa::path(patch, operation_id = "updateFileComment", path = "/api/v1/files/comments/{id}", tag = "files",
    params(("id" = Uuid, Path)), request_body = Patch,
    responses((status = 200, body = Comment), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn change(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(patch): Json<Patch>,
) -> ApiResult<Json<Comment>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let out = comments::update(&mut tx, id, &patch).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(out))
}

/// Deletes one's own comment, with the answers under it. Possible when the feature is off too.
#[utoipa::path(delete, operation_id = "deleteFileComment", path = "/api/v1/files/comments/{id}", tag = "files",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    comments::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
