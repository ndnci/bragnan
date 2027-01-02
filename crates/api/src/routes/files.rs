//! Files (S-001..S-005): folders, uploads and versions, the trash, favorites and tags, downloads,
//! signed URLs, share links, storage usage, sorting rules, and the administrators' storage
//! backends and migrations.
//!
//! - Uploads are the raw request body, streamed to a private staging file (size-limited and
//!   hashed) before they reach the store.
//! - Downloads are streamed. Types a browser could execute (HTML, SVG, scripts…) are always sent
//!   as attachments; quarantined files are never sent.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_core::{Error, error::ErrorKind};
use bragnan_db::{AuditEntry, Scope, db_err};
use bragnan_files::{
    self as files, Download, File, Folder, Limits, Listing, Patch, Upload, Usage, Version,
    arrange::{self, Arrange, Arranged},
    backends::{self, Backend, NewS3},
    links::{self, Created, Link, NewLink, UrlSigner},
    migrate::{self, Migration, Preview as MigrationPreview, Request as MigrationRequest},
    names,
    organize::{
        self, Action as OrganizeAction, ActionQuery, Preview as RulePreview, Rule, RuleInput, Run as RuleRun,
    },
    places::{self, Gone, Places, Uses},
    sniff,
    taken::Memories,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

fn limits(state: &AppState) -> Limits {
    Limits {
        default_quota: state.cfg.files.default_quota_bytes,
        scanning: state.cfg.files.clamav_addr.is_some(),
    }
}

pub(crate) async fn audit(
    tx: &mut bragnan_db::Tx,
    scope: Scope,
    action: &str,
    target: &str,
    id: Uuid,
) -> Result<(), Error> {
    bragnan_db::audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some(target),
            target_id: Some(id.to_string()),
            ..AuditEntry::new(action, "success")
        },
    )
    .await
}

// ── Listing and metadata ────────────────────────────────────────────────────

#[utoipa::path(get, operation_id = "listFiles", path = "/api/v1/files", tag = "files",
    params(files::Query), responses((status = 200, body = Listing), (status = 404, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<files::Query>,
) -> ApiResult<Json<Listing>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let l = files::list(&mut tx, &q).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(l))
}

#[utoipa::path(get, operation_id = "getStorageUsage", path = "/api/v1/files/usage", tag = "files",
    responses((status = 200, body = Usage)))]
pub async fn usage(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Usage>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let u = files::usage(&mut tx, state.cfg.files.default_quota_bytes).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(u))
}

#[utoipa::path(get, operation_id = "getFile", path = "/api/v1/files/{id}", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = File), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<File>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

#[utoipa::path(patch, operation_id = "updateFile", path = "/api/v1/files/{id}", tag = "files",
    params(("id" = Uuid, Path)), request_body = Patch,
    responses((status = 200, body = File), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(p): Json<Patch>,
) -> ApiResult<Json<File>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let before = files::get(&mut tx, id).await?;
    let f = files::update(&mut tx, id, &p).await?;
    bragnan_agent::habits::file_moved(&mut tx, ctx.scope(), &before, &f).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

#[derive(Deserialize, ToSchema)]
pub struct FavoriteRequest {
    pub favorite: bool,
}

#[utoipa::path(put, operation_id = "setFileFavorite", path = "/api/v1/files/{id}/favorite", tag = "files",
    params(("id" = Uuid, Path)), request_body = FavoriteRequest, responses((status = 200, body = File)))]
pub async fn set_favorite(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<FavoriteRequest>,
) -> ApiResult<Json<File>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::set_favorite(&mut tx, id, req.favorite).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

