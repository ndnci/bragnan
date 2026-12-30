//! The manager's HTTP API, for Bragnan's API only: `GET /healthz`, and behind a bearer token
//! `GET /v1/status`, `GET /v1/use`, `POST /v1/jobs` and `GET /v1/jobs/log`.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::install::{self, Install};
use crate::job::{self, StartError};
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
}

pub fn router(m: Arc<Manager>) -> Router {
    Router::new()
        .route("/v1/status", get(status))
        .route("/v1/use", get(used))
        .route("/v1/disk", get(held))
        .route("/v1/jobs", post(start))
        .route("/v1/jobs/log", get(log))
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
