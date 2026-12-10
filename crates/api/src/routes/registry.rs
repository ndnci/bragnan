//! App registries (ADR-0020).
//!
//! Serving: the public signed index and packages (`/registry/index.json`, `.sig`, `packages/…`),
//! submissions by signed-in people, and review by administrators. Reading: administrators browse
//! the registries this instance is configured to read and add versions to the catalogue.

use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use bragnan_apps::{
    catalog::{self, Trust},
    manifest::Manifest,
    publish::{self, CheckStatus, Signer},
    registry::Index,
    sources::{self, Registries},
};
use bragnan_core::{Error, ErrorKind, config::Mode};
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::apps::{ToolDto, VersionDto, effect, risk, version_dto},
    state::AppState,
};

fn signer(state: &AppState) -> Result<Signer, Error> {
    state
        .cfg
        .apps
        .registry
        .as_ref()
        .map(|r| Signer {
            name: r.name.clone(),
            key: r.signing_key.expose().clone(),
        })
        .ok_or_else(|| {
            Error::new(
                ErrorKind::NotFound,
                "This instance does not serve an app registry.",
            )
        })
}

fn admin_only(ctx: &bragnan_identity::session::AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

fn registries(state: &AppState) -> Registries<'_> {
    Registries {
        sources: &state.cfg.apps.registries,
        production: state.cfg.mode == Mode::Production,
    }
}

// ---- Public index -----------------------------------------------------------------------------

fn public_headers(content_type: &'static str, cache: &'static str) -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // Readable by other instances' administrators and tools, never by a page's scripts as
    // credentials: no cookies are needed or used here.
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    h
}

#[utoipa::path(get, operation_id = "getRegistryIndex", path = "/api/v1/registry/index.json", tag = "registry",
    responses((status = 200, description = "The signed registry index (schema 1)", content_type = "application/json"),
              (status = 404, body = Problem)))]
pub async fn index(State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    signer(&state)?;
    let (body, _) = publish::served_index(&state.db)
        .await?
        .ok_or_else(Error::not_found)?;
    Ok((public_headers("application/json", "public, max-age=60"), body))
}

#[utoipa::path(get, operation_id = "getRegistryIndexSignature", path = "/api/v1/registry/index.json.sig", tag = "registry",
    responses((status = 200, description = "Ed25519 signature of index.json, base64", content_type = "text/plain"),
              (status = 404, body = Problem)))]
pub async fn index_signature(State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    signer(&state)?;
    let (_, sig) = publish::served_index(&state.db)
        .await?
        .ok_or_else(Error::not_found)?;
    Ok((
        public_headers("text/plain; charset=utf-8", "public, max-age=60"),
        sig,
    ))
}

#[utoipa::path(get, operation_id = "getRegistryPackage", path = "/api/v1/registry/packages/{file}", tag = "registry",
    params(("file" = String, Path, description = "`<checksum>.bragnan`")),
    responses((status = 200, description = "A published package", content_type = "application/octet-stream"),
              (status = 404, body = Problem)))]
pub async fn package(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> ApiResult<impl IntoResponse> {
    signer(&state)?;
    let checksum = file
        .strip_suffix(".bragnan")
        .filter(|c| c.len() == 64 && c.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .ok_or_else(Error::not_found)?;
    let bytes = publish::published_package(&state.db, checksum)
        .await?
        .ok_or_else(Error::not_found)?;
    Ok((
        public_headers("application/octet-stream", "public, max-age=31536000, immutable"),
        bytes,
    ))
}

// ---- Submissions ------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
#[schema(as = RegistryInfo)]
pub struct InfoDto {
    /// This instance serves a registry (`BRAGNAN_REGISTRY_KEY`).
    pub serving: bool,
    /// The caller reviews submissions.
    pub reviewer: bool,
    pub name: Option<String>,
    /// What other instances put in `BRAGNAN_APP_REGISTRIES`: `<index_url>|<public_key>`.
    pub index_url: Option<String>,
    pub public_key: Option<String>,
    pub serial: Option<i64>,
    pub published: Option<i64>,
    pub pending: Option<i64>,
}

#[utoipa::path(get, operation_id = "getRegistryInfo", path = "/api/v1/registry", tag = "registry",
    responses((status = 200, body = InfoDto)))]