/// Moves a file to the trash.
#[utoipa::path(delete, operation_id = "trashFile", path = "/api/v1/files/{id}", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = File), (status = 403, body = Problem)))]
pub async fn trash(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<File>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::trash(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

#[utoipa::path(post, operation_id = "restoreFile", path = "/api/v1/files/{id}/restore", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = File)))]
pub async fn restore(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<File>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::restore(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

/// Deletes a trashed file and all its versions for good.
#[utoipa::path(delete, operation_id = "deleteFileForever", path = "/api/v1/files/{id}/forever", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
pub async fn delete_forever(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    files::delete_forever(&mut tx, id).await?;
    audit(&mut tx, ctx.scope(), "file.delete", "file", id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct WorkspaceParam {
    pub workspace_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct EmptiedTrash {
    pub files: u64,
}

#[utoipa::path(post, operation_id = "emptyTrash", path = "/api/v1/files/trash/empty", tag = "files",
    params(WorkspaceParam), responses((status = 200, body = EmptiedTrash)))]
pub async fn empty_trash(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<WorkspaceParam>,
) -> ApiResult<Json<EmptiedTrash>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let n = files::empty_trash(&mut tx, q.workspace_id).await?;
    audit(
        &mut tx,
        ctx.scope(),
        "file.trash_empty",
        "workspace",
        q.workspace_id.unwrap_or_default(),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(EmptiedTrash { files: n }))
}

/// Where a file is used: what to say before it is deleted for good.
#[utoipa::path(get, operation_id = "getFileUses", path = "/api/v1/files/{id}/uses", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = Uses), (status = 404, body = Problem)))]
pub async fn uses(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Uses>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let u = places::uses(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(u))
}

/// The same for everything in the trash.
#[utoipa::path(get, operation_id = "getTrashUses", path = "/api/v1/files/trash/uses", tag = "files",
    params(WorkspaceParam), responses((status = 200, body = Uses)))]
pub async fn trash_uses(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<WorkspaceParam>,
) -> ApiResult<Json<Uses>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let u = places::trash_uses(&mut tx, q.workspace_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(u))
}

/// What the caller's conversations remember of a file that was deleted for good.
#[utoipa::path(get, operation_id = "getGoneFile", path = "/api/v1/files/{id}/gone", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = Gone), (status = 404, body = Problem)))]
pub async fn gone(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Gone>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let g = places::gone(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(g))
}

/// The folders of what the assistant makes and of what is sent to it, in the caller's own space.
#[utoipa::path(get, operation_id = "getFilePlaces", path = "/api/v1/files/places", tag = "files",
    responses((status = 200, body = Places)))]
pub async fn file_places(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Places>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = places::places(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(p))
}

#[derive(Deserialize, IntoParams)]
pub struct DayParam {
    /// As the caller's device has it: `2027-01-31`.
    #[param(value_type = String, format = Date)]
    day: String,
}

/// The pictures taken on this day of earlier years, in every space the caller is in; those of the days around it when it has none.
#[utoipa::path(get, operation_id = "listMemories", path = "/api/v1/files/on-this-day", tag = "files", params(DayParam),
    responses((status = 200, body = Memories), (status = 422, body = Problem)))]
pub async fn on_this_day(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<DayParam>,
) -> ApiResult<Json<Memories>> {
    let day = time::Date::parse(&q.day, time::macros::format_description!("[year]-[month]-[day]"))
        .ok()
        .filter(|d| (1990..=2200).contains(&d.year()))
        .ok_or_else(|| Error::field("day", "invalid"))?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = files::taken::on_this_day(&mut tx, day).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(found))
}

#[derive(Serialize, ToSchema)]
pub struct TidiedFiles {
    /// Files that moved.
    pub files: u64,
}

/// Puts away the files made or sent earlier that are in no folder (2,000 at a time).
#[utoipa::path(post, operation_id = "tidyFiles", path = "/api/v1/files/tidy", tag = "files",
    responses((status = 200, body = TidiedFiles)))]
pub async fn tidy(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<TidiedFiles>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let files = places::tidy(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(TidiedFiles { files }))
}

#[utoipa::path(get, operation_id = "listFileVersions", path = "/api/v1/files/{id}/versions", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = [Version])))]
pub async fn versions(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<Version>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let v = files::versions(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

#[utoipa::path(post, operation_id = "restoreFileVersion", path = "/api/v1/files/{id}/versions/{version}/restore", tag = "files",
    params(("id" = Uuid, Path), ("version" = i32, Path)), responses((status = 200, body = File)))]
pub async fn restore_version(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, version)): Path<(Uuid, i32)>,
) -> ApiResult<Json<File>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::restore_version(&mut tx, id, version).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

#[utoipa::path(delete, operation_id = "deleteFileVersion", path = "/api/v1/files/{id}/versions/{version}", tag = "files",
    params(("id" = Uuid, Path), ("version" = i32, Path)), responses((status = 204), (status = 409, body = Problem)))]
pub async fn delete_version(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, version)): Path<(Uuid, i32)>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    files::delete_version(&mut tx, id, version).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Folders ─────────────────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
pub struct NewFolder {
    pub workspace_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub name: String,
}

#[utoipa::path(get, operation_id = "listFolders", path = "/api/v1/folders", tag = "files",
    params(WorkspaceParam), responses((status = 200, body = [Folder])))]
