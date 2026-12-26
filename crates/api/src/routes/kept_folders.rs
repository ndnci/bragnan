//! Folders of the person's drives kept in their memory (ADR-0190).

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::kept_folders::{self, FEATURE, Folder, New};
use bragnan_core::{Error, error::ErrorKind};
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = MemoryFolders)]
pub struct ListDto {
    pub folders: Vec<Folder>,
    /// Off: what is there stays, and nothing is looked at.
    pub on: bool,
}

#[utoipa::path(get, operation_id = "listMemoryFolders", path = "/api/v1/memory/folders", tag = "memory",
    responses((status = 200, body = ListDto)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ListDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let folders = kept_folders::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(ListDto {
        folders,
        on: state.cfg.features.has(FEATURE),
    }))
}

fn offered(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        "keeping folders in the memory is turned off on this instance",
    ))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AddMemoryFolder)]
pub struct AddRequest {
    pub drive_id: Uuid,
    /// As the drive names it; empty for the whole drive.
    #[serde(default)]
    pub folder: String,
    /// The topic its documents are filed under.
    pub context_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "addMemoryFolder", path = "/api/v1/memory/folders", tag = "memory",
    request_body = AddRequest,
    responses((status = 201, body = Folder), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<AddRequest>,
) -> ApiResult<(StatusCode, Json<Folder>)> {
    offered(&state)?;
    if req.folder.chars().count() > 2000 {
        return Err(Error::field("folder", "too_long").into());
    }
    let new = New {
        drive_id: req.drive_id,
        folder: &req.folder,
        context_id: req.context_id,
    };
    let folder = kept_folders::add(&state.db, &state.drives, ctx.scope(), new).await?;
    Ok((StatusCode::CREATED, Json(folder)))
}

/// Looks at a folder now, also one that failed too many times.
#[utoipa::path(post, operation_id = "checkMemoryFolder", path = "/api/v1/memory/folders/{id}/check", tag = "memory",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Folder), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn check(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Folder>> {
    offered(&state)?;
    Ok(Json(kept_folders::check(&state.db, ctx.scope(), id).await?))
}

#[derive(Deserialize, IntoParams)]
pub struct RemoveQuery {
    /// What came from the folder leaves the memory too. Otherwise it stays, and is no longer kept up to date.
    #[serde(default)]
    pub forget: bool,
}

#[utoipa::path(delete, operation_id = "removeMemoryFolder", path = "/api/v1/memory/folders/{id}", tag = "memory",
    params(("id" = Uuid, Path), RemoveQuery),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<RemoveQuery>,
) -> ApiResult<StatusCode> {
    kept_folders::remove(&state.db, ctx.scope(), id, q.forget).await?;
    Ok(StatusCode::NO_CONTENT)
}
