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
    /// A check is under way: its result is here once this is false.
    pub checking: bool,
    /// What the last check could not do: `unreachable`, `not_published` (a new version is being
    /// published, its list comes last), `bad_signature`, `invalid_manifest`; or `no_answer`, when a
    /// check asked for is still waiting for the worker.
    pub error: Option<String>,
    /// Releases newer than this one, newest first, from the last verified manifest.
    pub releases: Vec<ReleaseDto>,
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
        // Found before an update, a version may be the one that runs now.
        .filter(|r| bragnan_releases::is_newer(&r.version, CURRENT))
        .filter(|r| beta || (r.channel == "stable" && !r.version.contains('-')))
        .collect())
}

/// The version of this server.
pub(crate) const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// A check asked for that no worker took after this long is said to be without an answer.
const NO_ANSWER_AFTER: &str = "1 minute";

/// Whether a check is under way, and whether one has waited for a worker for too long.
async fn under_way(state: &AppState) -> Result<(bool, bool), Error> {
    sqlx::query_as(
        "SELECT coalesce(bool_or(fresh), false), coalesce(bool_or(NOT fresh), false) FROM (
           SELECT status = 'running' OR run_at > now() - $3::interval AS fresh FROM jobs
            WHERE queue = $1 AND kind = $2 AND status IN ('queued', 'running') AND run_at < now() + interval '10 seconds'
         ) checks",
    )
    .bind(QUEUE)
    .bind(KIND)
    .bind(NO_ANSWER_AFTER)
    .fetch_one(state.db.system())
    .await
    .map_err(db_err)
}

/// Asks the worker to look at the list now, unless it is about to.
async fn check(state: &AppState) -> Result<(), Error> {
    if under_way(state).await?.0 {
        return Ok(());
    }
    let job = bragnan_queue::NewJob::new(QUEUE, KIND, serde_json::json!({}))
        .priority(5)
        .max_attempts(1);
    state.queue.enqueue(job).await?;
    Ok(())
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
pub async fn status(State(state): State<AppState>, _: Authed) -> ApiResult<Json<UpdatesDto>> {
    Ok(Json(view(&state).await?))
}

async fn view(state: &AppState) -> Result<UpdatesDto, Error> {
    let (checked_at, error, checks_on): (Option<OffsetDateTime>, Option<String>, bool) =
        sqlx::query_as("SELECT checked_at, error, checks_on FROM update_status")
            .fetch_one(state.db.system())
            .await
            .map_err(db_err)?;
    let enabled = state.cfg.updates.is_some();
    let (checking, waiting) = under_way(state).await?;
    let error = if waiting && !checking {
        Some("no_answer".into())
    } else {
        error
    };
    Ok(UpdatesDto {
        enabled,
        checks_on,
        checking: enabled && checks_on && checking,
        manager: state.manager.is_some(),
        current_version: CURRENT,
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
        check(&state).await?;
    }
    Ok(Json(view(&state).await?))
}

#[utoipa::path(post, operation_id = "checkUpdates", path = "/api/v1/admin/updates/check", tag = "health",
    responses((status = 202, body = UpdatesDto,
               description = "A check is under way; getUpdates has its result once `checking` is false"),
              (status = 403, body = Problem), (status = 409, body = Problem)))]
pub async fn check_now(
    State(state): State<AppState>,
    _: Authed,
) -> ApiResult<(StatusCode, Json<UpdatesDto>)> {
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
    check(&state).await?;
    Ok((StatusCode::ACCEPTED, Json(view(&state).await?)))
}
