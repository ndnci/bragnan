//! Updates (H-003): what the last check of the signed release manifest found, "check now", and what
//! installs itself (ADR-0121). For administrators, except the state every screen follows.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use bragnan_agent::private::Private;
use bragnan_agent::release_notes::Wanted;
use bragnan_agent::runs::{self, StartRun};
use bragnan_core::Error;
use bragnan_core::config::AutoMode;
use bragnan_db::{db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::{app_store::picture_headers, runs::CreatedRun},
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
    /// What the notes show, each under one of their items.
    #[serde(default)]
    pub pictures: Vec<PictureDto>,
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

/// A screen of a version, or what it was and what it became.
#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = ReleasePicture)]
pub struct PictureDto {
    /// The item of the notes it goes with, counted from 0 over all their lists.
    pub item: usize,
    /// What it shows, in English.
    pub caption: String,
    /// The same screen before the change; none for something new.
    #[serde(default)]
    pub before: Option<ShotDto>,
    pub after: ShotDto,
}

/// The same screen in both themes.
#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = ReleaseShot)]
pub struct ShotDto {
    pub light: PictureFileDto,
    pub dark: PictureFileDto,
}

/// A picture this instance serves: `getReleasePicture` gives it by its SHA-256.
#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = ReleasePictureFile)]
pub struct PictureFileDto {
    pub sha256: String,
    pub width: u32,
    pub height: u32,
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
    pub auto: AutoDto,
}

/// What installs itself.
#[derive(Serialize, ToSchema)]
#[schema(as = AutomaticUpdates)]
pub struct AutoDto {
    /// What would install a version: `manager`, `platform` (connected), or nothing here.
    pub by: Option<&'static str>,
    /// The clock the hour is read on (IANA name): the first administrator's.
    pub time_zone: String,
    /// The version that installs itself at `at`, among those found.
    pub version: Option<String>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub at: Option<String>,
    /// The one that did not work here, and is not tried again by itself.
    pub failed: Option<String>,
}

/// What every screen follows: the version that answers, and what is about to stop it.
#[derive(Serialize, ToSchema)]
#[schema(as = InstanceState)]
pub struct StateDto {
    pub version: &'static str,
    pub maintenance: Option<MaintenanceDto>,
}

/// The server is about to stop: what is under way finishes, and nothing else starts.
#[derive(Serialize, ToSchema)]
#[schema(as = InstanceMaintenance)]
pub struct MaintenanceDto {
    /// `update`, `restart` (Bragnan) or `reboot` (the server itself).
    pub kind: String,
    /// The version that comes, for an update.
    pub version: Option<String>,
}

#[utoipa::path(get, operation_id = "getInstanceState", path = "/api/v1/instance/state", tag = "health",
    description = "The version that answers, and whether the server is about to restart.",
    responses((status = 200, body = StateDto)))]
pub async fn instance_state(State(state): State<AppState>, _: Authed) -> ApiResult<Json<StateDto>> {
    let maintenance: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT kind, version FROM maintenance WHERE until > now()")
            .fetch_optional(state.db.system())
            .await
            .map_err(db_err)?;
    Ok(Json(StateDto {
        version: CURRENT,
        maintenance: maintenance.map(|(kind, version)| MaintenanceDto { kind, version }),
    }))
}

/// The first administrators' message comes a day before anything installs itself.
const NOTICE: time::Duration = time::Duration::hours(24);

async fn auto(state: &AppState, releases: &[ReleaseDto], checks_on: bool) -> Result<AutoDto, Error> {
    let pool = state.db.system();
    let (told, failed): (Option<OffsetDateTime>, Option<String>) =
        sqlx::query_as("SELECT auto_told_at, auto_failed FROM update_status")
            .fetch_one(pool)
            .await
            .map_err(db_err)?;
    let by = if state.manager.is_some() {
        Some("manager")
    } else if let Some(i) = state.cfg.platform.as_ref().filter(|i| i.can_update()) {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM platform_connections WHERE platform = $1)",
        )
        .bind(i.platform.as_str())
        .fetch_one(pool)
        .await
        .map_err(db_err)?
        .then_some("platform")
    } else {
        None
    };
    let time_zone = bragnan_db::clock_of_the_instance(pool).await?;
    let choice = state.cfg.auto_updates;
    let version = if by.is_none() || !checks_on {
        None
    } else {
        next_by_itself(releases, choice.mode, by == Some("manager"))
            .filter(|v| failed.as_deref() != Some(v.as_str()))
    };
    let now = OffsetDateTime::now_utc();
    let from = told.unwrap_or(now) + NOTICE;
    let at = version
        .is_some()
        .then(|| at_hour(now.max(from), &time_zone, choice.hour))
        .flatten();
    Ok(AutoDto {
        by,
        time_zone,
        version,
        at,
        failed,
    })
}

