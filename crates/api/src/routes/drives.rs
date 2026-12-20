//! Personal drives (S-006, ADR-0072): Google Drive, OneDrive, Dropbox, WebDAV and S3, browsed
//! and changed on demand from the Files screen. A drive is its owner's only; an instance
//! administrator may share one of their own with workspaces they belong to.
//!
//! - WebDAV and S3 drives are tried before they are saved, so a wrong address or password is
//!   said at once, on its field.
//! - Google Drive, OneDrive and Dropbox sign in through the browser (`/drives/oauth`, back at
//!   `/oauth/callback`); a provider the administrator did not set up is offered disabled.
//! - Downloads are streamed. Types a browser could run are sent as attachments, with the same
//!   restrictive headers as Bragnan's own files.

use axum::body::Bytes;
use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_core::access::Capability;
use bragnan_core::{Error, error::ErrorKind};
use bragnan_db::{Scope, db_err, sqlx};
use bragnan_drives::store::{self, Drive, NewS3, NewWebDav, Share};
use bragnan_drives::{DriveError, Entry, Kind, Listing, Remote};
use bragnan_files::{File, Limits, names, sniff};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use zeroize::Zeroizing;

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

#[derive(Serialize, ToSchema)]
#[schema(as = DriveKindInfo)]
pub struct KindDto {
    pub kind: Kind,
    /// Can be added on this instance.
    pub available: bool,
    /// Why not: `not_configured` (the administrator has not registered an app at the service).
    pub reason: Option<String>,
    /// For administrators: the setting to fill in (`BRAGNAN_OAUTH_<SERVICE>_CLIENT_ID` and
    /// `_CLIENT_SECRET`).
    pub setting: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = DriveList)]
pub struct ListDto {
    /// The caller's drives first, then those shared with them.
    pub drives: Vec<Drive>,
    /// Every kind, and whether it can be added here.
    pub kinds: Vec<KindDto>,
    /// Google Drive sign-ins ask for the whole drive (else only the files Bragnan creates or is
    /// given).
    pub google_full_access: bool,
}

fn setting(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::GoogleDrive => Some("BRAGNAN_OAUTH_GOOGLE_CLIENT_ID"),
        Kind::Onedrive => Some("BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID"),
        Kind::Dropbox => Some("BRAGNAN_OAUTH_DROPBOX_CLIENT_ID"),
        Kind::Webdav | Kind::S3 => None,
    }
}

#[utoipa::path(get, operation_id = "listDrives", path = "/api/v1/drives", tag = "drives",
    responses((status = 200, body = ListDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ListDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let drives = store::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let kinds = Kind::ALL
        .into_iter()
        .map(|kind| {
            let reason = state.drives.available(kind).err().map(str::to_owned);
            KindDto {
                kind,
                available: reason.is_none(),
                setting: reason
                    .as_ref()
                    .filter(|_| ctx.can(Capability::Connections))
                    .and_then(|_| setting(kind))
                    .map(str::to_owned),
                reason,
            }
        })
        .collect();
    Ok(Json(ListDto {
        drives,
        kinds,
        google_full_access: state.oauth.google_drive_full,
    }))
}

/// Tries a drive before it is saved: its root must list.
async fn try_first(
    remote: Result<impl Remote, DriveError>,
    address_field: &str,
    secret_field: &str,
) -> Result<(), Error> {
    let outcome = match remote {
        Ok(r) => r.list("").await.map(drop),
        Err(e) => Err(e),
    };
    outcome.map_err(|e| match e {
        DriveError::NotAllowed => Error::field(address_field, "not_allowed"),
        DriveError::Refused(_) | DriveError::NeedsSignIn => Error::field(secret_field, "refused"),
        DriveError::NotFound => Error::field(address_field, "not_found"),
        _ => Error::field(address_field, "unreachable"),
    })
}

#[utoipa::path(post, operation_id = "addWebDavDrive", path = "/api/v1/drives/webdav", tag = "drives",
    request_body = NewWebDav,
    responses((status = 201, body = Drive), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn add_webdav(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(n): Json<NewWebDav>,
) -> ApiResult<(StatusCode, Json<Drive>)> {
    let url = store::check_webdav(&n, ctx.can(Capability::Connections))?;
    super::oauth::limit(&state, ctx.user_id)?;
    try_first(
        bragnan_drives::webdav::WebDav::connect(&url, n.username.trim(), &n.password, n.allow_private).await,
        "url",
        "password",
    )
    .await?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let d = store::create_webdav(&mut tx, &state.envelope, scope, Uuid::now_v7(), &n, &url).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(d)))
}

