//! Liveness/readiness probes. They expose no sensitive information (no versions of dependencies,
//! no hostnames, no error details).

use axum::{Json, extract::State, http::StatusCode};
use serde::Serialize;
use utoipa::ToSchema;

use crate::state::AppState;

#[derive(Serialize, ToSchema)]
pub struct Liveness {
    pub status: &'static str,
}

#[derive(Serialize, ToSchema)]
pub struct Readiness {
    pub status: &'static str,
    pub database: &'static str,
    pub migrations: &'static str,
}

#[utoipa::path(get, path = "/healthz", tag = "health", responses((status = 200, body = Liveness)))]
pub async fn liveness() -> Json<Liveness> {
    Json(Liveness { status: "ok" })
}

#[utoipa::path(get, path = "/readyz", tag = "health",
    responses((status = 200, body = Readiness), (status = 503, body = Readiness)))]
pub async fn readiness(State(state): State<AppState>) -> (StatusCode, Json<Readiness>) {
    let db_ok = state.db.ping().await;
    let migrations_ok = db_ok
        && state
            .db
            .migration_status()
            .await
            .map(|(_, pending)| pending.is_empty())
            .unwrap_or(false);
    let ready = db_ok && migrations_ok;
    (
        if ready {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(Readiness {
            status: if ready { "ready" } else { "not_ready" },
            database: if db_ok { "ok" } else { "unavailable" },
            migrations: if migrations_ok { "ok" } else { "pending" },
        }),
    )
}