pub async fn list_folders(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<WorkspaceParam>,
) -> ApiResult<Json<Vec<Folder>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = files::all_folders(&mut tx, q.workspace_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[utoipa::path(post, operation_id = "createFolder", path = "/api/v1/folders", tag = "files",
    request_body = NewFolder, responses((status = 201, body = Folder), (status = 422, body = Problem)))]
pub async fn create_folder(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewFolder>,
) -> ApiResult<(StatusCode, Json<Folder>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::create_folder(&mut tx, req.workspace_id, req.parent_id, &req.name).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(f)))
}

#[derive(Deserialize, ToSchema)]
pub struct FolderPatch {
    pub name: Option<String>,
    /// Move under this folder (`null`: the workspace root).
    #[serde(default, deserialize_with = "some")]
    #[schema(value_type = Option<Uuid>)]
    pub parent_id: Option<Option<Uuid>>,
}

fn some<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<Uuid>>, D::Error> {
    Option::<Uuid>::deserialize(d).map(Some)
}

#[utoipa::path(patch, operation_id = "updateFolder", path = "/api/v1/folders/{id}", tag = "files",
    params(("id" = Uuid, Path)), request_body = FolderPatch,
    responses((status = 200, body = Folder), (status = 422, body = Problem)))]
pub async fn update_folder(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<FolderPatch>,
) -> ApiResult<Json<Folder>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::update_folder(&mut tx, id, req.name.as_deref(), req.parent_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

/// Moves a folder and its contents to the trash.
#[utoipa::path(delete, operation_id = "trashFolder", path = "/api/v1/folders/{id}", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 204)))]
pub async fn trash_folder(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    files::trash_folder(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "restoreFolder", path = "/api/v1/folders/{id}/restore", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = Folder)))]
pub async fn restore_folder(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Folder>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::restore_folder(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

#[utoipa::path(put, operation_id = "setFolderFavorite", path = "/api/v1/folders/{id}/favorite", tag = "files",
    params(("id" = Uuid, Path)), request_body = FavoriteRequest, responses((status = 200, body = Folder)))]
pub async fn set_folder_favorite(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<FavoriteRequest>,
) -> ApiResult<Json<Folder>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::set_folder_favorite(&mut tx, id, req.favorite).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(f))
}

/// Moves, copies, trashes, restores or deletes several files and folders at once (at most 500).
#[utoipa::path(post, operation_id = "arrangeFiles", path = "/api/v1/files/arrange", tag = "files",
    request_body = Arrange, responses((status = 200, body = Arranged), (status = 422, body = Problem)))]
pub async fn arrange(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(ask): Json<Arrange>,
) -> ApiResult<Json<Arranged>> {
    let scope = ctx.scope();
    // What the person moves by hand teaches where the next ones go, as when they move one.
    let mut before = Vec::new();
    if ask.action == arrange::Action::Move && ask.files.len() <= LEARNT {
        let mut tx = state.db.scoped(scope).await?;
        for id in &ask.files {
            before.push(files::get(&mut tx, *id).await?);
        }
        tx.commit().await.map_err(db_err)?;
    }
    let done = arrange::arrange(&state.db, &state.files, scope, &ask, limits(&state)).await?;
    let mut tx = state.db.scoped(scope).await?;
    for was in before.iter().filter(|f| done.files.contains(&f.id)) {
        let now = files::get(&mut tx, was.id).await?;
        bragnan_agent::habits::file_moved(&mut tx, scope, was, &now).await?;
    }
    if ask.action == arrange::Action::Delete {
        for id in &ask.files {
            audit(&mut tx, scope, "file.delete", "file", *id).await?;
        }
        for id in &ask.folders {
            audit(&mut tx, scope, "file.delete", "folder", *id).await?;
        }
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Json(done))
}

/// More files than this at once are an arrangement, not a habit.
const LEARNT: usize = 20;

// ── Upload ──────────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct UploadParams {
    /// The file name (the type is detected from the content).
    pub name: String,
    pub workspace_id: Option<Uuid>,
    pub folder_id: Option<Uuid>,
    /// Upload a new version of this file.
    pub replace: Option<Uuid>,
    /// With `replace`: the version the new one was written from. When the file has another one by
    /// now, nothing is saved and the answer is 409, with the code `changed`.
    pub base: Option<i32>,
    /// It is sent with a message: with no folder, it goes with the others that were, unless the person's rules or
    /// their choice say otherwise.
    #[serde(default)]
    pub for_message: bool,
}

/// Uploads a file as the raw request body (at most `BRAGNAN_MAX_UPLOAD_MB`).
/// A file over the limit is refused with that limit, in megabytes.
fn too_large(mut e: bragnan_core::Error, max: u64) -> bragnan_core::Error {
    if let Some(b) = &mut e.blocked {
        b.limit = u32::try_from(max / (1024 * 1024)).ok();
    }
    e
}