#[utoipa::path(post, operation_id = "addS3Drive", path = "/api/v1/drives/s3", tag = "drives",
    request_body = NewS3,
    responses((status = 201, body = Drive), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn add_s3(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(n): Json<NewS3>,
) -> ApiResult<(StatusCode, Json<Drive>)> {
    store::check_s3(&n, ctx.can(Capability::Connections))?;
    super::oauth::limit(&state, ctx.user_id)?;
    let remote = bragnan_drives::s3::S3::connect(
        bragnan_drives::s3::Config {
            endpoint: n.endpoint.trim().trim_end_matches('/').to_owned(),
            region: n.region.trim().to_owned(),
            bucket: n.bucket.trim().to_owned(),
            prefix: n.prefix.trim().trim_matches('/').to_owned(),
            path_style: n.path_style,
            access_key: n.access_key.trim().to_owned(),
            secret_key: Zeroizing::new(n.secret_key.clone()),
        },
        n.allow_private,
    )
    .await;
    try_first(remote, "endpoint", "secret_key").await?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let d = store::create_s3(&mut tx, &state.envelope, scope, Uuid::now_v7(), &n).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(d)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = DriveSignIn)]
pub struct SignInBody {
    /// `google_drive`, `onedrive` or `dropbox`.
    pub kind: Kind,
    #[serde(default)]
    pub label: String,
    /// Sign an existing drive in again.
    pub drive_id: Option<Uuid>,
}

#[utoipa::path(post, operation_id = "signInDrive", path = "/api/v1/drives/oauth", tag = "drives",
    request_body = SignInBody,
    responses((status = 201, body = crate::routes::oauth::StartDto, description = "Where to send the browser"),
        (status = 404, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn sign_in(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<SignInBody>,
) -> ApiResult<(StatusCode, Json<crate::routes::oauth::StartDto>)> {
    let provider = body
        .kind
        .provider()
        .ok_or_else(|| Error::field("kind", "invalid"))?;
    if let Err(code) = state.drives.available(body.kind) {
        return Err(Error::field("kind", code).into());
    }
    if body.label.trim().chars().count() > 80 {
        return Err(Error::field("label", "length").into());
    }
    super::oauth::limit(&state, ctx.user_id)?;
    let scope = ctx.scope();
    let connection_id = match body.drive_id {
        Some(id) => {
            let mut tx = state.db.scoped(scope).await?;
            let d = store::get(&mut tx, id).await?;
            let connection: Option<Uuid> = sqlx::query_scalar(
                "SELECT oauth_connection_id FROM drives WHERE id = $1 AND user_id = app_user()",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .flatten();
            tx.commit().await.map_err(db_err)?;
            if d.access != "owner" || d.kind != body.kind {
                return Err(Error::forbidden().into());
            }
            connection
        }
        None => None,
    };
    let url = bragnan_oauth::flow::begin(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        bragnan_oauth::flow::Start {
            provider,
            purpose: bragnan_oauth::Purpose::Drive,
            target_id: body.drive_id,
            connection_id,
            extra: serde_json::json!({ "label": body.label.trim(), "kind": body.kind }),
            login_hint: None,
        },
        None,
    )
    .await?;
    Ok(crate::routes::oauth::started(url))
}

/// After a sign-in for a drive: checks that the drive answers, then saves it (or signs the
/// existing one in again). On failure the connection is dropped.
pub(crate) async fn finish_sign_in(
    state: &AppState,
    scope: Scope,
    c: &bragnan_oauth::flow::Completed,
) -> Result<(), String> {
    let kind = c.extra["kind"]
        .as_str()
        .and_then(Kind::parse)
        .filter(|k| k.provider() == Some(c.provider))
        .ok_or_else(|| "invalid_response".to_owned())?;
    let label = c.extra["label"].as_str().unwrap_or_default();
    let outcome: Result<Drive, Error> = async {
        let mut tx = state.db.scoped(scope).await?;
        let d = store::create_or_renew_oauth(
            &mut tx,
            &state.envelope,
            scope,
            kind,
            label,
            &c.account,
            c.connection_id,
            c.target_id,
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        Ok(d)
    }
    .await;
    match outcome {
        Ok(d) => {
            // Reachability is recorded on the drive; a new sign-in is not undone for it.
            let _ = state.drives.test(&state.db, scope, d.id).await;
            Ok(())
        }
        Err(e) => {
            if !c.renewed {
                super::oauth::drop_connection(state, scope, c.connection_id).await;
            }
            Err(e
                .fields
                .first()
                .map(|f| f.code.clone())
                .unwrap_or_else(|| "refused".into()))
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = DrivePatch)]
pub struct PatchBody {
    pub label: String,
}

#[utoipa::path(patch, operation_id = "updateDrive", path = "/api/v1/drives/{id}", tag = "drives",
    params(("id" = Uuid, Path)), request_body = PatchBody,
    responses((status = 200, body = Drive), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<PatchBody>,
) -> ApiResult<Json<Drive>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let d = store::rename(&mut tx, id, &body.label).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(d))
}

#[derive(Serialize, ToSchema)]
#[schema(as = DriveRemoved)]
pub struct RemovedDto {
    /// The service confirmed that Bragnan's access is revoked (signed-in drives).
    pub revoked: bool,
}

#[utoipa::path(delete, operation_id = "deleteDrive", path = "/api/v1/drives/{id}", tag = "drives",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = RemovedDto), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RemovedDto>> {
    let revoked = state.drives.remove(&state.db, ctx.scope(), id).await?;
    Ok(Json(RemovedDto { revoked }))
}

#[utoipa::path(post, operation_id = "testDrive", path = "/api/v1/drives/{id}/test", tag = "drives",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Drive, description = "The drive, with the outcome in `status`"),
        (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn test(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Drive>> {
    super::oauth::limit(&state, ctx.user_id)?;
    Ok(Json(state.drives.test(&state.db, ctx.scope(), id).await?))
}

// ── Items ───────────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct FolderParams {
    /// A folder's id; the root when absent.
    #[serde(default)]
    pub folder: String,
}

#[utoipa::path(get, operation_id = "listDriveItems", path = "/api/v1/drives/{id}/items", tag = "drives",
    params(("id" = Uuid, Path), FolderParams),
    responses((status = 200, body = Listing), (status = 403, body = Problem), (status = 404, body = Problem), (status = 503, body = Problem)))]
pub async fn items(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<FolderParams>,
) -> ApiResult<Json<Listing>> {
    Ok(Json(
        state.drives.list(&state.db, ctx.scope(), id, &q.folder).await?,
    ))
}

#[derive(Deserialize, IntoParams)]
pub struct SearchParams {
    /// Part of a name.
    pub q: String,
}

#[utoipa::path(get, operation_id = "searchDrive", path = "/api/v1/drives/{id}/search", tag = "drives",
    params(("id" = Uuid, Path), SearchParams),
    responses((status = 200, body = Listing), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn search(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<SearchParams>,
) -> ApiResult<Json<Listing>> {
    Ok(Json(state.drives.search(&state.db, ctx.scope(), id, &q.q).await?))
}

#[derive(Deserialize, IntoParams)]
pub struct ItemParams {
    /// The item's id, as listed.
    pub item: String,
    /// Always as an attachment.
    #[serde(default)]
    pub download: bool,
}

#[utoipa::path(get, operation_id = "downloadDriveItem", path = "/api/v1/drives/{id}/content", tag = "drives",
    params(("id" = Uuid, Path), ItemParams),
    responses((status = 200, content_type = "application/octet-stream", body = Vec<u8>), (status = 404, body = Problem)))]
