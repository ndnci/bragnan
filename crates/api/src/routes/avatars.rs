//! Avatars of people and icons of workspaces (ADR-0067): a drawn avatar or the initials, a
//! symbol and a colour, or an uploaded picture. Uploaded pictures are checked and re-encoded
//! (`bragnan_files::picture`) and served only to those who may see their person or workspace.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_core::{Error, error::ErrorKind};
use bragnan_files::picture::{self, MAX_UPLOAD_BYTES, Picture};
use bragnan_identity::{
    avatar::{self, StoredPicture},
    profile, workspace,
};
use serde::Deserialize;
use tokio::sync::Semaphore;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::me::{MeDto, with_halt_state},
    state::AppState,
};

/// Pictures decoded at the same time: decoding a large photo takes a CPU and some memory.
static DECODING: Semaphore = Semaphore::const_new(2);

/// Reads an uploaded picture and makes the version that is stored.
async fn upload(body: Body) -> Result<Picture, Error> {
    let raw = axum::body::to_bytes(body, MAX_UPLOAD_BYTES)
        .await
        .map_err(|_| Error::field("picture", "too_large"))?;
    let _permit = DECODING
        .acquire()
        .await
        .map_err(|_| Error::new(ErrorKind::Unavailable, "Try again in a moment."))?;
    tokio::task::spawn_blocking(move || picture::normalize(&raw))
        .await
        .map_err(Error::internal)?
}

/// A stored picture with headers that keep it an image: its own type, never sniffed, nothing
/// runs, and only the app's pages may embed it.
pub(crate) fn serve(p: StoredPicture) -> Result<Response, Error> {
    let content_type = match p.content_type.as_str() {
        "image/png" => "image/png",
        "image/jpeg" => "image/jpeg",
        _ => return Err(Error::not_found()),
    };
    let mut res = Body::from(p.bytes).into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("inline"));
    Ok(res)
}

#[derive(Deserialize, ToSchema)]
pub struct SetAvatarRequest {
    /// One of the drawn avatars (`f1`…`f5`, `m1`…`m5`), or nothing for the initials. A picture
    /// the person had is deleted.
    pub drawn: Option<String>,
}

/// Shows a drawn avatar or the initials of the caller.
#[utoipa::path(put, operation_id = "setAvatar", path = "/api/v1/me/avatar", tag = "profile",
    request_body = SetAvatarRequest,
    responses((status = 200, body = MeDto), (status = 422, body = Problem)))]
pub async fn set_avatar(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SetAvatarRequest>,
) -> ApiResult<Json<MeDto>> {
    avatar::choose(&state.db, ctx.scope(), req.drawn.as_deref()).await?;
    let me = profile::me(&state.db, ctx.scope()).await?;
    Ok(Json(with_halt_state(&state, ctx.scope(), me.into()).await?))
}

/// Shows the caller's own picture: a PNG, JPEG or WebP file of at most 10 MB as the raw body.
/// It is cropped to a square, scaled down and encoded again; SVG is refused.
#[utoipa::path(put, operation_id = "setMyPicture", path = "/api/v1/me/picture", tag = "profile",
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 200, body = MeDto), (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn set_my_picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    body: Body,
) -> ApiResult<Json<MeDto>> {
    let p = upload(body).await?;
    avatar::set_picture(&state.db, ctx.scope(), p.content_type, &p.bytes).await?;
    let me = profile::me(&state.db, ctx.scope()).await?;
    Ok(Json(with_halt_state(&state, ctx.scope(), me.into()).await?))
}

/// The picture of a person: the caller themself, or someone they share a workspace with.
#[utoipa::path(get, operation_id = "getUserPicture", path = "/api/v1/users/{id}/picture", tag = "profile",
    params(("id" = Uuid, Path)),
    responses((status = 200, content_type = "image/jpeg", body = Vec<u8>), (status = 404, body = Problem)))]
pub async fn user_picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(of): Query<PictureOf>,
) -> ApiResult<Response> {
    let seen = avatar::picture(&state.db, ctx.scope(), id).await;
    let picture = match (seen, of.space) {
        (Err(e), Some(space)) if e.kind == ErrorKind::NotFound => {
            avatar::picture_of_found(&state.db, ctx.scope(), space, state.cfg.people_found, id).await?
        }
        (seen, _) => seen?,
    };
    Ok(serve(picture)?)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PictureOf {
    /// A shared space somebody is being invited into: its owners and administrators see the picture of who they may
    /// invite (`findPeople`).
    pub space: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateWorkspaceRequest {
    pub name: String,
}

/// Renames a workspace (its owners and administrators).
#[utoipa::path(patch, operation_id = "updateWorkspace", path = "/api/v1/workspaces/{id}", tag = "workspaces",
    params(("id" = Uuid, Path)), request_body = UpdateWorkspaceRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_workspace(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateWorkspaceRequest>,
) -> ApiResult<StatusCode> {
    workspace::rename(&state.db, ctx.scope(), id, &req.name).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct SetWorkspaceIconRequest {
    /// A symbol from the list (`home`, `briefcase`, `rocket`…), or nothing for the first letter
    /// of the name. A picture the workspace had is deleted.
    pub symbol: Option<String>,
    /// `gray`, `red`, `orange`, `yellow`, `green`, `teal`, `blue`, `indigo`, `violet` or `pink`.
    pub color: Option<String>,
}

/// Shows a symbol or the first letter of a workspace, in a colour (its owners and administrators).
#[utoipa::path(put, operation_id = "setWorkspaceIcon", path = "/api/v1/workspaces/{id}/icon", tag = "workspaces",
    params(("id" = Uuid, Path)), request_body = SetWorkspaceIconRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_workspace_icon(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SetWorkspaceIconRequest>,
) -> ApiResult<StatusCode> {
    workspace::set_icon(
        &state.db,
        ctx.scope(),
        id,
        req.symbol.as_deref(),
        req.color.as_deref(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Shows a picture for a workspace (its owners and administrators): a PNG, JPEG or WebP file of
/// at most 10 MB as the raw body, cropped to a square, scaled down and encoded again.
#[utoipa::path(put, operation_id = "setWorkspacePicture", path = "/api/v1/workspaces/{id}/picture", tag = "workspaces",
    params(("id" = Uuid, Path)), request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn set_workspace_picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    body: Body,
) -> ApiResult<StatusCode> {
    workspace::check_managed(&state.db, ctx.scope(), id).await?;
    let p = upload(body).await?;
    workspace::set_picture(&state.db, ctx.scope(), id, p.content_type, &p.bytes).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The picture of a workspace, for its members.
#[utoipa::path(get, operation_id = "getWorkspacePicture", path = "/api/v1/workspaces/{id}/picture", tag = "workspaces",
    params(("id" = Uuid, Path)),
    responses((status = 200, content_type = "image/jpeg", body = Vec<u8>), (status = 404, body = Problem)))]
pub async fn workspace_picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    Ok(serve(workspace::picture(&state.db, ctx.scope(), id).await?)?)
}