#[utoipa::path(post, operation_id = "uploadFile", path = "/api/v1/files/upload", tag = "files",
    params(UploadParams), request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = File), (status = 409, body = Problem), (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn upload(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<UploadParams>,
    body: Body,
) -> ApiResult<(StatusCode, Json<File>)> {
    let staged = bragnan_storage::stage(
        &state.files.staging_dir(),
        body.into_data_stream(),
        state.cfg.files.max_upload_bytes,
    )
    .await
    .map_err(|e| too_large(backends::store_err(e), state.cfg.files.max_upload_bytes))?;
    let up = Upload {
        workspace_id: q.workspace_id,
        folder_id: q.folder_id,
        name: q.name,
        replace: q.replace,
        base: q.base,
        provenance: None,
        for_message: q.for_message,
        as_it_is: false,
    };
    let r = files::store_upload(&state.db, &state.files, ctx.scope(), &up, &staged, limits(&state)).await;
    staged.discard().await;
    Ok((StatusCode::CREATED, Json(r?)))
}

// ── Download ────────────────────────────────────────────────────────────────

/// What a request asks of a file (RFC 9110, `Range`).
#[derive(Debug, PartialEq, Eq)]
enum Part {
    Whole,
    /// First and last byte.
    Bytes(u64, u64),
    /// Nothing of the file is in what was asked.
    Outside,
}

/// The part of a file of `size` bytes that the headers ask for: one range, as players ask for to
/// move through a video. Anything else (several ranges, another unit, a file that changed since)
/// is answered with the whole file, as the standard allows.
fn part(headers: &HeaderMap, size: u64, etag: &str) -> Part {
    let text = |name| headers.get(name).and_then(|v: &HeaderValue| v.to_str().ok());
    if text(header::IF_RANGE).is_some_and(|v| v != etag) {
        return Part::Whole;
    }
    let Some((from, to)) = text(header::RANGE)
        .and_then(|r| r.strip_prefix("bytes="))
        .filter(|r| !r.contains(','))
        .and_then(|r| r.trim().split_once('-'))
    else {
        return Part::Whole;
    };
    let last = size.saturating_sub(1);
    let (from, to) = match (from.parse::<u64>(), to.parse::<u64>()) {
        (Ok(from), Ok(to)) if from <= to => (from, to.min(last)),
        (Ok(from), Err(_)) if to.is_empty() => (from, last),
        // The last bytes.
        (Err(_), Ok(n)) if from.is_empty() && n > 0 => (size.saturating_sub(n), last),
        (Err(_), Ok(0)) if from.is_empty() => return Part::Outside,
        _ => return Part::Whole,
    };
    if from >= size {
        Part::Outside
    } else {
        Part::Bytes(from, to)
    }
}

/// Streams a stored version, or the part asked for, with headers that keep active content from
/// running.
async fn serve(
    state: &AppState,
    d: Download,
    attachment: bool,
    asked: &HeaderMap,
) -> Result<Response, Error> {
    let size = d.size.max(0) as u64;
    let etag = format!("\"{}\"", d.sha256);
    let part = part(asked, size, &etag);
    if part == Part::Outside {
        let range = [
            (header::CONTENT_RANGE, format!("bytes */{size}")),
            (header::ACCEPT_RANGES, "bytes".into()),
        ];
        return Ok((StatusCode::RANGE_NOT_SATISFIABLE, range).into_response());
    }
    let stream = match part {
        Part::Bytes(from, to) => files::open_range(&state.files, state.db.system(), &d, from, to).await?,
        _ => files::open(&state.files, state.db.system(), &d).await?,
    };
    let forced = attachment || sniff::must_download(&d.mime);
    let content_type = if sniff::must_download(&d.mime) {
        "application/octet-stream".to_owned()
    } else {
        d.mime.clone()
    };
    let disposition = names::content_disposition(if forced { "attachment" } else { "inline" }, &d.name);
    let mut res = Body::from_stream(stream).into_response();
    let h = res.headers_mut();
    let value =
        |s: &str| HeaderValue::from_str(s).map_err(|_| Error::new(ErrorKind::Internal, "invalid header"));
    h.insert(header::CONTENT_TYPE, value(&content_type)?);
    h.insert(header::CONTENT_DISPOSITION, value(&disposition)?);
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::ETAG, value(&etag)?);
    let length = match part {
        Part::Bytes(from, to) => {
            h.insert(
                header::CONTENT_RANGE,
                value(&format!("bytes {from}-{to}/{size}"))?,
            );
            to - from + 1
        }
        _ => size,
    };
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    // Shown inside the app (images, video, PDF): framing by the app itself only, nothing runs.
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox; frame-ancestors 'self'"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    if matches!(part, Part::Bytes(..)) {
        *res.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    Ok(res)
}