fn next_by_itself(releases: &[ReleaseDto], mode: AutoMode, through_manager: bool) -> Option<String> {
    let found: Vec<bragnan_releases::Release> = releases
        .iter()
        .filter_map(|r| serde_json::from_value(serde_json::to_value(r).ok()?).ok())
        .collect();
    bragnan_releases::by_itself(&found, CURRENT, mode, through_manager).map(|r| r.version.clone())
}

/// The first time it is `hour` on that clock, from `t` on.
fn at_hour(t: OffsetDateTime, zone: &str, hour: u8) -> Option<String> {
    let zone = jiff::tz::TimeZone::get(zone).unwrap_or(jiff::tz::TimeZone::UTC);
    let now = jiff::Timestamp::from_second(t.unix_timestamp())
        .ok()?
        .to_zoned_datetime(zone);
    let hour = i8::try_from(hour).ok()?;
    let on = |day: jiff::ZonedDateTime| {
        day.with()
            .hour(hour)
            .minute(0)
            .second(0)
            .subsec_nanosecond(0)
            .build()
            .ok()
    };
    // Within the hour, it is now.
    let today = on(now.clone())?;
    let at = if now.hour() <= hour {
        today
    } else {
        on(now.tomorrow().ok()?)?
    };
    Some(at.timestamp().to_string())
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
    let releases = offered(state).await?;
    Ok(UpdatesDto {
        auto: auto(state, &releases, enabled && checks_on).await?,
        enabled,
        checks_on,
        checking: enabled && checks_on && checking,
        manager: state.manager.is_some(),
        current_version: CURRENT,
        channel: state.cfg.updates.as_ref().map(|u| u.channel.clone()),
        checked_at: checked_at.and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok()),
        error,
        releases,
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

/// How many versions a page of the list has.
const PER_PAGE: usize = 10;

#[derive(Deserialize, IntoParams)]
pub struct HistoryQuery {
    /// From 1.
    pub page: Option<usize>,
}

/// One version of the signed list, and what it is here.
#[derive(Serialize, ToSchema)]
#[schema(as = PublishedVersion)]
pub struct VersionDto {
    pub release: ReleaseDto,
    /// `current` runs here, `newer` comes after it, `older` came before.
    pub state: &'static str,
    /// The first time it ran here, when Bragnan was already writing it down.
    #[schema(value_type = Option<String>, format = DateTime)]
    pub first_ran_at: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = VersionsPage)]
pub struct HistoryDto {
    /// Newest first.
    pub versions: Vec<VersionDto>,
    pub page: usize,
    pub pages: usize,
    pub total: usize,
}

/// Every version the last verified list has. Beta ones only for who gets them, or where one ran.
async fn published(state: &AppState) -> Result<Vec<VersionDto>, Error> {
    let pool = state.db.system();
    let list: Value = sqlx::query_scalar("SELECT published FROM update_status")
        .fetch_one(pool)
        .await
        .map_err(db_err)?;
    let list: Vec<ReleaseDto> = serde_json::from_value(list).unwrap_or_default();
    let ran: Vec<(String, OffsetDateTime)> =
        sqlx::query_as("SELECT version, first_ran_at FROM instance_versions")
            .fetch_all(pool)
            .await
            .map_err(db_err)?;
    let beta = state.cfg.updates.as_ref().is_some_and(|u| u.channel == "beta");
    let format = &time::format_description::well_known::Rfc3339;
    Ok(list
        .into_iter()
        .map(|release| VersionDto {
            state: if release.version == CURRENT {
                "current"
            } else if bragnan_releases::is_newer(&release.version, CURRENT) {
                "newer"
            } else {
                "older"
            },
            first_ran_at: ran
                .iter()
                .find(|(v, _)| *v == release.version)
                .and_then(|(_, at)| at.format(format).ok()),
            release,
        })
        .filter(|v| {
            let stable = v.release.channel == "stable" && !v.release.version.contains('-');
            beta || stable || v.state == "current" || v.first_ran_at.is_some()
        })
        .collect())
}

/// Every version published, with what each changed and whether it ran here, ten at a time.
#[utoipa::path(get, operation_id = "listVersions", path = "/api/v1/admin/updates/history", tag = "health",
    params(HistoryQuery),
    responses((status = 200, body = HistoryDto), (status = 403, body = Problem)))]
