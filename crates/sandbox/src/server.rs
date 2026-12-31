//! The controller's HTTP API, for the worker only: `GET /healthz`, and behind a bearer token
//! `POST /v1/runs`, sessions, workshops, and the images pulled on demand (`PUT /v1/images/browser`,
//! `/build` and `/workshop`), and `POST /v1/recheck`, which tries again an engine that started nothing
//! ([`crate::gate`]). A fixed number of runs at a time; the others wait briefly, then are told the sandbox
//! is busy.

use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use bragnan_core::blocks::{Blocked, Kind};
use serde_json::json;
use zeroize::Zeroizing;

use crate::docker::Docker;
use crate::kits::{Kits, Recipe};
use crate::limits::{Decided, Places, Report, Values};
use crate::runner::{self, Settings};
use crate::session::{MessageRequest, SessionError, SessionRequest, Sessions};
use crate::workshop::{OpenRequest, Workshops};
use crate::{RunError, RunRequest};

/// Largest request: the program and its inputs, base64-encoded.
const MAX_REQUEST: usize = 12 * 1024 * 1024;
/// How long what starts waits for a free place, when who asks does not say.
const QUEUE_WAIT: Duration = Duration::from_secs(30);
/// Says how many seconds to wait for a place: the client asks again by itself and tells people meanwhile.
pub(crate) const WAIT_HEADER: &str = "bragnan-wait";

pub struct Controller {
    pub docker: Docker,
    /// Replaced whole when a limit changes: what started keeps those it started with.
    settings: RwLock<Arc<Settings>>,
    limits: Mutex<Decided>,
    pub token: Zeroizing<String>,
    /// Runs and sessions in progress share these.
    pub slots: Places,
    pub sessions: Sessions,
    pub workshops: Workshops,
    pub kits: Kits,
}

impl Controller {
    /// `max_workshops` is how many workshops may be open at a time, beside the runs.
    pub fn new(
        docker: Docker,
        settings: Settings,
        token: Zeroizing<String>,
        max_runs: usize,
        max_workshops: usize,
    ) -> Self {
        Self {
            docker,
            settings: RwLock::new(Arc::new(settings)),
            limits: Mutex::default(),
            token,
            slots: Places::new(max_runs),
            sessions: Sessions::default(),
            workshops: Workshops::new(max_workshops),
            kits: Kits::default(),
        }
    }

    /// The same controller, whose limits are those decided: the binary's.
    pub fn limited(self, decided: Decided) -> Self {
        self.apply(&decided);
        *self.limits.lock().unwrap_or_else(PoisonError::into_inner) = decided;
        self
    }

