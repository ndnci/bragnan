//! The count of installations (ADR-0125): whether this one is counted, and exactly what it sends.

use axum::{Json, extract::State};
use bragnan_db::{db_err, sqlx};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// What leaves, and nothing else.
#[derive(Debug, Serialize, ToSchema)]
#[schema(as = InstallCountSent)]
pub struct Sent {
    /// Drawn at random for this only; another one is drawn when an administrator says no.
    pub id: Uuid,
    pub version: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = InstallCount)]
pub struct InstallCountDto {
    /// What an administrator answered; null as long as nobody did, and nothing is sent then.
    pub on: Option<bool>,
    /// Where it goes. Null when this instance cannot be counted: a build of one's own, a demo, or one
    /// that a hosting service runs.
    pub address: Option<String>,
    pub sends: Sent,
    #[serde(with = "time::serde::rfc3339::option")]
    pub sent_at: Option<OffsetDateTime>,
    /// Why the last try did not arrive: `unreachable` or `refused`.
    pub failed: Option<String>,
}

#[utoipa::path(get, operation_id = "getInstallCount", path = "/api/v1/admin/install-count", tag = "health",
    responses((status = 200, body = InstallCountDto), (status = 403, body = Problem)))]
pub async fn get_install_count(State(state): State<AppState>, _: Authed) -> ApiResult<Json<InstallCountDto>> {
    let (id, sent_at, failed): (Uuid, Option<OffsetDateTime>, Option<String>) =
        sqlx::query_as("SELECT id, sent_at, failed FROM install_count")
            .fetch_one(state.db.system())
            .await
            .map_err(db_err)?;
    Ok(Json(InstallCountDto {
        on: state.cfg.install_count.on,
        address: state.cfg.install_count.url.clone(),
        sends: Sent {
            id,
            version: env!("CARGO_PKG_VERSION"),
        },
        sent_at,
        failed,
    }))
}
