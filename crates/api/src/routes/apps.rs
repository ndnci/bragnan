//! Apps (§14, ADR-0018): the catalogue, each user's installed apps, and the administrators' tools
//! (add or remove packages, block an app, a version or a publisher).

use std::collections::BTreeMap;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use bragnan_apps::{
    catalog::{self, BlockTarget, Install, PackageInfo},
    manifest::{Effect, Manifest, Risk},
    store::AppDb,
};
use bragnan_core::access::Capability;
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{Scope, db_err};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = AppTool)]
pub struct ToolDto {
    pub name: String,
    pub title: BTreeMap<String, String>,
    /// `read`, `write` or `external`.
    pub effect: String,
    /// `low`, `sensitive` or `critical` (what the host applies).
    pub risk: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppVersion)]
pub struct VersionDto {
    pub checksum: String,
    pub version: String,
    pub signed: bool,
    /// The publisher's public key (base64), when signed.
    pub signer: Option<String>,
    /// Signed by a publisher key this instance trusts.
    pub trusted: bool,
    /// `upload`, `registry`, or `draft` (an app the caller's assistant wrote, installed for them
    /// alone).
    pub source: String,
    /// The registry (base URL) this version was added from.
    pub registry: Option<String>,
    pub size: i64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub added_at: OffsetDateTime,
    /// What the app may do (`network:<host>`, `storage:<MB>`, `secret:<name>`, `notifications`,
    /// `tool:<name>:<write|external>`).
    pub permissions: Vec<String>,
    pub tools: Vec<ToolDto>,
    pub has_ui: bool,
    /// The interface page inside the package, served by `getAppFile` in a sandboxed frame.
    pub ui_entry: Option<String>,
    /// It is a page made from an answer, read with `getAppPage` once installed (ADR-0139).
    pub has_page: bool,
    /// The APIs its page needs; each person connects their own.
    pub apis: Vec<ApiNeedDto>,
    /// Paths inside the package, served by `getAppFile`.
    pub screenshots: Vec<String>,
    pub blocked: Option<String>,
    /// People using this version (administrators only).
    pub installs: Option<i64>,
}

/// An API the page of an app needs, as its permissions name it.
#[derive(Serialize, ToSchema)]
#[schema(as = AppApiNeed)]
pub struct ApiNeedDto {
    pub name: String,
    pub title: BTreeMap<String, String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppSecret)]
pub struct SecretDto {
    pub name: String,
    pub label: BTreeMap<String, String>,
    pub set: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppUpdate)]
pub struct UpdateDto {
    pub checksum: String,
    pub version: String,
    /// Permissions to accept before switching.
    pub new_permissions: Vec<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppInstall)]
pub struct InstallDto {
    pub checksum: String,
    pub version: String,
    pub enabled: bool,
    pub pinned: bool,
    pub permissions: Vec<String>,
    pub secrets: Vec<SecretDto>,
    /// APIs of its page without a connection yet, by their names.
    pub to_connect: Vec<String>,
    /// Size of the app's own data on disk.
    pub data_bytes: Option<u64>,
    /// Set when this version may not run.
    pub blocked: Option<String>,
    /// A newer version from the catalogue (not offered while pinned).
    pub update: Option<UpdateDto>,
    /// The version used before the last update, to go back to.
    pub rollback: Option<UpdateDto>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub installed_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = App)]
pub struct AppDto {
    pub app_id: String,
    pub name: BTreeMap<String, String>,
    pub description: BTreeMap<String, String>,
    pub author: String,
    pub author_url: Option<String>,
    pub license: String,
    pub homepage: Option<String>,
    /// Path of the icon inside the latest version, served by `getAppFile`.
    pub icon: Option<String>,
    /// The newest version that may run (or the newest one when all are blocked).
    pub latest: VersionDto,
    /// Newest first.
    pub versions: Vec<VersionDto>,
    pub installed: Option<InstallDto>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppBlock)]
