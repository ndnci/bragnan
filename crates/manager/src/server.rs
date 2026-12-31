//! The manager's HTTP API, for Bragnan's API only: `GET /healthz`, and behind a bearer token
//! `GET /v1/status`, `GET /v1/use`, `POST /v1/jobs`, `GET /v1/jobs/log` and the terminals (`/v1/terminal`, ADR-0263).

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Mutex;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::install::{self, Install};
use crate::job::{self, StartError};
use crate::received::{Lost, Place};
use crate::terminal::{self, End, Part, Terminal, Terminals, Why};
use crate::usage::Usage;
use crate::{Order, Status, Use};

/// The end of the log is what explains a failure.
const LOG_TAIL: usize = 64 * 1024;

pub struct Manager {
    pub install: Install,
    pub token: Zeroizing<String>,
    /// One start at a time; the job's container is the real lock.
    pub starting: Mutex<()>,
    pub usage: Usage,
    pub reading_disk: Mutex<()>,
    pub terminals: Arc<Terminals>,
}

pub fn router(m: Arc<Manager>) -> Router {
    Router::new()
        .route("/v1/status", get(status))
        .route("/v1/use", get(used))
        .route("/v1/disk", get(held))
        .route("/v1/jobs", post(start))
        .route("/v1/jobs/log", get(log))
        .route("/v1/terminal", get(about_terminals).post(open_terminal))
        .route("/v1/terminal/{id}", get(show).delete(close))
        .route(
            "/v1/terminal/{id}/typed",
            post(typed).layer(DefaultBodyLimit::max(terminal::MOST_TYPED)),
        )
        .route("/v1/terminal/{id}/size", post(resize))
        .route(
            "/v1/terminal/{id}/files",
            post(receive).layer(DefaultBodyLimit::disable()),
        )
        .layer(axum::middleware::from_fn_with_state(m.clone(), with_token))
        .route("/healthz", get(|| async { StatusCode::OK }))
        .layer(DefaultBodyLimit::max(4096))
        .with_state(m)
}

async fn with_token(State(m): State<Arc<Manager>>, req: Request, next: Next) -> Response {
    let ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| bragnan_core::token::ct_eq(t.trim().as_bytes(), m.token.as_bytes()));
    if ok {
        next.run(req).await
    } else {
        problem(StatusCode::UNAUTHORIZED, "unauthorized")
    }
}

fn problem(status: StatusCode, detail: &str) -> Response {
    (status, Json(json!({ "detail": detail }))).into_response()
}

async fn status(State(m): State<Arc<Manager>>) -> Json<Status> {
    let (memory_bytes, memory_available_bytes, disk_free_bytes) = install::machine(&m.install.dir);
    Json(Status {
        components: m.install.components().await,
        memory_bytes,
        memory_available_bytes,
        disk_free_bytes,
        gvisor: install::has_gvisor(&m.install).await,
        backups_encrypted: m.install.setting("BACKUP_AGE_RECIPIENT").is_some(),
        tls: m
            .install
            .setting("COMPOSE_PROFILES")
            .is_some_and(|p| p.split(',').any(|p| p.trim() == "tls")),
        folder: m.install.dir.display().to_string(),
        folder_of_root: m.install.of_root(),
        backups_kept: m.install.backups_kept(),
        backups_kept_days: m.install.number("BACKUP_KEEP_DAYS"),
        backups_kept_gb: m.install.number("BACKUP_KEEP_GB"),
        backups: m.install.backups(),
        can_reboot: !install::rootless().await,
        memory: m.install.memory(memory_bytes),
        engine: Some(m.install.engine()),
        job: job::current(&m.install).await,
    })
}

async fn used(State(m): State<Arc<Manager>>) -> Json<Use> {
    let project = m.install.project();
    let read = m.usage.read(&m.install.dir, async |processors| {
        tokio::join!(
            install::containers(&project, processors),
            install::graphics_cards(&project)
        )
    });
    Json(read.await)
}

async fn held(State(m): State<Arc<Manager>>) -> Response {
    // One reading at a time: a second one would only slow the first down.
    let Ok(_one) = m.reading_disk.try_lock() else {
        return problem(StatusCode::CONFLICT, "already being read");
    };
    match crate::disk::held(&m.install).await {
        Ok(held) => Json(held).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "what Docker holds could not be read");
            problem(StatusCode::SERVICE_UNAVAILABLE, &e)
        }
    }
}

async fn start(State(m): State<Arc<Manager>>, body: axum::body::Bytes) -> Response {
    let Some(order) = Order::read(&body) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "unknown action");
    };
    if !order.action.is_well_formed() {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "not a version, a host name, a backup or a limit of memory",
        );
    }
    let _one = m.starting.lock().await;
    tracing::warn!(action = ?order.action, "job asked for");
    match job::start(&m.install, order).await {
        Ok(job) => (StatusCode::ACCEPTED, Json(job)).into_response(),
        Err(StartError::Busy) => problem(StatusCode::CONFLICT, "another job is running"),
        Err(StartError::Failed(e)) => {
            tracing::error!(error = %e, "the job could not start");
            problem(StatusCode::INTERNAL_SERVER_ERROR, &e)
        }
    }
}