    /// The settings of what starts now.
    pub fn settings(&self) -> Arc<Settings> {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn apply(&self, decided: &Decided) {
        let applied = Arc::new(decided.applied(&self.settings()));
        *self.settings.write().unwrap_or_else(PoisonError::into_inner) = applied;
        self.slots
            .resize(usize::try_from(decided.whole("runs")).unwrap_or(1));
        self.workshops
            .places
            .resize(usize::try_from(decided.whole("workshops")).unwrap_or(1));
    }

    /// What an administrator chose. The key of the one that is refused, when one is.
    fn choose(&self, chosen: Values) -> Result<Report, String> {
        let mut decided = self.limits.lock().unwrap_or_else(PoisonError::into_inner);
        decided.choose(chosen)?;
        self.apply(&decided);
        Ok(decided.report())
    }

    /// Every place is taken: how many there are, and how many this server could have.
    fn full(&self, kind: Kind) -> Response {
        let (key, count) = match kind {
            Kind::SandboxWorkshops => ("workshops", self.workshops.places.count()),
            _ => ("runs", self.slots.count()),
        };
        let recommended = self
            .limits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recommended(key);
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        let blocked = Blocked::new(kind).at(count, count).could_take(recommended);
        (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": RunError::Busy.to_string(), "blocked": blocked })),
        )
            .into_response()
    }

    /// What the sandbox may take of the server, for administrators.
    fn capacity(&self) -> crate::fit::Capacity {
        let s = self.settings();
        let w = s.workshop.as_ref();
        crate::fit::Capacity {
            runs: self.slots.count(),
            run_memory_mb: s.memory_bytes >> 20,
            browser_memory_mb: s.browser.as_ref().map_or(0, |b| b.memory_bytes >> 20),
            workshops: w.map_or(0, |_| self.workshops.places.count()),
            workshop_memory_mb: w.map_or(0, |w| w.memory_bytes >> 20),
            workshop_cpus: w.map_or(0.0, |w| w.nano_cpus as f64 / 1e9),
            workshop_disk_mb: w.map_or(0, |w| w.home_bytes >> 20),
        }
    }
}

pub fn router(c: Arc<Controller>) -> Router {
    // Idle and old sessions are closed in the background, as long as the controller lives.
    let weak = Arc::downgrade(&c);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(10));
        loop {
            tick.tick().await;
            let Some(c) = weak.upgrade() else { return };
            c.sessions.reap(&c.docker).await;
            c.workshops.reap(&c.docker, &c.settings(), &c.sessions).await;
        }
    });
    Router::new()
        .route("/healthz", get(health))
        .route("/v1/runs", post(run))
        .route("/v1/recheck", post(recheck))
        .route("/v1/limits", get(read_limits).put(choose_limits))
        .route("/v1/images/{which}", axum::routing::put(want_image))
        .route("/v1/workshops/{id}", get(workshop_usage).delete(delete_workshop))
        .route("/v1/workshops/{id}/open", post(open_workshop))
        .route("/v1/workshops/{id}/snapshots", post(snapshot_workshop))
        .route("/v1/workshops/{id}/restore", post(restore_workshop))
        .route("/v1/kits", get(kits_state).post(install_kit))
        .route("/v1/kits/space", get(kits_space))
        .route("/v1/kits/said", get(kits_said))
        .route("/v1/kits/{folder}", axum::routing::delete(remove_kit))
        .route("/v1/sessions", post(open_session))
        .route("/v1/sessions/{id}", axum::routing::delete(close_session))
        .route_layer(axum::middleware::from_fn(to_its_end))
        // Not to its end: it holds the session, and closing the session would wait for it.
        .route("/v1/sessions/{id}/messages", post(session_message))
        .layer(DefaultBodyLimit::max(MAX_REQUEST))
        .layer(axum::middleware::from_fn_with_state(c.clone(), not_from_runs))
        .with_state(c)
}

/// [`router`] for an address that anybody can reach: nothing is said to whoever has no token, not even how the
/// sandbox is doing.
pub fn router_for_strangers(c: Arc<Controller>) -> Router {
    router(c.clone()).layer(axum::middleware::from_fn_with_state(c, only_with_the_token))
}

async fn only_with_the_token(
    State(c): State<Arc<Controller>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if authorized(&c, req.headers()) {
        next.run(req).await
    } else {
        problem(StatusCode::UNAUTHORIZED, "unauthorized")
    }
}

/// Runs with network share a network with the controller: their requests are refused outright.
/// (The peer address is known when the router is served with connect info, as the binary does.)
async fn not_from_runs(
    State(c): State<Arc<Controller>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let peer = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|i| i.0.ip());
    if peer.is_some_and(|p| c.settings().from_a_run(p)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

/// Runs a request to its end even when who asked is gone: what it started, it also removes.
async fn to_its_end(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    tokio::spawn(next.run(req))
        .await
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn health(State(c): State<Arc<Controller>>) -> Response {
    let engine = c.docker.ping().await.is_ok();
    let status = if engine {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({
            "engine": engine,
            "ways_out": true,
            "starts": c.docker.gate.starts(),
            "off": c.docker.gate.off(),
            "isolation": c.settings().isolation(),
            "free_slots": c.slots.available(),
            "network": c.settings().egress.is_some(),
            "sites": c.settings().egress.as_ref().map(|e| e.rules.sites()).unwrap_or_default(),
            "browser": c.settings().browser.as_ref().is_some_and(|b| b.on_demand.ready()),
            "browser_image": c.settings().browser.as_ref().map(|b| b.on_demand.status()),
            "browsers": c.settings().browser.as_ref().map(|b| b.states()).unwrap_or_default(),
            "recommended_browser": c.settings().browser.as_ref().map(|b| b.recommended.clone()),
            // Builds work once the build image is on this host (it is pulled on demand).
            "builds": c.settings().builds.as_ref().is_some_and(|b| b.on_demand.ready()),
            "build_image": c.settings().builds.as_ref().map(|b| b.on_demand.status()),
            "workshop": c.settings().workshop.as_ref().is_some_and(|w| w.on_demand.ready()),
            "workshop_image": c.settings().workshop.as_ref().map(|w| w.on_demand.status()),
            "capacity": c.capacity(),
            "registries": c.settings().workshop.as_ref().map(|w| w.registries.rules.sites()).unwrap_or_default(),
        })),
    )
        .into_response()
}

/// Tries the engine again because an administrator asks, and says how it went.
async fn recheck(State(c): State<Arc<Controller>>, headers: HeaderMap) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    c.docker.gate.again();
    let starts = c.docker.gate.settled().await;
    for i in c.settings().images() {
        i.forget_failures();
    }
    Json(json!({ "starts": starts, "off": c.docker.gate.off() })).into_response()
}