pub struct BlockDto {
    pub id: Uuid,
    pub app_id: Option<String>,
    pub checksum: Option<String>,
    pub signer: Option<String>,
    pub reason: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
pub struct AppsDto {
    pub apps: Vec<AppDto>,
    /// The caller manages the catalogue.
    pub admin: bool,
    /// Administrators may add unsigned packages (`BRAGNAN_APPS_ALLOW_UNSIGNED`).
    pub allow_unsigned: bool,
    /// Blocked apps, versions and publishers (administrators only).
    pub blocks: Vec<BlockDto>,
}

pub(crate) fn effect(e: Effect) -> &'static str {
    match e {
        Effect::Read => "read",
        Effect::Write => "write",
        Effect::External => "external",
    }
}

pub(crate) fn risk(r: Risk) -> &'static str {
    match r {
        Risk::Low => "low",
        Risk::Sensitive => "sensitive",
        Risk::Critical => "critical",
    }
}

pub(crate) fn api_needs(m: &Manifest) -> Vec<ApiNeedDto> {
    m.page
        .iter()
        .flat_map(|p| &p.connections)
        .map(|c| ApiNeedDto {
            name: c.name.clone(),
            title: c.title.clone(),
        })
        .collect()
}

pub(crate) fn version_dto(p: &PackageInfo, usage: Option<&BTreeMap<String, i64>>) -> VersionDto {
    let m = &p.manifest;
    VersionDto {
        checksum: p.checksum.clone(),
        version: p.version.clone(),
        signed: p.signer.is_some(),
        signer: p.signer.clone(),
        trusted: p.trusted,
        source: p.source.clone(),
        registry: p.registry.clone(),
        size: p.size,
        added_at: p.added_at,
        permissions: m.permission_list(),
        tools: m
            .tools
            .iter()
            .map(|t| ToolDto {
                name: t.name.clone(),
                title: t.title.clone(),
                effect: effect(t.effect).into(),
                risk: risk(t.effective_risk()).into(),
            })
            .collect(),
        has_ui: m.ui.is_some(),
        ui_entry: m.ui.as_ref().map(|u| u.entry.clone()),
        has_page: m.page.is_some(),
        apis: api_needs(m),
        screenshots: m.screenshots.clone(),
        blocked: p.blocked.clone(),
        installs: usage.map(|u| u.get(&p.checksum).copied().unwrap_or(0)),
    }
}

pub(crate) fn data_for(state: &AppState, scope: Scope, m: &Manifest) -> Result<Option<AppDb>, Error> {
    match &m.permissions.storage {
        Some(s) => AppDb::new(
            &state.cfg.apps.data_dir,
            &scope.tenant_id.to_string(),
            &scope.user_id.to_string(),
            &m.id,
            s.max_mb,
        )
        .map(Some)
        .map_err(|e| Error::new(ErrorKind::Internal, e)),
        None => Ok(None),
    }
}