async fn log(State(m): State<Arc<Manager>>) -> Response {
    match tokio::fs::read(job::log_file(&m.install)).await {
        Ok(bytes) => {
            let tail = &bytes[bytes.len().saturating_sub(LOG_TAIL)..];
            String::from_utf8_lossy(tail).into_owned().into_response()
        }
        Err(_) => String::new().into_response(),
    }
}

/// Which session asks: a terminal belongs to the one that opened it.
pub const OWNER: &str = "x-bragnan-session";

#[derive(Deserialize)]
struct Keep {
    /// How many seconds a code is good for.
    #[serde(default)]
    keep: u64,
}

async fn about_terminals(
    State(m): State<Arc<Manager>>,
    Query(code): Query<Keep>,
    headers: HeaderMap,
) -> Json<terminal::About> {
    let owner = headers
        .get(OWNER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    Json(m.terminals.about(owner, code.keep).await)
}

async fn open_terminal(State(m): State<Arc<Manager>>, Json(asked): Json<terminal::Open>) -> Response {
    match m.terminals.open(asked).await {
        Ok(opened) => (StatusCode::CREATED, Json(opened)).into_response(),
        Err(why) => {
            let status = match why {
                Why::Failed => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::CONFLICT,
            };
            (status, Json(json!({ "why": why }))).into_response()
        }
    }
}

fn mine(m: &Manager, id: Uuid, headers: &HeaderMap) -> Result<Arc<Terminal>, Response> {
    headers
        .get(OWNER)
        .and_then(|v| v.to_str().ok())
        .and_then(|owner| m.terminals.get(id, owner))
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "no such terminal"))
}

#[derive(Deserialize)]
struct After {
    #[serde(default)]
    after: u64,
}

/// What it shows, as it comes: the id of each event is its place, to go on from there after a lost connection.
async fn show(
    State(m): State<Arc<Manager>>,
    Path(id): Path<Uuid>,
    Query(from): Query<After>,
    headers: HeaderMap,
) -> Response {
    let mut viewer = match mine(&m, id, &headers) {
        Ok(t) => t.view(from.after),
        Err(no) => return no,
    };
    let stream = async_stream::stream! {
        while let Some(part) = viewer.read().await {
            yield Ok::<Event, Infallible>(match part {
                Part::Text(place, text) => Event::default().id(place.to_string()).event("text").data(STANDARD.encode(text)),
                Part::End(why) => {
                    let why = serde_json::to_value(why).unwrap_or_default();
                    Event::default().event("end").data(why.as_str().unwrap_or_default())
                }
            });
        }
    };
    // Also how the manager learns that nobody is there any more: what is sent to a closed connection fails.
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response()
}

async fn typed(
    State(m): State<Arc<Manager>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let terminal = match mine(&m, id, &headers) {
        Ok(t) => t,
        Err(no) => return no,
    };
    match terminal.write(&body).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => problem(StatusCode::CONFLICT, &e),
    }
}

#[derive(Deserialize)]
struct Resize {
    cols: u16,
    rows: u16,
}

async fn resize(
    State(m): State<Arc<Manager>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(to): Json<Resize>,
) -> Response {
    let terminal = match mine(&m, id, &headers) {
        Ok(t) => t,
        Err(no) => return no,
    };
    match terminal.resize(to.cols, to.rows).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => problem(StatusCode::CONFLICT, &e),
    }
}

#[derive(Deserialize)]
struct Sent {
    who: String,
    name: String,
    size: u64,
    #[serde(default)]
    place: Place,
}

async fn receive(
    State(m): State<Arc<Manager>>,
    Path(id): Path<Uuid>,
    Query(file): Query<Sent>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Response {
    let terminal = match mine(&m, id, &headers) {
        Ok(t) => t,
        Err(no) => return no,
    };
    let what = (file.name.as_str(), file.size, file.place);
    match m
        .terminals
        .receive(&terminal, &file.who, what, body.into_data_stream())
        .await
    {
        Ok(got) => (StatusCode::CREATED, Json(got)).into_response(),
        Err(lost) => {
            let status = match lost {
                Lost::Failed => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::CONFLICT,
            };
            (status, Json(json!({ "lost": lost }))).into_response()
        }
    }
}

async fn close(State(m): State<Arc<Manager>>, Path(id): Path<Uuid>, headers: HeaderMap) -> Response {
    match mine(&m, id, &headers) {
        Ok(t) => {
            t.close(End::Closed);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(no) => no,
    }
}