pub async fn info(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<InfoDto>> {
    let Ok(s) = signer(&state) else {
        return Ok(Json(InfoDto {
            serving: false,
            reviewer: false,
            name: None,
            index_url: None,
            public_key: None,
            serial: None,
            published: None,
            pending: None,
        }));
    };
    let i = publish::info(&state.db, &s).await?;
    let admin = ctx.is_instance_admin;
    Ok(Json(InfoDto {
        serving: true,
        reviewer: admin,
        name: Some(i.name),
        index_url: Some(format!("{}/api/v1/registry/", state.cfg.public_url)),
        public_key: Some(i.public_key),
        serial: Some(i.serial),
        published: Some(i.published),
        pending: admin.then_some(i.pending),
    }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = RegistryCheck)]
pub struct CheckDto {
    /// `signature`, `publishable`, `license`, `module`, `version`, `publisher`, `permissions`,
    /// `blocked` or `size`.
    pub code: String,
    /// `pass`, `warn` or `fail`.
    pub status: String,
    pub detail: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = RegistrySubmission)]
pub struct SubmissionDto {
    pub id: Uuid,
    pub app_id: String,
    pub version: String,
    pub checksum: String,
    pub signer: Option<String>,
    pub name: BTreeMap<String, String>,
    pub description: BTreeMap<String, String>,
    pub author: String,
    pub license: String,
    pub homepage: Option<String>,
    pub icon: Option<String>,
    pub screenshots: Vec<String>,
    pub permissions: Vec<String>,
    pub tools: Vec<ToolDto>,
    pub has_ui: bool,
    pub size: i64,
    pub notes: String,
    pub checks: Vec<CheckDto>,
    /// `pending`, `published`, `rejected`, `withdrawn` or `unpublished`.
    pub status: String,
    /// Why it was rejected or unpublished.
    pub reason: Option<String>,
    pub mine: bool,
    /// Who submitted it (reviewers only).
    pub submitter: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub reviewed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub published_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

fn tools_of(m: &Manifest) -> Vec<ToolDto> {
    m.tools
        .iter()
        .map(|t| ToolDto {
            name: t.name.clone(),
            title: t.title.clone(),
            effect: effect(t.effect).into(),
            risk: risk(t.effective_risk()).into(),
        })
        .collect()
}

pub(crate) fn submission_dto(s: publish::Submission) -> SubmissionDto {
    let m = s.manifest;
    SubmissionDto {
        id: s.id,
        app_id: s.app_id,
        version: s.version,
        checksum: s.checksum,
        signer: s.signer,
        permissions: m.permission_list(),
        tools: tools_of(&m),
        has_ui: m.ui.is_some(),
        name: m.name,
        description: m.description,
        author: m.author.name,
        license: m.license,
        homepage: m.homepage,
        icon: m.icon,
        screenshots: m.screenshots,
        size: s.size,
        notes: s.notes,
        checks: s
            .checks
            .into_iter()
            .map(|c| CheckDto {
                code: c.code,
                status: match c.status {
                    CheckStatus::Pass => "pass",
                    CheckStatus::Warn => "warn",
                    CheckStatus::Fail => "fail",
                }
                .into(),
                detail: c.detail,
            })
            .collect(),
        status: s.status,
        reason: s.reason,
        mine: s.mine,
        submitter: s.submitter,
        reviewed_at: s.reviewed_at,
        published_at: s.published_at,
        created_at: s.created_at,
    }
}

#[derive(Deserialize, IntoParams)]
pub struct ListQuery {
    /// Every submission (reviewers); otherwise only the caller's own.
    #[serde(default)]
    pub all: bool,
}

#[utoipa::path(get, operation_id = "listRegistrySubmissions", path = "/api/v1/registry/submissions", tag = "registry",
    params(ListQuery),
    responses((status = 200, body = Vec<SubmissionDto>), (status = 404, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<SubmissionDto>>> {
    signer(&state)?;
    let all = publish::list(&state.db, ctx.scope(), ctx.is_instance_admin, q.all).await?;
    Ok(Json(all.into_iter().map(submission_dto).collect()))
}

#[derive(Deserialize, IntoParams)]
pub struct SubmitQuery {
    /// For the reviewers: what changed, how to try it (up to 4000 characters).
    #[serde(default)]
    pub notes: String,
}

#[utoipa::path(post, operation_id = "submitRegistryPackage", path = "/api/v1/registry/submissions", tag = "registry",
    params(SubmitQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "A signed .bragnan package"),
    responses((status = 201, body = SubmissionDto), (status = 400, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem)))]
pub async fn submit(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<SubmitQuery>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<SubmissionDto>)> {
    signer(&state)?;
    let runtime = state.app_runtime()?;
    let s = publish::submit(&state.db, ctx.scope(), &runtime, &body, &q.notes).await?;
    Ok((StatusCode::CREATED, Json(submission_dto(s))))
}

#[derive(Serialize, ToSchema)]
#[schema(as = RegistryFile)]
pub struct FileDto {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = RegistrySubmissionDetail)]
pub struct DetailDto {
    pub submission: SubmissionDto,
    pub files: Vec<FileDto>,
    /// The version this registry published before, if any.
    pub previous_version: Option<String>,
    /// Permissions added since that version (all of them for a first version).
    pub new_permissions: Vec<String>,
}

#[utoipa::path(get, operation_id = "getRegistrySubmission", path = "/api/v1/registry/submissions/{id}", tag = "registry",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = DetailDto), (status = 404, body = Problem)))]
pub async fn detail(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<DetailDto>> {
    signer(&state)?;
    let d = publish::detail(&state.db, ctx.scope(), ctx.is_instance_admin, id).await?;
    Ok(Json(DetailDto {
        submission: submission_dto(d.submission),
        files: d
            .files
            .into_iter()
            .map(|f| FileDto {
                path: f.path,
                size: f.size,
                sha256: f.sha256,
            })
            .collect(),
        previous_version: d.previous_version,
        new_permissions: d.new_permissions,
    }))
}

#[utoipa::path(get, operation_id = "getRegistrySubmissionFile", path = "/api/v1/registry/submissions/{id}/files/{path}", tag = "registry",
    params(("id" = Uuid, Path), ("path" = String, Path, description = "Icon, screenshot or document inside the package")),
    responses((status = 200, description = "The file"), (status = 404, body = Problem)))]
