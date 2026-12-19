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
    /// The installer bundle of this version: what the manager downloads to update.
    pub bundle: Option<BundleDto>,
    /// `safe`: the previous version can run on the updated database. `restore`: going back means
    /// restoring the backup made before updating.
    pub rollback: String,
    pub breaking: bool,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = ReleaseBundle)]
pub struct BundleDto {
    pub url: String,
    pub sha256: String,
}

#[derive(Serialize, ToSchema)]
pub struct UpdatesDto {
    /// Whether this build knows where to check (a release list and its key, built in or set).
    pub enabled: bool,
    /// The administrators' switch: checks run every six hours while it is on.
    pub checks_on: bool,
    /// The manager can install an update here (an install made by install.sh).
    pub manager: bool,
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
    let Some(updates) = &state.cfg.updates else {
        return Ok(Vec::new());
    };
    let (releases, checks_on): (Value, bool) =
        sqlx::query_as("SELECT releases, checks_on FROM update_status")
            .fetch_one(state.db.system())
            .await
            .map_err(db_err)?;
    if !checks_on {
        return Ok(Vec::new());
    }
    let releases: Vec<ReleaseDto> = serde_json::from_value(releases).unwrap_or_default();
    // Back on stable versions, the beta ones found by the last check are not offered any more.
    let beta = updates.channel == "beta";
    Ok(releases
        .into_iter()
        .filter(|r| beta || (r.channel == "stable" && !r.version.contains('-')))
        .collect())
}

/// Looks at the list again after the channel changed, once the workers have heard of the change.
pub(crate) async fn check_soon(state: &AppState) -> Result<(), Error> {
    if state.cfg.updates.is_none() {
        return Ok(());
    }
    let now = OffsetDateTime::now_utc();
    let job = bragnan_queue::NewJob::new(QUEUE, KIND, serde_json::json!({}))
        .idempotency_key(format!("updates.check:channel:{}", now.unix_timestamp()))
        .run_at(now + time::Duration::seconds(5))
        .max_attempts(1);
    state.queue.enqueue(job).await?;
    Ok(())
}

#[utoipa::path(get, operation_id = "getUpdates", path = "/api/v1/admin/updates", tag = "health",
    responses((status = 200, body = UpdatesDto), (status = 403, body = Problem)))]
pub async fn status(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<UpdatesDto>> {
    admin_only(&ctx)?;
    Ok(Json(view(&state).await?))
}

async fn view(state: &AppState) -> Result<UpdatesDto, Error> {
    let (checked_at, error, checks_on): (Option<OffsetDateTime>, Option<String>, bool) =
        sqlx::query_as("SELECT checked_at, error, checks_on FROM update_status")
            .fetch_one(state.db.system())
            .await
            .map_err(db_err)?;
    let enabled = state.cfg.updates.is_some();
    Ok(UpdatesDto {
        enabled,
        checks_on,
        manager: state.manager.is_some(),
        current_version: env!("CARGO_PKG_VERSION"),
        channel: state.cfg.updates.as_ref().map(|u| u.channel.clone()),
        checked_at: checked_at.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok()),
        error,
        releases: offered(state).await?,
    })
}

#[derive(Deserialize, ToSchema)]
#[schema(as = UpdateChecks)]
pub struct ChecksRequest {
    pub on: bool,
}

#[utoipa::path(put, operation_id = "setUpdateChecks", path = "/api/v1/admin/updates/checks", tag = "health",
    request_body = ChecksRequest,
    responses((status = 200, body = UpdatesDto), (status = 403, body = Problem)))]
pub async fn set_checks(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ChecksRequest>,
) -> ApiResult<Json<UpdatesDto>> {
    admin_only(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    sqlx::query("SELECT set_update_checks($1)")
        .bind(req.on)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let entry = bragnan_db::AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        target_type: Some("instance"),
        metadata: serde_json::json!({ "on": req.on }),
        ..bragnan_db::AuditEntry::new("admin.updates.checks", "success")
    };
    bragnan_db::audit(&mut tx, entry).await?;
    tx.commit().await.map_err(db_err)?;
    if req.on && state.cfg.updates.is_some() {
        // Look at once instead of in up to six hours.
        let job = bragnan_queue::NewJob::new(QUEUE, KIND, serde_json::json!({}))
            .idempotency_key(format!(
                "updates.check:switch:{}",
                OffsetDateTime::now_utc().unix_timestamp() / 60
            ))
            .priority(5)
            .max_attempts(1);
        state.queue.enqueue(job).await?;
    }
    Ok(Json(view(&state).await?))
}

#[utoipa::path(post, operation_id = "checkUpdates", path = "/api/v1/admin/updates/check", tag = "health",
    responses((status = 202, description = "A check is queued; read the result with getUpdates"),
              (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn check_now(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    admin_only(&ctx)?;
    if state.cfg.updates.is_none() {
        return Err(Error::new(bragnan_core::ErrorKind::Conflict, "Update checks are not set up.").into());
    }
    let on: bool = sqlx::query_scalar("SELECT checks_on FROM update_status")
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)?;
    if !on {
        return Err(Error::new(bragnan_core::ErrorKind::Conflict, "Update checks are turned off.").into());
    }
    let minute = OffsetDateTime::now_utc().unix_timestamp() / 60;
    let job = bragnan_queue::NewJob::new(QUEUE, KIND, serde_json::json!({}))
        .idempotency_key(format!("updates.check:manual:{minute}"))
        .priority(5)
        .max_attempts(1);
    state.queue.enqueue(job).await?;
    Ok(StatusCode::ACCEPTED)
}
