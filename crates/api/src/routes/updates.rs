//! Updates (H-003): what the last check of the signed release manifest found, and "check now".
//! Administrators only. Nothing is installed from here; on a self-hosting platform, see `platform`.

use std::collections::BTreeMap;

use axum::{Json, extract::State, http::StatusCode};
use bragnan_core::Error;
use bragnan_db::{db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Same names as the worker's `updates` module: the queue and job that check the manifest.
const QUEUE: &str = "maintenance";
const KIND: &str = "updates.check";

#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = Release)]
pub struct ReleaseDto {
    pub version: String,
    pub channel: String,
    #[schema(format = Date)]
    pub date: String,
    /// Release notes by language (`en`, `fr`, …), plain text.
    pub notes: BTreeMap<String, String>,
    /// Image digests (`sha256:…`) by image (`server`, `web`).
    pub images: BTreeMap<String, String>,
    pub url: Option<String>,
    /// `safe`: the previous version can run on the updated database. `restore`: going back means
    /// restoring the backup made before updating.
    pub rollback: String,
    pub breaking: bool,
}

#[derive(Serialize, ToSchema)]
pub struct UpdatesDto {
    /// Whether update checks are set up (`BRAGNAN_UPDATE_MANIFEST_URL`).
    pub enabled: bool,
    pub current_version: &'static str,
    pub channel: Option<String>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub checked_at: Option<String>,
    /// Why the last check failed: `unreachable`, `bad_signature` or `invalid_manifest`.
    pub error: Option<String>,
    /// Releases newer than this one, newest first, from the last verified manifest.
    pub releases: Vec<ReleaseDto>,
}

fn admin_only(ctx: &bragnan_identity::session::AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

/// The releases offered now, from the last verified manifest.
pub(crate) async fn offered(state: &AppState) -> Result<Vec<ReleaseDto>, Error> {
    // Releases found before checks were turned off are not offered any more.
    if state.cfg.updates.is_none() {
        return Ok(Vec::new());
    }
    let releases: Value = sqlx::query_scalar("SELECT releases FROM update_status")
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)?;
    Ok(serde_json::from_value(releases).unwrap_or_default())
}

#[utoipa::path(get, operation_id = "getUpdates", path = "/api/v1/admin/updates", tag = "health",
    responses((status = 200, body = UpdatesDto), (status = 403, body = Problem)))]
pub async fn status(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<UpdatesDto>> {
    admin_only(&ctx)?;
    let (checked_at, error): (Option<OffsetDateTime>, Option<String>) =
        sqlx::query_as("SELECT checked_at, error FROM update_status")
            .fetch_one(state.db.system())
            .await
            .map_err(db_err)?;
    Ok(Json(UpdatesDto {
        enabled: state.cfg.updates.is_some(),
        current_version: env!("CARGO_PKG_VERSION"),
        channel: state.cfg.updates.as_ref().map(|u| u.channel.clone()),
        checked_at: checked_at.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok()),
        error,
        releases: offered(&state).await?,
    }))
}

#[utoipa::path(post, operation_id = "checkUpdates", path = "/api/v1/admin/updates/check", tag = "health",
    responses((status = 202, description = "A check is queued; read the result with getUpdates"),
              (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn check_now(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    admin_only(&ctx)?;
    if state.cfg.updates.is_none() {
        return Err(Error::new(bragnan_core::ErrorKind::Conflict, "Update checks are not set up.").into());
    }
    let minute = OffsetDateTime::now_utc().unix_timestamp() / 60;
    let job = bragnan_queue::NewJob::new(QUEUE, KIND, serde_json::json!({}))
        .idempotency_key(format!("updates.check:manual:{minute}"))
        .priority(5)
        .max_attempts(1);
    state.queue.enqueue(job).await?;
    Ok(StatusCode::ACCEPTED)
}