/// Every limit: what it is worth, who decided it, and what this server recommends (ADR-0133).
async fn read_limits(State(c): State<Arc<Controller>>, headers: HeaderMap) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let report = c.limits.lock().unwrap_or_else(PoisonError::into_inner).report();
    Json(report).into_response()
}

/// Those an administrator chose in the app, all of them: the others follow the server. They apply to what
/// starts next.
async fn choose_limits(
    State(c): State<Arc<Controller>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(chosen) = serde_json::from_slice::<Values>(&body) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "The request is not valid.");
    };
    match c.choose(chosen) {
        Ok(report) => Json(report).into_response(),
        Err(key) => problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{key} is out of range"),
        ),
    }
}

/// Whether the image of a feature should be on this host (ADR-0045): pulled in the background when
/// the feature is turned on, removed when it is turned off.
#[derive(serde::Deserialize)]
struct WantImage {
    on: bool,
    /// Somebody asks, now: a pull that failed is tried again whatever it did before.
    #[serde(default)]
    again: bool,
}

async fn want_image(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(which): axum::extract::Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(req) = serde_json::from_slice::<WantImage>(&body) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "The request is not valid.");
    };
    let s = c.settings();
    let image = match which.as_str() {
        "browser" => s.browser.as_ref().map(|b| &b.on_demand),
        "build" => s.builds.as_ref().map(|b| &b.on_demand),
        "workshop" => s.workshop.as_ref().map(|w| &w.on_demand),
        other => other
            .strip_prefix("browser-")
            .and_then(|id| s.browser.as_ref().and_then(|b| b.of(Some(id)))),
    };
    let Some(image) = image else {
        return problem(StatusCode::NOT_FOUND, "This sandbox has no such image.");
    };
    if req.again {
        image.forget_failures();
    }
    if which == "workshop" && !req.on {
        // Their containers use the image; the homes stay.
        c.workshops.close_all(&c.docker, &c.sessions).await;
    }
    Json(image.want(&c.docker, req.on).await).into_response()
}

async fn open_workshop(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(id): axum::extract::Path<uuid::Uuid>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(req) = serde_json::from_slice::<OpenRequest>(&body) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "The request is not valid.");
    };
    match c
        .workshops
        .open(
            &c.docker,
            &c.settings(),
            &c.sessions,
            id,
            &req,
            patience(&headers),
        )
        .await
    {
        Err(RunError::Busy) => c.full(Kind::SandboxWorkshops),
        Ok(session) => {
            tracing::info!(reach = ?req.reach, "workshop open");
            Json(json!({ "id": session })).into_response()
        }
        Err(e) => run_error(&e),
    }
}

async fn workshop_usage(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(id): axum::extract::Path<uuid::Uuid>,
    headers: HeaderMap,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    match c.workshops.usage(&c.docker, &c.settings(), id).await {
        Ok(usage) => Json(usage).into_response(),
        Err(e) => run_error(&e),
    }
}

#[derive(serde::Deserialize)]
struct SnapshotName {
    name: String,
}

async fn snapshot_workshop(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(id): axum::extract::Path<uuid::Uuid>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(req) = serde_json::from_slice::<SnapshotName>(&body) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "The request is not valid.");
    };
    done(
        c.workshops
            .snapshot(&c.docker, &c.settings(), &c.sessions, id, &req.name)
            .await,
    )
}

async fn restore_workshop(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(id): axum::extract::Path<uuid::Uuid>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(req) = serde_json::from_slice::<SnapshotName>(&body) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "The request is not valid.");
    };
    done(
        c.workshops
            .restore(&c.docker, &c.settings(), &c.sessions, id, &req.name)
            .await,
    )
}

async fn delete_workshop(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(id): axum::extract::Path<uuid::Uuid>,
    headers: HeaderMap,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    done(c.workshops.delete(&c.docker, &c.sessions, id).await)
}

async fn kits_state(State(c): State<Arc<Controller>>, headers: HeaderMap) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    match c.kits.state(&c.docker, &c.settings()).await {
        Ok(state) => Json(state).into_response(),
        Err(e) => run_error(&e),
    }
}