pub async fn file(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, path)): Path<(Uuid, String)>,
) -> ApiResult<impl IntoResponse> {
    signer(&state)?;
    let bytes = publish::file(&state.db, ctx.scope(), id, &path).await?;
    let lower = path.to_ascii_lowercase();
    let ct = if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else {
        "text/plain; charset=utf-8"
    };
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
    );
    Ok((h, bytes))
}

#[utoipa::path(post, operation_id = "withdrawRegistrySubmission", path = "/api/v1/registry/submissions/{id}/withdraw", tag = "registry",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn withdraw(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    signer(&state)?;
    publish::withdraw(&state.db, ctx.scope(), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RegistryReviewBody)]
pub struct ReviewBody {
    /// Publish (true) or reject (false).
    pub approve: bool,
    /// Required to reject: what the submitter should change.
    pub reason: Option<String>,
}

#[utoipa::path(post, operation_id = "reviewRegistrySubmission", path = "/api/v1/registry/submissions/{id}/review", tag = "registry",
    params(("id" = Uuid, Path)), request_body = ReviewBody,
    responses((status = 200, body = SubmissionDto), (status = 400, body = Problem), (status = 403, body = Problem),
              (status = 409, body = Problem)))]
pub async fn review(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<ReviewBody>,
) -> ApiResult<Json<SubmissionDto>> {
    let s = signer(&state)?;
    admin_only(&ctx)?;
    let runtime = state.app_runtime()?;
    let out = publish::review(
        &state.db,
        ctx.scope(),
        &s,
        &runtime,
        id,
        body.approve,
        body.reason.as_deref(),
    )
    .await?;
    Ok(Json(submission_dto(out)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RegistryUnpublishBody)]
pub struct UnpublishBody {
    pub reason: String,
}

#[utoipa::path(post, operation_id = "unpublishRegistrySubmission", path = "/api/v1/registry/submissions/{id}/unpublish", tag = "registry",
    params(("id" = Uuid, Path)), request_body = UnpublishBody,
    responses((status = 200, body = SubmissionDto), (status = 400, body = Problem), (status = 403, body = Problem),
              (status = 409, body = Problem)))]
pub async fn unpublish(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<UnpublishBody>,
) -> ApiResult<Json<SubmissionDto>> {
    let s = signer(&state)?;
    admin_only(&ctx)?;
    let out = publish::unpublish(&state.db, ctx.scope(), &s, id, &body.reason).await?;
    Ok(Json(submission_dto(out)))
}

// ---- Registries this instance reads ------------------------------------------------------------

#[derive(Serialize, ToSchema)]
#[schema(as = RegistryVersion)]
pub struct RemoteVersionDto {
    pub version: String,
    pub checksum: String,
    pub size: u64,
    pub signer: String,
    pub permissions: Vec<String>,
    pub tools: Vec<String>,
    pub has_ui: bool,
    pub published_at: String,
    /// Already in this instance's catalogue.
    pub in_catalogue: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = RegistryApp)]