#[derive(Deserialize, IntoParams)]
pub struct ContentParams {
    /// A version number; the current one by default.
    pub version: Option<i32>,
    /// Always as an attachment.
    #[serde(default)]
    pub download: bool,
}

#[utoipa::path(get, operation_id = "downloadFile", path = "/api/v1/files/{id}/content", tag = "files",
    params(("id" = Uuid, Path), ContentParams),
    responses((status = 200, content_type = "application/octet-stream", body = Vec<u8>), (status = 206, content_type = "application/octet-stream", body = Vec<u8>), (status = 416), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn content(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<ContentParams>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let d = files::download(&mut tx, id, q.version).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(serve(&state, d, q.download, &headers).await?)
}

/// The longest side of the small copy of a picture: sharp in a message, on a dense screen.
const SMALL_SIDE: u32 = 640;
/// Pictures decoded at the same time: a message holds up to ten.
static DECODING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// A small copy of a picture (PNG, JPEG or WebP), for a message or a gallery: decoded within limits and
/// encoded again, so that nothing else the file holds comes with it. 404 for anything else.
#[utoipa::path(get, operation_id = "getFilePicture", path = "/api/v1/files/{id}/picture", tag = "files",
    params(("id" = Uuid, Path)),
    responses((status = 200, content_type = "image/jpeg", body = Vec<u8>), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let d = files::download(&mut tx, id, None).await?;
    tx.commit().await.map_err(db_err)?;
    let small = matches!(d.mime.as_str(), "image/png" | "image/jpeg" | "image/webp")
        && usize::try_from(d.size).is_ok_and(|size| size <= files::picture::MAX_UPLOAD_BYTES);
    if !small {
        return Err(Error::not_found().into());
    }
    let _permit = DECODING
        .acquire()
        .await
        .map_err(|_| Error::new(ErrorKind::Unavailable, "Try again in a moment."))?;
    let stream = files::open(&state.files, state.db.system(), &d).await?;
    let raw = axum::body::to_bytes(Body::from_stream(stream), files::picture::MAX_UPLOAD_BYTES)
        .await
        .map_err(Error::internal)?;
    let p = tokio::task::spawn_blocking(move || files::picture::fitted(&raw, SMALL_SIDE))
        .await
        .map_err(Error::internal)?
        // Not a picture after all, or one too big to be decoded.
        .map_err(|_| Error::not_found())?;
    Ok(super::avatars::serve(bragnan_identity::avatar::StoredPicture {
        content_type: p.content_type.to_owned(),
        bytes: p.bytes,
    })?)
}

pub(super) async fn signer(state: &AppState) -> Result<&UrlSigner, Error> {
    state
        .url_signer
        .get_or_try_init(|| UrlSigner::load(state.db.system(), &state.envelope))
        .await
}

#[derive(Deserialize, ToSchema)]
pub struct SignedUrlRequest {
    pub version: Option<i32>,
    #[serde(default)]
    pub download: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SignedUrl {
    /// Relative to the instance; valid for five minutes.
    pub url: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// A short-lived URL that downloads a version without credentials (for a new tab or a player).
#[utoipa::path(post, operation_id = "signFileUrl", path = "/api/v1/files/{id}/url", tag = "files",
    params(("id" = Uuid, Path)), request_body = SignedUrlRequest, responses((status = 200, body = SignedUrl)))]
pub async fn sign_url(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SignedUrlRequest>,
) -> ApiResult<Json<SignedUrl>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let f = files::get(&mut tx, id).await?;
    let version = req.version.unwrap_or(f.current_version);
    files::download(&mut tx, id, Some(version)).await?;
    tx.commit().await.map_err(db_err)?;
    let now = OffsetDateTime::now_utc();
    let query = signer(&state).await?.sign(id, version, req.download, now);
    Ok(Json(SignedUrl {
        url: format!("/api/v1/files/signed/{id}?{query}"),
        expires_at: now + links::SIGNED_URL_TTL,
    }))
}

/// Where a picture on a page of the web is, for five minutes.
pub(crate) async fn signed_picture(state: &AppState, file: Uuid, version: i32) -> Result<String, Error> {
    let query = signer(state)
        .await?
        .sign(file, version, false, OffsetDateTime::now_utc());
    Ok(format!("/api/v1/files/signed/{file}?{query}"))
}