async fn kits_space(State(c): State<Arc<Controller>>, headers: HeaderMap) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    match c.kits.free(&c.docker, &c.settings()).await {
        Ok(space) => Json(space).into_response(),
        Err(e) => run_error(&e),
    }
}

/// What an installation has written so far. No container is started and nothing is measured for it.
async fn kits_said(State(c): State<Arc<Controller>>, headers: HeaderMap) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    Json(c.kits.said()).into_response()
}

/// Starts installing a kit: answers at once, and the state says when it ends.
async fn install_kit(
    State(c): State<Arc<Controller>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(recipe) = serde_json::from_slice::<Recipe>(&body) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The request is not a valid kit.",
        );
    };
    match c.kits.install(&c.docker, &c.settings(), recipe).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => run_error(&e),
    }
}

async fn remove_kit(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(folder): axum::extract::Path<String>,
    headers: HeaderMap,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    done(c.kits.remove(&c.docker, &c.settings(), &folder).await)
}

fn done(result: Result<(), RunError>) -> Response {
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => run_error(&e),
    }
}

/// How long this request waits for a place.
fn patience(headers: &HeaderMap) -> Duration {
    headers
        .get(WAIT_HEADER)
        .and_then(|v| v.to_str().ok()?.parse().ok())
        .map_or(QUEUE_WAIT, |secs| Duration::from_secs(secs).min(QUEUE_WAIT))
}

fn problem(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn authorized(c: &Controller, headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| bragnan_core::token::ct_eq(t.trim().as_bytes(), c.token.as_bytes()))
}

async fn run(State(c): State<Arc<Controller>>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(req) = serde_json::from_slice::<RunRequest>(&body) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The request is not a valid run.",
        );
    };
    let Ok(Ok(_permit)) = tokio::time::timeout(patience(&headers), c.slots.semaphore().acquire()).await
    else {
        return c.full(Kind::SandboxPrograms);
    };
    match runner::run(&c.docker, &c.settings(), &req).await {
        Ok(r) => {
            tracing::info!(
                language = req.language.as_str(),
                outcome = ?r.outcome,
                exit_code = ?r.exit_code,
                duration_ms = r.duration_ms,
                "sandbox run"
            );
            Json(r).into_response()
        }
        Err(e) => run_error(&e),
    }
}

fn run_error(e: &RunError) -> Response {
    match e {
        RunError::Invalid(_) => problem(StatusCode::UNPROCESSABLE_ENTITY, &e.to_string()),
        RunError::Busy => problem(StatusCode::TOO_MANY_REQUESTS, &e.to_string()),
        RunError::Failed => problem(StatusCode::BAD_GATEWAY, &e.to_string()),
        // Said apart: another machine may be asked (ADR-0209).
        RunError::NotStarted => problem(StatusCode::SERVICE_UNAVAILABLE, &e.to_string()),
    }
}

fn session_error(e: &SessionError) -> Response {
    match e {
        SessionError::Run(r) => run_error(r),
        SessionError::NotFound => problem(StatusCode::NOT_FOUND, &e.to_string()),
        SessionError::Timeout => problem(StatusCode::GATEWAY_TIMEOUT, &e.to_string()),
    }
}

async fn open_session(
    State(c): State<Arc<Controller>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(req) = serde_json::from_slice::<SessionRequest>(&body) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The request is not a valid session.",
        );
    };
    match c
        .sessions
        .open(
            &c.docker,
            &c.settings(),
            c.slots.semaphore(),
            &req,
            patience(&headers),
        )
        .await
    {
        Ok(id) => {
            // The command may name a package; its arguments and environment may hold secrets.
            tracing::info!(network = req.network, "sandbox session opened");
            Json(json!({ "id": id })).into_response()
        }
        Err(RunError::Busy) => c.full(Kind::SandboxPrograms),
        Err(e) => run_error(&e),
    }
}

async fn session_message(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(req) = serde_json::from_slice::<MessageRequest>(&body) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The request is not a valid message.",
        );
    };
    match c.sessions.message(&id, &req).await {
        Ok(reply) => Json(reply).into_response(),
        Err(e) => session_error(&e),
    }
}

async fn close_session(
    State(c): State<Arc<Controller>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    headers: HeaderMap,
) -> Response {
    if !authorized(&c, &headers) {
        return problem(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    match c.sessions.close(&c.docker, &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => session_error(&e),
    }
}