pub struct RemoteAppDto {
    pub id: String,
    pub name: BTreeMap<String, String>,
    pub description: BTreeMap<String, String>,
    pub author: String,
    pub license: String,
    pub homepage: Option<String>,
    /// Newest first.
    pub versions: Vec<RemoteVersionDto>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = RegistrySource)]
pub struct SourceDto {
    pub url: String,
    pub public_key: String,
    /// From the last verified index.
    pub name: Option<String>,
    pub serial: Option<u64>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub fetched_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub checked_at: Option<OffsetDateTime>,
    /// Why the last refresh failed: `unreachable`, `too_large`, `bad_signature`, `invalid_index`
    /// or `stale_index`.
    pub error: Option<String>,
    pub apps: Vec<RemoteAppDto>,
}

fn source_dto(s: sources::State, in_catalogue: &BTreeSet<String>) -> SourceDto {
    let (name, serial, apps) = match s.index {
        Some(Index {
            name, serial, apps, ..
        }) => (Some(name), Some(serial), apps),
        None => (None, None, Vec::new()),
    };
    SourceDto {
        url: s.url,
        public_key: s.public_key,
        name,
        serial,
        fetched_at: s.fetched_at,
        checked_at: s.checked_at,
        error: s.error,
        apps: apps
            .into_iter()
            .map(|a| RemoteAppDto {
                id: a.id,
                name: a.name,
                description: a.description,
                author: a.author,
                license: a.license,
                homepage: a.homepage,
                versions: a
                    .versions
                    .into_iter()
                    .map(|v| RemoteVersionDto {
                        in_catalogue: in_catalogue.contains(&v.checksum),
                        version: v.version,
                        checksum: v.checksum,
                        size: v.size,
                        signer: v.signer,
                        permissions: v.permissions,
                        tools: v.tools,
                        has_ui: v.has_ui,
                        published_at: v.published_at,
                    })
                    .collect(),
            })
            .collect(),
    }
}

async fn catalogue_checksums(state: &AppState, scope: bragnan_db::Scope) -> Result<BTreeSet<String>, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let all = catalog::packages(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(all.into_iter().map(|p| p.checksum).collect())
}

#[utoipa::path(get, operation_id = "listAppRegistries", path = "/api/v1/admin/apps/registries", tag = "registry",
    responses((status = 200, body = Vec<SourceDto>), (status = 403, body = Problem)))]
pub async fn sources_list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<SourceDto>>> {
    admin_only(&ctx)?;
    let known = catalogue_checksums(&state, ctx.scope()).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = sources::states(&mut tx, &state.cfg.apps.registries).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all.into_iter().map(|s| source_dto(s, &known)).collect()))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RegistryRefreshBody)]
pub struct RefreshBody {
    /// The registry's base URL, as configured.
    pub url: String,
}

#[utoipa::path(post, operation_id = "refreshAppRegistry", path = "/api/v1/admin/apps/registries/refresh", tag = "registry",
    request_body = RefreshBody,
    responses((status = 200, body = SourceDto), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn sources_refresh(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<RefreshBody>,
) -> ApiResult<Json<SourceDto>> {
    admin_only(&ctx)?;
    let s = sources::refresh(&state.db, ctx.scope(), registries(&state), &body.url).await?;
    let known = catalogue_checksums(&state, ctx.scope()).await?;
    Ok(Json(source_dto(s, &known)))
}

#[derive(Deserialize, ToSchema)]
pub struct AddFromRegistryBody {
    pub url: String,
    pub checksum: String,
}

#[utoipa::path(post, operation_id = "addAppFromRegistry", path = "/api/v1/admin/apps/registries/add", tag = "registry",
    request_body = AddFromRegistryBody,
    responses((status = 201, body = VersionDto), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 503, body = Problem)))]
pub async fn sources_add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<AddFromRegistryBody>,
) -> ApiResult<(StatusCode, Json<VersionDto>)> {
    admin_only(&ctx)?;
    let trust = Trust {
        publisher_keys: state.cfg.apps.publisher_keys.clone(),
        allow_unsigned: state.cfg.apps.allow_unsigned,
    };
    let runtime = state.app_runtime()?;
    let p = sources::add(
        &state.db,
        ctx.scope(),
        &runtime,
        &trust,
        registries(&state),
        &body.url,
        &body.checksum,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(version_dto(&p, None))))
}
