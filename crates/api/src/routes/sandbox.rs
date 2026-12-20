//! The code sandbox's optional features, for instance administrators (ADR-0045): what the
//! controller can do, and which features are on. The assistant has no tool that reaches this.

use axum::{Json, extract::State};
use bragnan_agent::sandbox_features::{self as features, Features};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Scope, db_err};
use bragnan_sandbox::images::ImageState;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The features on now for `scope`'s requests: the administrators' choice, else the environment's.
pub(crate) async fn features_on(state: &AppState, scope: Scope) -> Result<Features, Error> {
    let initial = Features::from_config(&state.cfg);
    let on = features::read(&state.db, scope, initial).await?;
    // Without a sandbox, nothing of it is on.
    Ok(if state.sandbox.is_some() {
        on
    } else {
        Features::default()
    })
}

/// What the sandbox's controller can do, as it says.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxCapabilities)]
pub struct Capabilities {
    /// `gvisor`, or `container` when gVisor was refused (ADR-0044).
    pub isolation: String,
    /// Runs can be given network: the controller allows some hosts.
    pub network: bool,
    /// Browser sessions: the controller has the browser image.
    pub browser: bool,
    /// App builds work now: the controller has the build image on its host.
    pub builds: bool,
    /// The app build image, when the controller has one configured: downloaded when apps in Rust
    /// are turned on, removed when they are turned off.
    pub build_image: Option<BuildImage>,
    /// The workshop's image, when the controller has one configured and gVisor to run it: downloaded
    /// when the workshop is turned on, removed when it is turned off.
    pub workshop_image: Option<BuildImage>,
    /// The package registries installations in workshops reach.
    pub registries: Vec<String>,
    /// The sites runs with network may reach, as the controller allows them
    /// (`BRAGNAN_SANDBOX_EGRESS_ALLOW`, `_PRIVATE`): the most the instance's own list can allow.
    pub sites: Vec<String>,
}

/// Where an image of the sandbox pulled on demand stands.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxBuildImage)]
pub struct BuildImage {
    /// `absent`, `downloading`, `ready` or `failed`.
    pub state: String,
    /// Why the last download or removal failed, as the container engine said.
    pub error: Option<String>,
}

impl From<bragnan_sandbox::images::ImageStatus> for BuildImage {
    fn from(b: bragnan_sandbox::images::ImageStatus) -> Self {
        Self {
            state: match b.state {
                ImageState::Absent => "absent",
                ImageState::Downloading => "downloading",
                ImageState::Ready => "ready",
                ImageState::Failed => "failed",
            }
            .into(),
            error: b.error,
        }
    }
}

/// The code sandbox for administrators: whether it is set up, what its controller can do (absent
/// when it does not answer) and which features are on.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxSettings)]
pub struct SandboxDto {
    /// The sandbox is set up (`BRAGNAN_SANDBOX_URL`).
    pub configured: bool,
    pub controller: Option<Capabilities>,
    /// The features on now.
    pub features: Features,
    /// An administrator chose them; until then the environment's values apply.
    pub chosen: bool,
    /// The sites programs and the browser may reach, inside what the controller allows; `None`:
    /// everything the controller allows.
    pub sites: Option<Vec<String>>,
}

/// The sites programs and the browser may reach (ADR-0045).
#[derive(Deserialize, ToSchema)]
#[schema(as = SandboxSites)]
pub struct SitesBody {
    /// Host names, `*.domain`, `*`, or `host:port` for a service on the local network; at most
    /// 100. `null`: everything the sandbox's controller allows.
    pub sites: Option<Vec<String>>,
}

fn admin_only(ctx: &bragnan_identity::session::AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::Forbidden,
            "Only instance administrators can do this.",
        ))
    }
}

async fn view(state: &AppState, scope: Scope) -> Result<SandboxDto, Error> {
    let on = features_on(state, scope).await?;
    let mut tx = state.db.scoped(scope).await?;
    let chosen = features::chosen(&mut tx).await?;
    let sites = features::sites(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let health = match &state.sandbox {
        Some(c) => c.health().await.ok(),
        None => None,
    };
    let controller = health.map(|h| Capabilities {
        isolation: h.isolation,
        network: h.network,
        browser: h.browser,
        builds: h.builds,
        build_image: h.build_image.map(BuildImage::from),
        workshop_image: h.workshop_image.map(BuildImage::from),
        registries: h.registries,
        sites: h.sites,
    });
    Ok(SandboxDto {
        configured: state.sandbox.is_some(),
        controller,
        features: on,
        chosen,
        sites,
    })
}

#[utoipa::path(get, operation_id = "getSandboxSettings", path = "/api/v1/admin/sandbox", tag = "agent",
    responses((status = 200, body = SandboxDto), (status = 403, body = Problem)))]
pub async fn get_settings(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<SandboxDto>> {
    admin_only(&ctx)?;
    Ok(Json(view(&state, ctx.scope()).await?))
}

#[utoipa::path(put, operation_id = "setSandboxFeatures", path = "/api/v1/admin/sandbox", tag = "agent",
    request_body = Features,
    responses((status = 200, body = SandboxDto), (status = 400, body = Problem), (status = 403, body = Problem)))]
pub async fn set_features(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Features>,
) -> ApiResult<Json<SandboxDto>> {
    admin_only(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    features::set(&mut tx, ctx.scope(), req).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::warn!(
        internet = req.internet,
        browser = req.browser,
        app_builds = req.app_builds,
        workshop = req.workshop,
        "code sandbox features changed"
    );
    // The sandbox downloads or removes its images now rather than at the next hour.
    let second = time::OffsetDateTime::now_utc().unix_timestamp();
    let job = bragnan_queue::NewJob::new("default", features::BUILD_IMAGE_KIND, serde_json::json!({}))
        .idempotency_key(format!(
            "sandbox.build_image:{}:{}:{second}",
            req.app_builds, req.workshop
        ))
        .priority(5)
        .max_attempts(1);
    state.queue.enqueue(job).await?;
    Ok(Json(view(&state, ctx.scope()).await?))
}

#[utoipa::path(put, operation_id = "setSandboxSites", path = "/api/v1/admin/sandbox/sites", tag = "agent",
    request_body = SitesBody,
    responses((status = 200, body = SandboxDto), (status = 400, body = Problem), (status = 403, body = Problem)))]
pub async fn set_sites(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SitesBody>,
) -> ApiResult<Json<SandboxDto>> {
    admin_only(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let sites = features::set_sites(&mut tx, ctx.scope(), req.sites).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::warn!(sites = ?sites, "code sandbox sites changed");
    Ok(Json(view(&state, ctx.scope()).await?))
}
