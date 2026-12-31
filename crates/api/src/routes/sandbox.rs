//! The code sandbox's optional features, for instance administrators (ADR-0045): what the
//! controller can do, and which features are on. An assistant may ask for one that is off, and only an
//! administrator's answer turns it on (ADR-0091).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::browser_sessions as sessions;
use bragnan_agent::feature_requests::{self as requests, Feature, Here, Request, Setup};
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

/// What is on for this instance, the sandbox and the rest.
fn here(state: &AppState, features: Features) -> Here {
    Here {
        features,
        sandbox: state.sandbox.is_some(),
        setup: Setup::new(&state.cfg, &state.chats),
    }
}

/// What the sandbox's controller can do, as it says.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxCapabilities)]
pub struct Capabilities {
    /// `gvisor`, or `container` when gVisor was refused (ADR-0044).
    pub isolation: String,
    /// Runs can be given network: the controller allows some hosts.
    pub network: bool,
    /// Browser sessions work now: the controller has the browser image on its host.
    pub browser: bool,
    /// The browser's image, when the controller has one configured: downloaded when the browser is
    /// turned on, removed when it is turned off.
    pub browser_image: Option<BuildImage>,
    /// The browsers there are to choose from (ADR-0153); none when the sandbox has an image of the
    /// administrator's own.
    pub browsers: Vec<BrowserEngine>,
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
    /// What the sandbox may take of the server (ADR-0091).
    pub capacity: Option<Capacity>,
}

/// One of the browsers the assistant can have (ADR-0153). Chosen with the setting `browser_engine`.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxBrowserEngine)]
pub struct BrowserEngine {
    /// `full`, `light`, `chrome`, `text` or `own`.
    pub id: String,
    /// The program, by its own name.
    pub browser: String,
    /// Pages can be watched, photographed and taken over.
    pub draws: bool,
    /// The memory it took at most on the pages it was measured with.
    pub memory_mb: i64,
    /// What its image takes on the disk.
    pub disk_mb: i64,
    /// Its image is made on this server, with what it downloads from its makers.
    pub made_here: bool,
    /// It runs elsewhere, at an address an administrator gives (ADR-0154).
    pub remote: bool,
    /// For that one, the host and the port of its address, once it has one: the rest may be a key.
    pub place: Option<String>,
    /// It can leave out the marks of a program that drives it (ADR-0155).
    pub camouflage: bool,
    /// The one for this server.
    pub recommended: bool,
    /// The one in use while the browser is on.
    pub used: bool,
    /// The one the helpers of a request have, when it is not that of their request (ADR-0161).
    pub helpers: bool,
    pub image: BuildImage,
}

fn browsers(
    health: &bragnan_sandbox::client::Health,
    sandbox: &bragnan_sandbox::client::SandboxClient,
) -> Vec<BrowserEngine> {
    let used = health.engine(sandbox.engine()).map(|e| e.id.as_str());
    let helpers = sandbox.engine_of_helpers(health).map(|e| e.id.as_str());
    bragnan_core::browser_engines::all()
        .iter()
        .filter_map(|e| {
            Some(BrowserEngine {
                id: e.id.clone(),
                browser: e.browser.clone(),
                draws: e.draws,
                memory_mb: e.memory_mb,
                disk_mb: e.disk_mb,
                made_here: e.made_here,
                remote: e.remote,
                camouflage: e.camouflage,
                place: e
                    .remote
                    .then(|| sandbox.own_browser())
                    .flatten()
                    .map(|a| a.place()),
                recommended: health.recommended_browser.as_deref() == Some(e.id.as_str()),
                used: used == Some(e.id.as_str()),
                helpers: helpers == Some(e.id.as_str()),
                image: health.browsers.get(&e.id)?.clone().into(),
            })
        })
        .collect()
}

/// What the assistant's browser is, and what a site sees of it.
#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = SandboxBrowserSeen)]
pub struct BrowserSeen {
    pub name: String,
    pub version: String,
    pub user_agent: String,
    pub language: String,
    pub time_zone: String,
    /// It says that a program drives it, as the standard asks.
    pub automated: bool,
    /// How long it took to start, in milliseconds.
    #[serde(default)]
    pub started_ms: u64,
}