#[utoipa::path(get, operation_id = "listApps", path = "/api/v1/apps", tag = "apps",
    responses((status = 200, body = AppsDto)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<AppsDto>> {
    let scope = ctx.scope();
    let admin = ctx.can(Capability::Apps);
    let mut tx = state.db.scoped(scope).await?;
    let packages = catalog::packages(&mut tx).await?;
    let installs: BTreeMap<String, Install> = catalog::installs(&mut tx)
        .await?
        .into_iter()
        .map(|i| (i.app_id.clone(), i))
        .collect();
    let mut secrets_set = BTreeMap::new();
    for id in installs.keys() {
        secrets_set.insert(id.clone(), catalog::secret_names(&mut tx, id).await?);
    }
    let chosen = bragnan_apps::page::chosen(&mut tx).await?;
    let blocks = if admin {
        catalog::blocks(&mut tx).await?
    } else {
        Vec::new()
    };
    tx.commit().await.map_err(db_err)?;
    let usage = if admin {
        Some(catalog::usage(&state.db).await?)
    } else {
        None
    };

    let mut by_app: BTreeMap<String, Vec<PackageInfo>> = BTreeMap::new();
    for p in packages {
        by_app.entry(p.app_id.clone()).or_default().push(p);
    }
    let mut apps = Vec::new();
    for (app_id, versions) in by_app {
        // Newest first (the catalogue is sorted by semantic version).
        let latest = versions
            .iter()
            .find(|v| v.blocked.is_none())
            .unwrap_or(&versions[0]);
        let installed = match installs.get(&app_id) {
            Some(i) => {
                let Some(current) = versions.iter().find(|v| v.checksum == i.checksum) else {
                    continue;
                };
                let newer = (!i.pinned
                    && latest.blocked.is_none()
                    && latest.manifest.semver() > current.manifest.semver())
                .then(|| UpdateDto {
                    checksum: latest.checksum.clone(),
                    version: latest.version.clone(),
                    new_permissions: latest.manifest.new_permissions(&current.manifest),
                });
                let rollback = i
                    .previous_checksum
                    .as_ref()
                    .and_then(|c| versions.iter().find(|v| &v.checksum == c))
                    .filter(|v| v.blocked.is_none())
                    .map(|v| UpdateDto {
                        checksum: v.checksum.clone(),
                        version: v.version.clone(),
                        new_permissions: v.manifest.new_permissions(&current.manifest),
                    });
                let set = secrets_set.get(&app_id).cloned().unwrap_or_default();
                let data_bytes = data_for(&state, scope, &current.manifest)?.map(|d| d.size());
                Some(InstallDto {
                    checksum: i.checksum.clone(),
                    version: current.version.clone(),
                    enabled: i.enabled,
                    pinned: i.pinned,
                    permissions: i.granted.clone(),
                    secrets: current
                        .manifest
                        .permissions
                        .secrets
                        .iter()
                        .map(|s| SecretDto {
                            name: s.name.clone(),
                            label: s.label.clone(),
                            set: set.contains(&s.name),
                        })
                        .collect(),
                    to_connect: current
                        .manifest
                        .page
                        .iter()
                        .flat_map(|p| &p.connections)
                        .filter(|c| !chosen.contains(&(app_id.clone(), c.name.clone())))
                        .map(|c| c.name.clone())
                        .collect(),
                    data_bytes,
                    blocked: current.blocked.clone(),
                    update: newer,
                    rollback,
                    installed_at: i.installed_at,
                })
            }
            None => None,
        };
        let m = &latest.manifest;
        apps.push(AppDto {
            app_id,
            name: m.name.clone(),
            description: m.description.clone(),
            author: m.author.name.clone(),
            author_url: m.author.url.clone(),
            license: m.license.clone(),
            homepage: m.homepage.clone(),
            icon: m.icon.clone(),
            latest: version_dto(latest, usage.as_ref()),
            versions: versions.iter().map(|v| version_dto(v, usage.as_ref())).collect(),
            installed,
        });
    }
    Ok(Json(AppsDto {
        apps,
        admin,
        allow_unsigned: state.cfg.apps.allow_unsigned,
        blocks: blocks
            .into_iter()
            .map(|b| BlockDto {
                id: b.id,
                app_id: b.app_id,
                checksum: b.checksum,
                signer: b.signer,
                reason: b.reason,
                created_at: b.created_at,
            })
            .collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct InstallBody {
    pub checksum: String,
    /// The permission list the person saw and accepted.
    pub accepted_permissions: Vec<String>,
}

async fn manifest_of(state: &AppState, scope: Scope, checksum: &str) -> Result<Manifest, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let p = catalog::package(&mut tx, checksum).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(p.manifest)
}

#[utoipa::path(post, operation_id = "installApp", path = "/api/v1/apps/install", tag = "apps",
    request_body = InstallBody,
    responses((status = 204), (status = 400, body = Problem), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn install(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<InstallBody>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let m = manifest_of(&state, scope, &body.checksum).await?;
    let data = data_for(&state, scope, &m)?;
    catalog::install(
        &state.db,
        scope,
        &body.checksum,
        &body.accepted_permissions,
        data.as_ref(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "switchAppVersion", path = "/api/v1/apps/{app_id}/version", tag = "apps",
    params(("app_id" = String, Path)), request_body = InstallBody,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn switch_version(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(body): Json<InstallBody>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let m = manifest_of(&state, scope, &body.checksum).await?;
    let data = data_for(&state, scope, &m)?;
    catalog::switch_version(
        &state.db,
        scope,
        &app_id,
        &body.checksum,
        &body.accepted_permissions,
        data.as_ref(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct RollbackBody {
    #[serde(default)]
    pub accepted_permissions: Vec<String>,
}

#[utoipa::path(post, operation_id = "rollbackApp", path = "/api/v1/apps/{app_id}/rollback", tag = "apps",
    params(("app_id" = String, Path)), request_body = RollbackBody,
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn rollback(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(body): Json<RollbackBody>,
) -> ApiResult<StatusCode> {
    catalog::rollback(&state.db, ctx.scope(), &app_id, &body.accepted_permissions).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct AppFlagsBody {
    pub enabled: Option<bool>,
    pub pinned: Option<bool>,
}

#[utoipa::path(patch, operation_id = "updateApp", path = "/api/v1/apps/{app_id}", tag = "apps",
    params(("app_id" = String, Path)), request_body = AppFlagsBody,
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn update_flags(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(body): Json<AppFlagsBody>,
) -> ApiResult<StatusCode> {
    catalog::set_flags(&state.db, ctx.scope(), &app_id, body.enabled, body.pinned).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct UninstallQuery {
    /// Also delete the app's data (default: keep it for a later reinstall).
    #[serde(default)]
    pub erase_data: bool,
}

#[utoipa::path(delete, operation_id = "uninstallApp", path = "/api/v1/apps/{app_id}", tag = "apps",
    params(("app_id" = String, Path), UninstallQuery),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn uninstall(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Query(q): Query<UninstallQuery>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    // The data folder does not depend on the quota: any size works to locate it.
    let data = AppDb::new(
        &state.cfg.apps.data_dir,
        &scope.tenant_id.to_string(),
        &scope.user_id.to_string(),
        &app_id,
        1,
    )
    .ok();
    catalog::uninstall(&state.db, scope, &app_id, data.as_ref(), q.erase_data).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AppCall)]
pub struct CallBody {
    /// The tool's short name, as in the manifest (not `app_…`).
    pub tool: String,
    #[serde(default)]
    pub args: serde_json::Value,
    /// The user confirmed this call in Bragnan (needed when the answer asked for confirmation).
    #[serde(default)]
    pub confirmed: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppCallResult)]
pub struct CallResultDto {
    /// `done`, or `confirm` when the user must confirm before the tool runs.
    pub status: String,
    /// What the tool returned (text, or JSON as text), when done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// What to show in the confirmation, when asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

const MAX_CALL_ARGS: usize = 64 * 1024;

/// Calls a tool of one of the user's apps from that app's own interface. The user's tool policies
/// apply: a tool that would ask for approval answers `confirm` until called again with
/// `confirmed`.
#[utoipa::path(post, operation_id = "callAppTool", path = "/api/v1/apps/{app_id}/call", tag = "apps",
    params(("app_id" = String, Path)), request_body = CallBody,
    responses((status = 200, body = CallResultDto), (status = 403, body = Problem),
        (status = 404, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn call(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
    Json(body): Json<CallBody>,
) -> ApiResult<Json<CallResultDto>> {
    let scope = ctx.scope();
    if !state
        .app_call_limiter
        .check(&format!("{}:{app_id}", scope.user_id))
    {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many calls from this app. Wait a minute.",
        )
        .into());
    }
    let args = if body.args.is_null() {
        serde_json::json!({})
    } else {
        body.args
    };
    if serde_json::to_vec(&args).map(|v| v.len()).unwrap_or(usize::MAX) > MAX_CALL_ARGS {
        return Err(Error::new(ErrorKind::PayloadTooLarge, "The arguments are too large.").into());
    }
    let host = std::sync::Arc::new(bragnan_agent::tools::apps::AppHost {
        runtime: state.app_runtime()?,
        data_dir: state.cfg.apps.data_dir.clone(),
    });
    let out = bragnan_agent::tools::apps::call_direct(
        &state.db,
        &state.envelope,
        &host,
        scope,
        &app_id,
        &body.tool,
        args,
        body.confirmed,
    )
    .await?;
    Ok(Json(match out {
        bragnan_agent::tools::apps::DirectCall::Done(o) => CallResultDto {
            status: "done".into(),
            content: Some(o.content),
            summary: Some(o.summary.to_string()),
            title: None,
        },
        bragnan_agent::tools::apps::DirectCall::NeedsConfirmation { title } => CallResultDto {
            status: "confirm".into(),
            content: None,
            summary: None,
            title: Some(title),
        },
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct AppSecretBody {
    pub value: String,
}

#[utoipa::path(put, operation_id = "setAppSecret", path = "/api/v1/apps/{app_id}/secrets/{name}", tag = "apps",
    params(("app_id" = String, Path), ("name" = String, Path)), request_body = AppSecretBody,
    responses((status = 204), (status = 400, body = Problem), (status = 404, body = Problem)))]
pub async fn set_secret(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((app_id, name)): Path<(String, String)>,
    Json(body): Json<AppSecretBody>,
) -> ApiResult<StatusCode> {
    catalog::set_secret(
        &state.db,
        &state.envelope,
        ctx.scope(),
        &app_id,
        &name,
        &body.value,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, operation_id = "clearAppSecret", path = "/api/v1/apps/{app_id}/secrets/{name}", tag = "apps",
    params(("app_id" = String, Path), ("name" = String, Path)),
    responses((status = 204)))]
pub async fn clear_secret(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((app_id, name)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    catalog::clear_secret(&state.db, ctx.scope(), &app_id, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, operation_id = "exportAppData", path = "/api/v1/apps/{app_id}/data", tag = "apps",
    params(("app_id" = String, Path)),
    responses((status = 200, description = "The app's SQLite database", content_type = "application/vnd.sqlite3"),
              (status = 404, body = Problem)))]
pub async fn export_data(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(app_id): Path<String>,
) -> ApiResult<impl IntoResponse> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let install = catalog::installs(&mut tx)
        .await?
        .into_iter()
        .find(|i| i.app_id == app_id)
        .ok_or_else(Error::not_found)?;
    let p = catalog::package(&mut tx, &install.checksum).await?;
    tx.commit().await.map_err(db_err)?;
    let db = data_for(&state, scope, &p.manifest)?.ok_or_else(Error::not_found)?;
    let bytes = db
        .snapshot()
        .await
        .map_err(|e| Error::new(ErrorKind::Internal, e))?;
    let name = format!("attachment; filename=\"{app_id}.sqlite\"");
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/vnd.sqlite3"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&name).map_err(|_| Error::not_found())?,
            ),
        ],
        bytes,
    ))
}

fn content_type(path: &str) -> &'static str {
    match path
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("woff2") => "font/woff2",
        Some("md" | "txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Content Security Policy for an app's interface: an opaque origin (no cookies, no storage, no
/// access to the page around it), no network at all; it talks to Bragnan only through the
/// validated message bridge.
pub const UI_CSP: &str = "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
     img-src 'self' data: blob:; font-src 'self'; connect-src 'none'; form-action 'none'; base-uri 'none'; \
     frame-ancestors 'self'; sandbox allow-scripts";

#[utoipa::path(get, operation_id = "getAppFile", path = "/api/v1/apps/files/{checksum}/{path}", tag = "apps",
    params(("checksum" = String, Path), ("path" = String, Path, description = "Path inside the package")),
    responses((status = 200, description = "The file"), (status = 404, body = Problem)))]
pub async fn file(
    State(state): State<AppState>,
    authed: Result<Authed, crate::error::ApiError>,
    Path((checksum, path)): Path<(String, String)>,
) -> ApiResult<impl IntoResponse> {
    if !bragnan_apps::manifest::valid_path(&path) || path == "manifest.json" {
        return Err(Error::not_found().into());
    }
    let pkg = catalog::package_bytes(&state.db, &checksum).await?;
    // Only what the manifest exposes: its icon, screenshots and interface files.
    let m = &pkg.manifest;
    let ui_dir =
        m.ui.as_ref()
            .and_then(|u| u.entry.rsplit_once('/').map(|(d, _)| format!("{d}/")));
    let exposed = m.icon.as_deref() == Some(path.as_str())
        || m.cover.as_deref() == Some(path.as_str())
        || m.screenshots.contains(&path)
        || m.ui.as_ref().is_some_and(|u| u.entry == path)
        || ui_dir
            .as_ref()
            .is_some_and(|d| path.starts_with(d.as_str()) && !path.ends_with(".sql"));
    if !exposed {
        return Err(Error::not_found().into());
    }
    // An interface runs with an opaque origin, so the browser sends no session cookie with what
    // it loads (scripts, styles, images). Those static files of the package are served to anyone
    // who knows the package checksum; everything else, the entry page included, needs a session.
    let interface_asset = ui_dir.as_ref().is_some_and(|d| path.starts_with(d.as_str()))
        && m.ui.as_ref().is_some_and(|u| u.entry != path)
        && !path.ends_with(".html");
    if !interface_asset {
        // A private package (a draft, ADR-0032) is visible to its author and administrators only.
        let Authed(ctx) = authed?;
        let mut tx = state.db.scoped(ctx.scope()).await?;
        catalog::package(&mut tx, &checksum).await?;
        tx.commit().await.map_err(db_err)?;
    }
    let bytes = pkg.file(&path).ok_or_else(Error::not_found)?.to_vec();
    let mut h = HeaderMap::new();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(&path)),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // Content-addressed: never changes.
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    if path.ends_with(".html") || path.ends_with(".js") || path.ends_with(".mjs") || path.ends_with(".css") {
        h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(UI_CSP));
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    } else {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
        );
    }
    if interface_asset {
        h.insert(
            header::HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("cross-origin"),
        );
    }
    Ok((h, bytes))
}

#[utoipa::path(post, operation_id = "addAppPackage", path = "/api/v1/admin/apps/packages", tag = "apps",
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "A .bragnan package"),
    responses((status = 201, body = VersionDto), (status = 400, body = Problem), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn add_package(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<VersionDto>)> {
    let trust = catalog::Trust {
        publisher_keys: state.cfg.apps.publisher_keys.clone(),
        allow_unsigned: state.cfg.apps.allow_unsigned,
    };
    let runtime = state.app_runtime()?;
    let p = catalog::add_package(
        &state.db,
        ctx.scope(),
        &runtime,
        &trust,
        &body,
        catalog::Source::Upload,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(version_dto(&p, None))))
}

#[utoipa::path(delete, operation_id = "removeAppPackage", path = "/api/v1/admin/apps/packages/{checksum}", tag = "apps",
    params(("checksum" = String, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn remove_package(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(checksum): Path<String>,
) -> ApiResult<StatusCode> {
    catalog::remove_package(&state.db, ctx.scope(), &checksum).await?;
    if let Ok(rt) = state.app_runtime() {
        rt.evict(&checksum);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct BlockBody {
    /// Exactly one of `app_id`, `checksum` (one version) or `signer` (a publisher key).
    pub app_id: Option<String>,
    pub checksum: Option<String>,
    pub signer: Option<String>,
    pub reason: String,
}

#[utoipa::path(post, operation_id = "blockApp", path = "/api/v1/admin/apps/blocks", tag = "apps",
    request_body = BlockBody,
    responses((status = 201, body = BlockDto), (status = 400, body = Problem), (status = 403, body = Problem)))]
pub async fn block(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<BlockBody>,
) -> ApiResult<(StatusCode, Json<BlockDto>)> {
    let target = match (body.app_id, body.checksum, body.signer) {
        (Some(a), None, None) => BlockTarget::App(a),
        (None, Some(c), None) => BlockTarget::Version(c),
        (None, None, Some(s)) => BlockTarget::Publisher(s),
        _ => return Err(Error::new(ErrorKind::BadRequest, "Block one app, version or publisher.").into()),
    };
    let b = catalog::block(&state.db, ctx.scope(), target, &body.reason).await?;
    Ok((
        StatusCode::CREATED,
        Json(BlockDto {
            id: b.id,
            app_id: b.app_id,
            checksum: b.checksum,
            signer: b.signer,
            reason: b.reason,
            created_at: b.created_at,
        }),
    ))
}

#[utoipa::path(delete, operation_id = "unblockApp", path = "/api/v1/admin/apps/blocks/{id}", tag = "apps",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn unblock(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    catalog::unblock(&state.db, ctx.scope(), id).await?;
    Ok(StatusCode::NO_CONTENT)
}