/// Where the picture behind a page on the web is, for five minutes. Its id names no file, so that this opens none.
pub(crate) async fn signed_page_picture(state: &AppState, picture: Uuid) -> Result<String, Error> {
    let query = signer(state)
        .await?
        .sign(picture, 0, false, OffsetDateTime::now_utc());
    Ok(format!("/api/v1/shared/page-picture/{picture}?{query}"))
}

pub(crate) async fn verified(state: &AppState, id: Uuid, q: &SignedParams) -> Result<bool, Error> {
    Ok(signer(state)
        .await?
        .verify(id, q.v, q.exp, q.dl == 1, &q.sig, OffsetDateTime::now_utc()))
}

#[derive(Deserialize, IntoParams)]
pub struct SignedParams {
    pub v: i32,
    pub exp: i64,
    #[serde(default)]
    pub dl: u8,
    pub sig: String,
}

#[utoipa::path(get, operation_id = "downloadSignedFile", path = "/api/v1/files/signed/{id}", tag = "files",
    params(("id" = Uuid, Path), SignedParams),
    responses((status = 200, content_type = "application/octet-stream", body = Vec<u8>), (status = 206, content_type = "application/octet-stream", body = Vec<u8>), (status = 416), (status = 404, body = Problem)))]
pub async fn signed(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<SignedParams>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    if !verified(&state, id, &q).await? {
        return Err(Error::not_found().into());
    }
    let d = files::download_system(state.db.system(), id, Some(q.v)).await?;
    Ok(serve(&state, d, q.dl == 1, &headers).await?)
}

// ── Share links ─────────────────────────────────────────────────────────────

#[utoipa::path(get, operation_id = "listFileLinks", path = "/api/v1/files/{id}/links", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = [Link])))]
pub async fn list_links(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<Link>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let l = links::list(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(l))
}

/// Creates a share link; its token is returned once.
#[utoipa::path(post, operation_id = "createFileLink", path = "/api/v1/files/{id}/links", tag = "files",
    params(("id" = Uuid, Path)), request_body = NewLink,
    responses((status = 201, body = Created), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn create_link(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<NewLink>,
) -> ApiResult<(StatusCode, Json<Created>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let c = links::create(&mut tx, id, &req, OffsetDateTime::now_utc()).await?;
    audit(&mut tx, ctx.scope(), "file.link_create", "file", id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(c)))
}

#[utoipa::path(delete, operation_id = "revokeFileLink", path = "/api/v1/files/links/{id}", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn revoke_link(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    links::revoke(&mut tx, id).await?;
    audit(&mut tx, ctx.scope(), "file.link_revoke", "file_link", id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Public: downloads the file behind a share link (always as an attachment).
#[utoipa::path(get, operation_id = "downloadSharedFile", path = "/api/v1/share/{token}", tag = "files",
    params(("token" = String, Path)),
    responses((status = 200, content_type = "application/octet-stream", body = Vec<u8>), (status = 404, body = Problem)))]
pub async fn shared(State(state): State<AppState>, Path(token): Path<String>) -> ApiResult<Response> {
    let d = links::resolve(state.db.system(), &token, OffsetDateTime::now_utc()).await?;
    // The whole file every time: a link may allow a number of downloads, and parts are not those.
    Ok(serve(&state, d, true, &HeaderMap::new()).await?)
}

// ── Storage backends (instance administrators) ──────────────────────────────

#[utoipa::path(get, operation_id = "listStorageBackends", path = "/api/v1/admin/storage", tag = "files",
    responses((status = 200, body = [Backend]), (status = 403, body = Problem)))]