pub async fn content(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<ItemParams>,
) -> ApiResult<Response> {
    let dl = state.drives.download(&state.db, ctx.scope(), id, &q.item).await?;
    let mut body = dl.body;
    // The type comes from the first bytes, never from the service's word.
    let mut head: Vec<Bytes> = Vec::new();
    let mut seen = 0;
    while seen < 4096 {
        match body.next().await {
            Some(Ok(chunk)) => {
                seen += chunk.len();
                head.push(chunk);
            }
            Some(Err(_)) => {
                return Err(Error::new(ErrorKind::Unavailable, "The drive stopped answering.").into());
            }
            None => break,
        }
    }
    let first: Vec<u8> = head.iter().flat_map(|b| b.iter().copied()).take(4096).collect();
    let mime = sniff::sniff(&first, &dl.entry.name);
    let forced = q.download || sniff::must_download(mime);
    let content_type = if sniff::must_download(mime) {
        "application/octet-stream"
    } else {
        mime
    };
    let stream = futures_util::stream::iter(head.into_iter().map(Ok::<_, std::io::Error>)).chain(body);
    let mut res = Body::from_stream(stream).into_response();
    let h = res.headers_mut();
    let value =
        |s: &str| HeaderValue::from_str(s).map_err(|_| Error::new(ErrorKind::Internal, "invalid header"));
    h.insert(header::CONTENT_TYPE, value(content_type)?);
    h.insert(
        header::CONTENT_DISPOSITION,
        value(&names::content_disposition(
            if forced { "attachment" } else { "inline" },
            &dl.entry.name,
        ))?,
    );
    if let Some(size) = dl.entry.size.filter(|s| *s >= 0) {
        h.insert(header::CONTENT_LENGTH, HeaderValue::from(size as u64));
    }
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox; frame-ancestors 'self'"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(res)
}