/// Starts the browser in use, asks it what a site would see, and closes it. It opens no site.
#[utoipa::path(post, operation_id = "trySandboxBrowser", path = "/api/v1/admin/sandbox/browser/try", tag = "agent",
    responses((status = 200, body = BrowserSeen), (status = 403, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn try_browser(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<BrowserSeen>> {
    ctx.require(bragnan_core::access::Capability::Server)?;
    let sandbox = match &state.sandbox {
        Some(s) if features_on(&state, ctx.scope()).await?.browser => s,
        _ => return Err(Error::new(ErrorKind::Conflict, "The browser is off.").into()),
    };
    let from = std::time::Instant::now();
    let session = sandbox
        .open_session(&bragnan_sandbox::session::SessionRequest {
            command: Vec::new(),
            env: Default::default(),
            network: sandbox.browses_elsewhere(),
            allow: None,
            out: None,
            browser: true,
            engine: None,
            own: None,
            call: false,
        })
        .await?;
    let wait = std::time::Duration::from_secs(60);
    let answer = sessions::command(&session, "about", serde_json::json!({}), wait).await;
    let started_ms = u64::try_from(from.elapsed().as_millis()).unwrap_or(u64::MAX);
    session.close().await;
    let seen: Option<BrowserSeen> = answer.ok().and_then(|v| serde_json::from_value(v).ok());
    let failed = || {
        Error::new(
            ErrorKind::Unavailable,
            "The browser started and did not say what it is.",
        )
    };
    Ok(Json(BrowserSeen {
        started_ms,
        ..seen.ok_or_else(failed)?
    }))
}

/// What the sandbox may take of the server: limits that follow its memory and processors until they
/// are set, never memory kept aside.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxCapacity)]
pub struct Capacity {
    /// Programs and browsers at the same time.
    pub runs: usize,
    pub run_memory_mb: i64,
    pub browser_memory_mb: i64,
    /// Workshops open at the same time.
    pub workshops: usize,
    pub workshop_memory_mb: i64,
    pub workshop_cpus: f64,
    /// What each person's workshop may hold.
    pub workshop_disk_mb: u64,
}

impl From<bragnan_sandbox::fit::Capacity> for Capacity {
    fn from(c: bragnan_sandbox::fit::Capacity) -> Self {
        Self {
            runs: c.runs,
            run_memory_mb: c.run_memory_mb,
            browser_memory_mb: c.browser_memory_mb,
            workshops: c.workshops,
            workshop_memory_mb: c.workshop_memory_mb,
            workshop_cpus: c.workshop_cpus,
            workshop_disk_mb: c.workshop_disk_mb,
        }
    }
}

/// The limits of the sandbox on this server (ADR-0133). They are changed as settings of the instance:
/// `sandbox_programs`, `sandbox_workshops` and `sandbox_builds`.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxLimits)]
pub struct Limits {
    /// What the server has.
    pub memory_mb: i64,
    pub cpus: f64,
    pub limits: Vec<LimitDto>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SandboxLimit)]
pub struct LimitDto {
    /// The field of the setting it is.
    pub key: String,
    /// What applies now.
    pub value: f64,
    pub source: LimitSource,
    /// What this server is given when nobody chose.
    pub recommended: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SandboxLimitSource)]
pub enum LimitSource {
    /// It follows the server.
    Auto,
    /// Set in the app.
    App,
    /// Set on the server, in the sandbox's environment: not changed here.
    Environment,
}

impl From<bragnan_sandbox::limits::Report> for Limits {
    fn from(r: bragnan_sandbox::limits::Report) -> Self {
        use bragnan_sandbox::limits::Source;
        Self {
            memory_mb: r.memory_mb,
            cpus: r.cpus,
            limits: r
                .limits
                .into_iter()
                .map(|l| LimitDto {
                    key: l.key,
                    value: l.value,
                    source: match l.source {
                        Source::Auto => LimitSource::Auto,
                        Source::App => LimitSource::App,
                        Source::Environment => LimitSource::Environment,
                    },
                    recommended: l.recommended,
                    min: l.min,
                    max: l.max,
                })
                .collect(),
        }
    }
}

/// Where an image of the sandbox pulled on demand stands.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxBuildImage)]
pub struct BuildImage {
    /// `absent`, `downloading`, `ready`, `failed` or `no_room` (the server's disk is nearly full).
    pub state: String,
    /// Why the last download or removal failed, as the container engine said.
    pub error: Option<String>,
    /// How far its download is, while the engine says it.
    pub pull: Option<BuildImagePull>,
}

/// Where the download of an image is.
#[derive(Serialize, ToSchema)]
#[schema(as = SandboxImagePull)]
pub struct BuildImagePull {
    pub received_bytes: u64,
    /// The parts of the image, and those that are in place.
    pub parts: u32,
    pub parts_done: u32,
    pub percent: u8,
}

impl From<bragnan_sandbox::images::ImageStatus> for BuildImage {
    fn from(b: bragnan_sandbox::images::ImageStatus) -> Self {
        Self {
            state: match b.state {
                ImageState::Absent => "absent",
                ImageState::Downloading => "downloading",
                ImageState::Ready => "ready",
                ImageState::Failed => "failed",
                ImageState::NoRoom => "no_room",
            }
            .into(),
            error: b.error,
            pull: b.pull.map(|p| BuildImagePull {
                received_bytes: p.received_bytes,
                parts: p.parts,
                parts_done: p.parts_done,
                percent: p.percent,
            }),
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
    /// Its limits; absent when its controller does not answer, or is of an earlier version.
    pub limits: Option<Limits>,
}

/// The sites programs and the browser may reach (ADR-0045).
#[derive(Deserialize, ToSchema)]
#[schema(as = SandboxSites)]
pub struct SitesBody {
    /// Host names, `*.domain`, `*`, or `host:port` for a service on the local network; at most
    /// 100. `null`: everything the sandbox's controller allows.
    pub sites: Option<Vec<String>>,
}

async fn view(state: &AppState, scope: Scope) -> Result<SandboxDto, Error> {
    let on = features_on(state, scope).await?;
    let mut tx = state.db.scoped(scope).await?;
    let chosen = features::chosen(&mut tx).await?;
    let sites = features::sites(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let (health, limits) = match &state.sandbox {
        Some(c) => {
            let (health, limits) = tokio::join!(c.health(), c.limits());
            (health.ok(), limits.ok().flatten().map(Limits::from))
        }
        None => (None, None),
    };
    let controller = health.map(|h| Capabilities {
        browsers: state
            .sandbox
            .as_ref()
            .map(|s| browsers(&h, s))
            .unwrap_or_default(),
        isolation: h.isolation,
        network: h.network,
        browser: h.browser,
        browser_image: h.browser_image.map(BuildImage::from),
        capacity: h.capacity.map(Capacity::from),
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
        limits,
    })
}

#[utoipa::path(get, operation_id = "getSandboxSettings", path = "/api/v1/admin/sandbox", tag = "agent",
    responses((status = 200, body = SandboxDto), (status = 403, body = Problem)))]
pub async fn get_settings(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<SandboxDto>> {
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
    apply(&state, ctx.scope(), req).await?;
    Ok(Json(view(&state, ctx.scope()).await?))
}

/// Turns the features on or off, answers the requests that waited for one, and has the sandbox
/// follow.
pub(super) async fn apply(state: &AppState, scope: Scope, req: Features) -> Result<(), Error> {
    let mut tx = state.db.scoped(scope).await?;
    features::set(&mut tx, scope, req).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::warn!(
        internet = req.internet,
        browser = req.browser,
        app_builds = req.app_builds,
        workshop = req.workshop,
        "code sandbox features changed"
    );
    requests::settle(&state.db, Some(scope), &here(state, req)).await?;
    follow_images(state, req).await?;
    Ok(())
}

/// The sandbox downloads or removes its images now rather than at the next hour.
async fn follow_images(state: &AppState, on: Features) -> Result<(), Error> {
    let second = time::OffsetDateTime::now_utc().unix_timestamp();
    let job = bragnan_queue::NewJob::new(
        "default",
        features::BUILD_IMAGE_KIND,
        serde_json::json!({ "again": true }),
    )
    .idempotency_key(format!(
        "sandbox.build_image:{}:{}:{}:{second}",
        on.browser, on.app_builds, on.workshop
    ))
    .priority(5)
    .max_attempts(1);
    state.queue.enqueue(job).await?;
    Ok(())
}

/// The same once another browser was chosen (ADR-0153).
pub(super) async fn follow_browser(state: &AppState, scope: Scope) -> Result<(), Error> {
    follow_images(state, features_on(state, scope).await?).await
}

/// The requests for a feature that nobody answered yet: one's own, everyone's for an administrator.
#[utoipa::path(get, operation_id = "listFeatureRequests", path = "/api/v1/feature-requests", tag = "agent",
    responses((status = 200, body = Vec<Request>)))]
pub async fn list_requests(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<Request>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = requests::pending(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

/// Asking the administrators for a feature that is off.
#[derive(Deserialize, ToSchema)]
#[schema(as = NewFeatureRequest)]
pub struct AskBody {
    pub feature: Feature,
    /// What it is for, at most 500 characters.
    #[serde(default)]
    pub note: String,
}

#[utoipa::path(post, operation_id = "requestFeature", path = "/api/v1/feature-requests", tag = "agent",
    request_body = AskBody,
    responses((status = 201, body = Vec<Request>), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn ask(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<AskBody>,
) -> ApiResult<(StatusCode, Json<Vec<Request>>)> {
    if req.note.chars().count() > requests::MAX_NOTE {
        return Err(Error::field("note", "too_long").into());
    }
    let on = features_on(&state, ctx.scope()).await?;
    if req.feature.is_on(&here(&state, on)) {
        return Err(Error::new(ErrorKind::Conflict, "This feature is already on.").into());
    }
    requests::ask(&state.db, ctx.scope(), req.feature, &req.note).await?;
    let Json(all) = list_requests(State(state), Authed(ctx)).await?;
    Ok((StatusCode::CREATED, Json(all)))
}

/// An administrator's answer to everyone who asked for a feature.
#[derive(Deserialize, ToSchema)]
#[schema(as = FeatureAnswer)]
pub struct AnswerBody {
    /// Turn it on for everyone, or leave it off. For what is set up on a screen (the web search, a chat
    /// app…), says that it is there now.
    pub accept: bool,
}

#[utoipa::path(post, operation_id = "answerFeatureRequests", path = "/api/v1/admin/sandbox/requests/{feature}",
    tag = "agent", params(("feature" = Feature, Path)), request_body = AnswerBody,
    responses((status = 200, body = SandboxDto), (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn answer(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(feature): Path<Feature>,
    Json(req): Json<AnswerBody>,
) -> ApiResult<Json<SandboxDto>> {
    settle(&state, ctx.scope(), feature, req.accept).await?;
    Ok(Json(view(&state, ctx.scope()).await?))
}

/// Answers everyone who asked for a feature, and turns it on when that is all it takes.
pub(super) async fn settle(
    state: &AppState,
    scope: Scope,
    feature: Feature,
    accept: bool,
) -> Result<(), Error> {
    if !accept {
        return requests::decline(&state.db, scope, feature).await;
    }
    if feature.set_up_in().is_some() {
        // Those that can be seen to work have to; a chat app or a kit is one among many.
        if !matches!(feature, Feature::ChatApp | Feature::Kit) && !is_on(state, scope, feature).await? {
            let why = "Set it up on its screen first.";
            return Err(Error::new(ErrorKind::Conflict, why));
        }
        return requests::done(&state.db, scope, feature).await;
    }
    let Some(sandbox) = state.sandbox.as_ref() else {
        let why = "The code sandbox is installed in Administration, Server.";
        return Err(Error::new(ErrorKind::Conflict, why));
    };
    if let Some(why) = feature.impossible(&sandbox.health().await?) {
        return Err(Error::new(ErrorKind::Conflict, why));
    }
    let initial = Features::from_config(&state.cfg);
    requests::turn_on(&state.db, scope, feature, initial, sandbox).await?;
    Ok(())
}

pub(super) async fn is_on(state: &AppState, scope: Scope, feature: Feature) -> Result<bool, Error> {
    if feature.creates().is_some() {
        let mut tx = state.db.scoped(scope).await?;
        let there = requests::created(&mut tx, feature, true).await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(there);
    }
    let on = features_on(state, scope).await?;
    Ok(feature.is_on(&here(state, on)))
}

#[utoipa::path(put, operation_id = "setSandboxSites", path = "/api/v1/admin/sandbox/sites", tag = "agent",
    request_body = SitesBody,
    responses((status = 200, body = SandboxDto), (status = 400, body = Problem), (status = 403, body = Problem)))]
pub async fn set_sites(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SitesBody>,
) -> ApiResult<Json<SandboxDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let sites = features::set_sites(&mut tx, ctx.scope(), req.sites).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::warn!(sites = ?sites, "code sandbox sites changed");
    Ok(Json(view(&state, ctx.scope()).await?))
}