pub async fn list_backends(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<Backend>>> {
    backends::ensure_local(state.db.system(), ctx.tenant_id).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = backends::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[utoipa::path(post, operation_id = "createStorageBackend", path = "/api/v1/admin/storage", tag = "files",
    request_body = NewS3, responses((status = 201, body = Backend), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create_backend(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewS3>,
) -> ApiResult<(StatusCode, Json<Backend>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let b = backends::create_s3(&mut tx, &state.envelope, ctx.tenant_id, &req).await?;
    audit(&mut tx, ctx.scope(), "storage.create", "storage_backend", b.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(b)))
}

/// Writes, reads back and deletes a test object.
#[utoipa::path(post, operation_id = "testStorageBackend", path = "/api/v1/admin/storage/{id}/test", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = Backend), (status = 403, body = Problem)))]
pub async fn test_backend(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Backend>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    backends::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    // The outcome is recorded on the backend (`last_test_ok`, `last_test_error`).
    let _outcome = state.files.test(state.db.system(), id).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let b = backends::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(b))
}

/// New uploads go to this backend; existing files stay where they are.
#[utoipa::path(put, operation_id = "activateStorageBackend", path = "/api/v1/admin/storage/{id}/active", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = Backend), (status = 409, body = Problem)))]
pub async fn activate_backend(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Backend>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let b = backends::activate(&mut tx, id).await?;
    audit(&mut tx, ctx.scope(), "storage.activate", "storage_backend", id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(b))
}

#[utoipa::path(delete, operation_id = "deleteStorageBackend", path = "/api/v1/admin/storage/{id}", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
pub async fn delete_backend(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    backends::delete(&mut tx, id).await?;
    audit(&mut tx, ctx.scope(), "storage.delete", "storage_backend", id).await?;
    tx.commit().await.map_err(db_err)?;
    state.files.forget(id);
    Ok(StatusCode::NO_CONTENT)
}

// ── Storage migrations (S-004) ──────────────────────────────────────────────

#[utoipa::path(get, operation_id = "listStorageMigrations", path = "/api/v1/admin/storage/migrations", tag = "files",
    responses((status = 200, body = [Migration]), (status = 403, body = Problem)))]
pub async fn list_migrations(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<Migration>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = migrate::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

/// Counts what a migration would copy, after checking both backends.
#[utoipa::path(post, operation_id = "previewStorageMigration", path = "/api/v1/admin/storage/migrations/preview", tag = "files",
    request_body = MigrationRequest, responses((status = 200, body = MigrationPreview), (status = 409, body = Problem)))]
pub async fn preview_migration(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<MigrationRequest>,
) -> ApiResult<Json<MigrationPreview>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = migrate::preview(&mut tx, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(p))
}

/// Starts copying; new uploads go to the target from now on.
#[utoipa::path(post, operation_id = "startStorageMigration", path = "/api/v1/admin/storage/migrations", tag = "files",
    request_body = MigrationRequest, responses((status = 201, body = Migration), (status = 409, body = Problem)))]
pub async fn start_migration(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<MigrationRequest>,
) -> ApiResult<(StatusCode, Json<Migration>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let m = migrate::start(&mut tx, &req).await?;
    audit(
        &mut tx,
        ctx.scope(),
        "storage.migration_start",
        "storage_migration",
        m.id,
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(m)))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MigrationAction {
    /// Point every copied version at the target (when ready).
    Switch,
    /// Copy failed items again.
    Retry,
    /// Stop before the switch.
    Cancel,
    /// After the switch: back to the source.
    Rollback,
    /// After the switch: delete the copies on the source. Final.
    DeleteSource,
}

#[derive(Deserialize, ToSchema)]
pub struct MigrationActionRequest {
    pub action: MigrationAction,
}

#[utoipa::path(post, operation_id = "actOnStorageMigration", path = "/api/v1/admin/storage/migrations/{id}/action", tag = "files",
    params(("id" = Uuid, Path)), request_body = MigrationActionRequest,
    responses((status = 200, body = Migration), (status = 409, body = Problem)))]
pub async fn act_on_migration(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<MigrationActionRequest>,
) -> ApiResult<Json<Migration>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (m, action) = match req.action {
        MigrationAction::Switch => (migrate::switch(&mut tx, id).await, "storage.migration_switch"),
        MigrationAction::Retry => (migrate::retry(&mut tx, id).await, "storage.migration_retry"),
        MigrationAction::Cancel => (migrate::cancel(&mut tx, id).await, "storage.migration_cancel"),
        MigrationAction::Rollback => (migrate::rollback(&mut tx, id).await, "storage.migration_rollback"),
        MigrationAction::DeleteSource => (
            migrate::delete_source(&mut tx, id).await,
            "storage.migration_delete_source",
        ),
    };
    let m = m?;
    audit(&mut tx, ctx.scope(), action, "storage_migration", id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(m))
}

// ── Sorting rules (S-005) ───────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct RuleWorkspace {
    pub workspace_id: Option<Uuid>,
}

#[utoipa::path(get, operation_id = "listFileRules", path = "/api/v1/files/rules", tag = "files",
    params(RuleWorkspace), responses((status = 200, body = [Rule])))]
pub async fn list_rules(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<RuleWorkspace>,
) -> ApiResult<Json<Vec<Rule>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = organize::list_rules(&mut tx, q.workspace_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[utoipa::path(post, operation_id = "createFileRule", path = "/api/v1/files/rules", tag = "files",
    request_body = RuleInput, responses((status = 201, body = Rule), (status = 422, body = Problem)))]
pub async fn create_rule(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<RuleInput>,
) -> ApiResult<(StatusCode, Json<Rule>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = organize::create_rule(&mut tx, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(r)))
}

