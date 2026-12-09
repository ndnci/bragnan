//! The controller's HTTP API, for the worker only: `GET /healthz` and `POST /v1/runs`, the latter
//! behind a bearer token. A fixed number of runs at a time; the others wait briefly, then are told
//! the sandbox is busy.

use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

use crate::docker::Docker;
use crate::runner::{self, Settings};
use crate::{RunError, RunRequest};

/// Largest request: the program and its inputs, base64-encoded.
const MAX_REQUEST: usize = 12 * 1024 * 1024;
/// How long a run waits for a free slot.
const QUEUE_WAIT: Duration = Duration::from_secs(30);

pub struct Controller {
    pub docker: Docker,
    pub settings: Settings,
    pub token: Zeroizing<String>,
    pub slots: Semaphore,
}

pub fn router(c: Arc<Controller>) -> Router {
    Router::new()
        .route("/healthz", get(health))
        .route("/v1/runs", post(run))
        .layer(DefaultBodyLimit::max(MAX_REQUEST))
        .layer(axum::middleware::from_fn_with_state(c.clone(), not_from_runs))
        .with_state(c)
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
    if let (Some(peer), Some(egress)) = (peer, &c.settings.egress)
        && egress.subnets.contains(peer)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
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
            "isolation": c.settings.isolation(),
            "free_slots": c.slots.available_permits(),
            "network": c.settings.egress.is_some(),
        })),
    )
        .into_response()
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
    let Ok(Ok(_permit)) = tokio::time::timeout(QUEUE_WAIT, c.slots.acquire()).await else {
        return problem(StatusCode::TOO_MANY_REQUESTS, &RunError::Busy.to_string());
    };
    match runner::run(&c.docker, &c.settings, &req).await {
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
        Err(e @ RunError::Invalid(_)) => problem(StatusCode::UNPROCESSABLE_ENTITY, &e.to_string()),
        Err(e @ RunError::Busy) => problem(StatusCode::TOO_MANY_REQUESTS, &e.to_string()),
        Err(e @ RunError::Failed) => problem(StatusCode::BAD_GATEWAY, &e.to_string()),
    }
}
