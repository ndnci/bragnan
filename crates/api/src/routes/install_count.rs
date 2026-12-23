//! The count of installations (ADR-0125): whether this one is counted, and exactly what it sends.

use axum::{Json, extract::State};
use bragnan_core::install_proof;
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
    /// The week it is for, as ISO 8601 writes it: `2026-W52`.
    pub week: String,
    /// What a calculation of a few seconds found for this number, this version and this week; null until
    /// the first message.
    pub proof: Option<i64>,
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
    let (id, sent_at, failed, week, proof): (
        Uuid,
        Option<OffsetDateTime>,
        Option<String>,
        Option<String>,
        Option<i64>,
    ) = sqlx::query_as("SELECT id, sent_at, failed, week, proof FROM install_count")
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)?;
    Ok(Json(InstallCountDto {
        on: state.cfg.install_count.on,
        address: state.cfg.install_count.url.clone(),
        sends: Sent {
            id,
            version: env!("CARGO_PKG_VERSION"),
            week: week.unwrap_or_else(|| install_proof::week(OffsetDateTime::now_utc())),
            proof,
        },
        sent_at,
        failed,
    }))
}