#[utoipa::path(put, operation_id = "updateFileRule", path = "/api/v1/files/rules/{id}", tag = "files",
    params(("id" = Uuid, Path)), request_body = RuleInput,
    responses((status = 200, body = Rule), (status = 422, body = Problem)))]
pub async fn update_rule(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<RuleInput>,
) -> ApiResult<Json<Rule>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = organize::update_rule(&mut tx, id, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(r))
}

#[utoipa::path(delete, operation_id = "deleteFileRule", path = "/api/v1/files/rules/{id}", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 403, body = Problem)))]
pub async fn delete_rule(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    organize::delete_rule(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// What a rule (saved or not) would sort among the files at the top level now. Changes nothing.
#[utoipa::path(post, operation_id = "previewFileRule", path = "/api/v1/files/rules/preview", tag = "files",
    request_body = RuleInput, responses((status = 200, body = RulePreview), (status = 422, body = Problem)))]
pub async fn preview_rule(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<RuleInput>,
) -> ApiResult<Json<RulePreview>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = organize::preview(&mut tx, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(p))
}

/// Runs a rule over the files already at the top level of its workspace.
#[utoipa::path(post, operation_id = "runFileRule", path = "/api/v1/files/rules/{id}/run", tag = "files",
    params(("id" = Uuid, Path)), responses((status = 200, body = RuleRun), (status = 403, body = Problem)))]
pub async fn run_rule(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RuleRun>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = organize::run_rule(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(r))
}

/// Suggestions waiting for a decision and the latest moves, newest first.
#[utoipa::path(get, operation_id = "listFileSorting", path = "/api/v1/files/sorting", tag = "files",
    params(ActionQuery), responses((status = 200, body = [OrganizeAction])))]
pub async fn list_sorting(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ActionQuery>,
) -> ApiResult<Json<Vec<OrganizeAction>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = organize::list_actions(&mut tx, &q).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = FileSortingDecision)]
pub enum SortingDecision {
    /// Move the file as suggested.
    Accept,
    /// Leave it where it is; the rule will not suggest it again.
    Dismiss,
    /// Put a moved file back.
    Undo,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = FileSortingDecisionRequest)]
pub struct SortingDecisionRequest {
    pub decision: SortingDecision,
}

#[utoipa::path(post, operation_id = "decideFileSorting", path = "/api/v1/files/sorting/{id}", tag = "files",
    params(("id" = Uuid, Path)), request_body = SortingDecisionRequest,
    responses((status = 200, body = OrganizeAction), (status = 409, body = Problem)))]
pub async fn decide_sorting(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SortingDecisionRequest>,
) -> ApiResult<Json<OrganizeAction>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = match req.decision {
        SortingDecision::Accept => organize::accept(&mut tx, id).await?,
        SortingDecision::Dismiss => organize::dismiss(&mut tx, id).await?,
        SortingDecision::Undo => organize::undo(&mut tx, id).await?,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_range_gives_a_part_and_anything_else_the_whole_file() {
        let of = |range: &'static str, size| {
            let mut h = HeaderMap::new();
            h.insert(header::RANGE, HeaderValue::from_static(range));
            part(&h, size, "\"a\"")
        };
        assert_eq!(part(&HeaderMap::new(), 10, "\"a\""), Part::Whole);
        assert_eq!(of("bytes=0-3", 10), Part::Bytes(0, 3));
        assert_eq!(of("bytes=4-", 10), Part::Bytes(4, 9));
        assert_eq!(of("bytes=4-400", 10), Part::Bytes(4, 9));
        assert_eq!(of("bytes=-3", 10), Part::Bytes(7, 9));
        assert_eq!(of("bytes=-30", 10), Part::Bytes(0, 9));
        for outside in ["bytes=10-", "bytes=10-12", "bytes=-0"] {
            assert_eq!(of(outside, 10), Part::Outside, "{outside}");
        }
        assert_eq!(of("bytes=0-", 0), Part::Outside);
        for whole in ["bytes=0-1,4-5", "lines=0-3", "bytes=5-2", "bytes=x-y", "bytes=-"] {
            assert_eq!(of(whole, 10), Part::Whole, "{whole}");
        }
    }

    #[test]
    fn a_file_that_changed_is_sent_whole() {
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_static("bytes=0-3"));
        h.insert(header::IF_RANGE, HeaderValue::from_static("\"old\""));
        assert_eq!(part(&h, 10, "\"new\""), Part::Whole);
        assert_eq!(part(&h, 10, "\"old\""), Part::Bytes(0, 3));
    }
}