#[derive(Deserialize, IntoParams)]
pub struct UploadParams {
    /// The folder to put the file in; the root when absent.
    #[serde(default)]
    pub folder: String,
    pub name: String,
}

/// Uploads a file into a folder of the drive, as the raw request body (at most
/// `BRAGNAN_MAX_UPLOAD_MB`).
#[utoipa::path(post, operation_id = "uploadToDrive", path = "/api/v1/drives/{id}/upload", tag = "drives",
    params(("id" = Uuid, Path), UploadParams), request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = Entry), (status = 403, body = Problem), (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn upload(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<UploadParams>,
    body: Body,
) -> ApiResult<(StatusCode, Json<Entry>)> {
    let staged = bragnan_storage::stage(
        &state.files.staging_dir(),
        body.into_data_stream(),
        state.cfg.files.max_upload_bytes,
    )
    .await
    .map_err(bragnan_files::backends::store_err)?;
    let r = state
        .drives
        .upload(&state.db, ctx.scope(), id, &q.folder, &q.name, &staged)
        .await;
    staged.discard().await;
    Ok((StatusCode::CREATED, Json(r?)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = DriveRename)]
pub struct RenameBody {
    pub item: String,
    pub name: String,
}

#[utoipa::path(post, operation_id = "renameDriveItem", path = "/api/v1/drives/{id}/rename", tag = "drives",
    params(("id" = Uuid, Path)), request_body = RenameBody,
    responses((status = 200, body = Entry), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn rename(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<RenameBody>,
) -> ApiResult<Json<Entry>> {
    Ok(Json(
        state
            .drives
            .rename(&state.db, ctx.scope(), id, &b.item, &b.name)
            .await?,
    ))
}

#[derive(Deserialize, IntoParams)]
pub struct DeleteParams {
    pub item: String,
}

#[utoipa::path(delete, operation_id = "deleteDriveItem", path = "/api/v1/drives/{id}/items", tag = "drives",
    params(("id" = Uuid, Path), DeleteParams),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_item(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<DeleteParams>,
) -> ApiResult<StatusCode> {
    state.drives.delete(&state.db, ctx.scope(), id, &q.item).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = DriveImport)]
pub struct ImportBody {
    pub item: String,
    /// Defaults to the personal workspace.
    pub workspace_id: Option<Uuid>,
    pub folder_id: Option<Uuid>,
}

/// Copies a drive's file into Bragnan's files (quota and malware scan apply).
#[utoipa::path(post, operation_id = "importFromDrive", path = "/api/v1/drives/{id}/import", tag = "drives",
    params(("id" = Uuid, Path)), request_body = ImportBody,
    responses((status = 201, body = File), (status = 404, body = Problem), (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<ImportBody>,
) -> ApiResult<(StatusCode, Json<File>)> {
    let f = state
        .drives
        .import(
            &state.db,
            &state.files,
            ctx.scope(),
            id,
            &b.item,
            b.workspace_id,
            b.folder_id,
            limits(&state),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(f)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = DriveExport)]
pub struct ExportBody {
    /// One of Bragnan's files.
    pub file_id: Uuid,
    /// The drive's folder; the root when empty.
    #[serde(default)]
    pub folder: String,
}

/// Copies one of Bragnan's files into a folder of the drive.
#[utoipa::path(post, operation_id = "exportToDrive", path = "/api/v1/drives/{id}/export", tag = "drives",
    params(("id" = Uuid, Path)), request_body = ExportBody,
    responses((status = 201, body = Entry), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn export(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<ExportBody>,
) -> ApiResult<(StatusCode, Json<Entry>)> {
    let e = state
        .drives
        .export(&state.db, &state.files, ctx.scope(), id, b.file_id, &b.folder)
        .await?;
    Ok((StatusCode::CREATED, Json(e)))
}

// ── Shares (instance administrators, their own drives) ──────────────────────

#[utoipa::path(get, operation_id = "listDriveShares", path = "/api/v1/drives/{id}/shares", tag = "drives",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = [Share]), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn shares(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<Share>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = store::shares(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(s))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = DriveSharesBody)]
pub struct SharesBody {
    /// The workspaces it is shared with from now on (none: shared with nobody).
    pub shares: Vec<Share>,
}

#[utoipa::path(put, operation_id = "setDriveShares", path = "/api/v1/drives/{id}/shares", tag = "drives",
    params(("id" = Uuid, Path)), request_body = SharesBody,
    responses((status = 200, body = [Share]), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_shares(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(b): Json<SharesBody>,
) -> ApiResult<Json<Vec<Share>>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let s = store::set_shares(&mut tx, scope, ctx.can(Capability::Connections), id, &b.shares).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(s))
}