pub async fn history(
    State(state): State<AppState>,
    _: Authed,
    Query(q): Query<HistoryQuery>,
) -> ApiResult<Json<HistoryDto>> {
    let all = published(&state).await?;
    let (total, pages) = (all.len(), all.len().div_ceil(PER_PAGE).max(1));
    let page = q.page.unwrap_or(1).clamp(1, pages);
    Ok(Json(HistoryDto {
        versions: all
            .into_iter()
            .skip((page - 1) * PER_PAGE)
            .take(PER_PAGE)
            .collect(),
        page,
        pages,
        total,
    }))
}

/// The pictures of the last verified list, with where each is kept.
async fn pictured(state: &AppState) -> Result<Vec<bragnan_releases::PictureFile>, Error> {
    let (published, releases): (Value, Value) =
        sqlx::query_as("SELECT published, releases FROM update_status")
            .fetch_one(state.db.system())
            .await
            .map_err(db_err)?;
    Ok([published, releases]
        .into_iter()
        .filter_map(|list| serde_json::from_value::<Vec<bragnan_releases::Release>>(list).ok())
        .flatten()
        .flat_map(|r| r.pictures)
        .flat_map(|p| p.files().cloned().collect::<Vec<_>>())
        .collect())
}

/// A picture of the release notes. The server downloads it when somebody looks at it, never beforehand, checks
/// that it is the one of the signed list and keeps it in memory for a while: nothing is written on disk, and
/// the browser never speaks to where it comes from.
#[utoipa::path(get, operation_id = "getReleasePicture", path = "/api/v1/admin/updates/pictures/{sha256}", tag = "health",
    params(("sha256" = String, Path, description = "Its SHA-256, from the notes of a version")),
    responses((status = 200, content_type = "image/png", body = Vec<u8>), (status = 403, body = Problem),
              (status = 404, body = Problem), (status = 503, body = Problem)))]
pub async fn picture(
    State(state): State<AppState>,
    _: Authed,
    Path(sha256): Path<String>,
) -> ApiResult<impl IntoResponse> {
    let file = pictured(&state)
        .await?
        .into_iter()
        .find(|f| f.sha256 == sha256)
        .ok_or_else(Error::not_found)?;
    let production = state.cfg.mode == bragnan_core::config::Mode::Production;
    let (bytes, kind) = bragnan_apps::remote::picture_kept(&format!("sha256:{sha256}"), async || {
        bragnan_releases::picture(&file, production)
            .await
            .map(|bytes| (bytes, "image/png"))
    })
    .await
    .map_err(|_| {
        Error::new(
            bragnan_core::ErrorKind::Unavailable,
            "This picture could not be downloaded.",
        )
    })?;
    Ok((picture_headers(kind), bytes))
}

#[derive(Deserialize, ToSchema)]
pub struct ReleaseNotesRequest {
    pub version: String,
    /// What is wanted of its notes, in the language of the person's app.
    pub wanted: Wanted,
}

/// Has the assistant translate the notes of a version, or sum them up: a request of its own, private, without a tool,
/// that knows nothing of the person. The notes are those of the signed list. Follow it, stop it and pay for it as for
/// any other; it is in no list, and deleted like private requests are.
#[utoipa::path(post, operation_id = "readReleaseNotes", path = "/api/v1/admin/updates/notes", tag = "health",
    request_body = ReleaseNotesRequest,
    responses((status = 201, body = CreatedRun), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn notes(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ReleaseNotesRequest>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    // What was found before every version was kept is only among those offered.
    let mut all: Vec<ReleaseDto> = published(&state).await?.into_iter().map(|v| v.release).collect();
    all.extend(offered(&state).await?);
    let release = all.into_iter().find(|r| r.version == req.version);
    let mut notes = release.map(|r| r.notes).ok_or_else(Error::not_found)?;
    let text = match notes.remove("en") {
        Some(text) => text,
        None => notes.into_values().next().unwrap_or_default(),
    };
    if text.trim().is_empty() {
        return Err(Error::not_found().into());
    }
    let (run, message) = runs::start(
        &state.db,
        ctx.scope(),
        StartRun {
            text: text.chars().take(runs::MAX_INPUT_CHARS).collect(),
            private: Some(Private::Blank),
            notes: Some(req.wanted),
            ..Default::default()
        },
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedRun {
            run: run.into(),
            message: message.into(),
        }),
    ))
}
