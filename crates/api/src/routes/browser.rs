//! The live view of a run's browser (BR-002, ADR-0029): pictures of the page as Server-Sent
//! Events, and the person's own clicks and keys while they hold control. The browser runs in the
//! code sandbox (ADR-0028); this process talks to the same controller session as the worker that
//! drives it, found in `browser_sessions` (owner only, by RLS).
//!
//! Nothing the person types is logged, stored or sent anywhere but to the page; taking and giving
//! back control is audited. API tokens cannot use these routes (see `auth::token_allowed`).
//!
//! Recordings (BR-003): whether pictures of the assistant's browser steps are kept, for how long,
//! and their deletion.
//!
//! Sites that remember the person (ADR-0152): whether they may, their names, and forgetting them. What they
//! left never leaves the server.

use std::convert::Infallible;
use std::time::Duration;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderName, StatusCode, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use bragnan_agent::browser_recording as recording;
use bragnan_agent::browser_sessions::{self as sessions, BrowserSession, Control, DriverError};
use bragnan_agent::browser_sites as sites;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Scope, audit, db_err};
use bragnan_identity::session::AuthContext;
use bragnan_sandbox::client::SandboxSession;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// How often the stream asks the driver for a newer picture.
const FRAME_EVERY: Duration = Duration::from_millis(250);
/// The same for a glance: what the sphere projects of it (ADR-0126).
const GLANCE_EVERY: Duration = Duration::from_secs(2);
/// How often the stream rereads who has control (and whether the browser is still there).
const STATE_EVERY: Duration = Duration::from_secs(1);
/// Watching keeps the browser counted as in use this often.
const WATCH_TOUCH: Duration = Duration::from_secs(60);

#[derive(Serialize, ToSchema)]
pub struct BrowserStateDto {
    /// Whether the run has a browser open, that can be watched.
    pub open: bool,
    /// Pictures kept of this run's browser steps, when the person records them (BR-003).
    pub pictures: i64,
    /// The first of them, a file of Files.
    pub first_picture: Option<Uuid>,
    /// `agent` or `person` (who drives the page); absent without a browser.
    pub control: Option<String>,
    /// When the person's control lapses unless they act (RFC 3339).
    #[schema(format = DateTime)]
    pub control_until: Option<String>,
}

fn state_of(row: Option<&BrowserSession>, (pictures, first_picture): (i64, Option<Uuid>)) -> BrowserStateDto {
    let now = OffsetDateTime::now_utc();
    // The controller closes an idle or old browser without telling the database.
    match row.filter(|r| r.may_run(now)) {
        None => BrowserStateDto {
            open: false,
            pictures,
            first_picture,
            control: None,
            control_until: None,
        },
        Some(r) => {
            let control = r.control(now);
            BrowserStateDto {
                open: true,
                pictures,
                first_picture,
                control: Some(control.as_str().into()),
                control_until: (control == Control::Person)
                    .then(|| r.control_until.and_then(|t| t.format(&Rfc3339).ok()))
                    .flatten(),
            }
        }
    }
}

pub(super) async fn row(state: &AppState, scope: Scope, id: Uuid) -> Result<Option<BrowserSession>, Error> {
    let mut tx = state.db.scoped(scope).await?;
    // Authorize first (RLS): unknown and foreign runs are both 404.
    bragnan_agent::runs::get(&mut tx, id).await?;
    sessions::get(&mut tx, id).await
}

pub(super) fn no_browser() -> Error {
    Error::new(ErrorKind::NotFound, "This request has no browser open.")
}

pub(super) fn session_of(state: &AppState, row: &BrowserSession) -> Result<SandboxSession, Error> {
    state
        .sandbox
        .as_ref()
        .and_then(|c| c.session(&row.session_id))
        .ok_or_else(no_browser)
}

async fn forget(state: &AppState, scope: Scope, id: Uuid) {
    if let Ok(mut tx) = state.db.scoped(scope).await
        && sessions::remove(&mut tx, id).await.is_ok()
    {
        let _ = tx.commit().await;
    }
}

/// Whether the run has a browser, and who drives it.
#[utoipa::path(get, operation_id = "getRunBrowser", path = "/api/v1/runs/{id}/browser", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 200, body = BrowserStateDto), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<BrowserStateDto>> {
    let r = row(&state, ctx.scope(), id).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let pictures = bragnan_agent::browser_recording::of_run(&mut tx, id).await?;
    Ok(Json(state_of(r.as_ref(), pictures)))
}

#[derive(Serialize)]
struct FrameDto {
    seq: u64,
    /// `image/jpeg`.
    #[serde(rename = "type")]
    kind: String,
    /// Base64. Empty from a browser that draws no page (ADR-0153): only where it is, then.
    data: String,
    width: u64,
    height: u64,
    url: String,
    title: String,
}

#[derive(Deserialize)]
pub struct FramesQuery {
    /// A picture every two seconds at most, and the browser is not kept open for it.
    #[serde(default)]
    glance: bool,
}

/// Pictures of the page as Server-Sent Events: `frame` (a JPEG in Base64 with the page's address
/// and title, sent when the page changed), `control` (who drives it, as in `getRunBrowser`), `files` (what the page
/// asks files for while the person drives it, or `null` once it no longer does) and `end` when the browser is gone.
#[utoipa::path(get, operation_id = "streamRunBrowser", path = "/api/v1/runs/{id}/browser/frames", tag = "runs",
    params(("id" = Uuid, Path), ("glance" = Option<bool>, Query, description = "A picture every two seconds at most, and the browser is not kept open for it.")),
    responses((status = 200, description = "text/event-stream of pictures of the page", content_type = "text/event-stream"),
              (status = 404, body = Problem)))]
pub async fn frames(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(how): Query<FramesQuery>,
) -> ApiResult<impl IntoResponse> {
    let scope = ctx.scope();
    let every = if how.glance { GLANCE_EVERY } else { FRAME_EVERY };
    let first = row(&state, scope, id).await?.ok_or_else(no_browser)?;
    let mut session = session_of(&state, &first)?;
    let stream = async_stream::stream! {
        let mut seq: i64 = -1;
        let mut asks = serde_json::Value::Null;
        let mut current = first;
        let mut last_state = tokio::time::Instant::now();
        let mut last_touch = tokio::time::Instant::now();
        if let Ok(ev) = Event::default().event("control").json_data(state_of(Some(&current), (0, None))) {
            yield Ok::<Event, Infallible>(ev);
        }
        loop {
            if last_state.elapsed() >= STATE_EVERY {
                last_state = tokio::time::Instant::now();
                match row(&state, scope, id).await {
                    Ok(Some(r)) => {
                        if r.session_id != current.session_id {
                            // The agent opened the browser again: follow the new one.
                            match session_of(&state, &r) {
                                Ok(s) => session = s,
                                Err(_) => break,
                            }
                            seq = -1;
                        }
                        let changed = r.session_id != current.session_id
                            || r.control(OffsetDateTime::now_utc()) != current.control(OffsetDateTime::now_utc())
                            || r.control_until != current.control_until;
                        current = r;
                        if changed && let Ok(ev) = Event::default().event("control").json_data(state_of(Some(&current), (0, None))) {
                            yield Ok(ev);
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
                if !how.glance && last_touch.elapsed() >= WATCH_TOUCH {
                    last_touch = tokio::time::Instant::now();
                    if let Ok(mut tx) = state.db.scoped(scope).await
                        && sessions::touch(&mut tx, id).await.is_ok()
                    {
                        let _ = tx.commit().await;
                    }
                }
            }
            match sessions::command(&session, "frame", json!({ "after": seq }), Duration::from_secs(5)).await {
                Ok(v) => {
                    if v["files"] != asks {
                        asks = v["files"].clone();
                        if let Ok(ev) = Event::default().event("files").json_data(&asks) {
                            yield Ok(ev);
                        }
                    }
                    if v["changed"].as_bool() == Some(true) {
                        seq = v["seq"].as_i64().unwrap_or(seq);
                        let f = FrameDto {
                            seq: v["seq"].as_u64().unwrap_or_default(),
                            kind: v["type"].as_str().unwrap_or("image/jpeg").into(),
                            data: v["data"].as_str().unwrap_or_default().into(),
                            width: v["width"].as_u64().unwrap_or_default(),
                            height: v["height"].as_u64().unwrap_or_default(),
                            url: v["url"].as_str().unwrap_or_default().into(),
                            title: v["title"].as_str().unwrap_or_default().into(),
                        };
                        if let Ok(ev) = Event::default().event("frame").json_data(&f) {
                            yield Ok(ev);
                        }
                    }
                }
                Err(DriverError::Gone) => {
                    forget(&state, scope, id).await;
                    break;
                }
                // Busy with a long action, or no page yet: try again.
                Err(_) => {}
            }
            tokio::time::sleep(every).await;
        }
        yield Ok(Event::default().event("end").data("{}"));
    };
    Ok((
        [
            (header::CACHE_CONTROL, "no-store, no-transform"),
            (HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct ControlRequest {
    /// `true` to take over the page, `false` to give it back to the agent.
    pub take: bool,
}

pub(super) async fn record(
    state: &AppState,
    ctx: &AuthContext,
    id: Uuid,
    action: &str,
    metadata: serde_json::Value,
) -> Result<(), Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            target_type: Some("run"),
            target_id: Some(id.to_string()),
            metadata,
            ..AuditEntry::new(action, "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// Takes over the page (the agent cannot act on it until it is given back or the lock lapses, ten
/// minutes after the last input) or gives it back.
#[utoipa::path(post, operation_id = "controlRunBrowser", path = "/api/v1/runs/{id}/browser/control", tag = "runs", params(("id" = Uuid, Path)),
    request_body = ControlRequest,
    responses((status = 200, body = BrowserStateDto), (status = 404, body = Problem)))]
pub async fn control(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ControlRequest>,
) -> ApiResult<Json<BrowserStateDto>> {
    row(&state, ctx.scope(), id).await?.ok_or_else(no_browser)?;
    let to = if req.take { Control::Person } else { Control::Agent };
    let updated = {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let r = sessions::set_control(&mut tx, id, to).await?;
        tx.commit().await.map_err(db_err)?;
        r.ok_or_else(no_browser)?
    };
    // They signed in, most of the time (ADR-0152).
    if !req.take
        && let Ok(session) = session_of(&state, &updated)
    {
        sites::keep(&state.db, &state.envelope, ctx.scope(), id, &session).await;
    }
    record(
        &state,
        &ctx,
        id,
        if req.take {
            "browser.control.taken"
        } else {
            "browser.control.returned"
        },
        json!({}),
    )
    .await?;
    Ok(Json(state_of(Some(&updated), (0, None))))
}

/// What the person does on the page: a click, a wheel turn, a key or text, at the coordinates of
/// the picture (CSS pixels of the page's viewport).
#[derive(Deserialize, ToSchema)]
pub struct BrowserInput {
    /// `click`, `move`, `wheel`, `key` or `text`.
    pub kind: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// 2 for a double click.
    pub count: Option<u8>,
    /// Scroll distance in pixels (wheel).
    pub delta: Option<f64>,
    /// A key name such as `Enter`, `Tab` or `Control+A`.
    #[schema(max_length = 40)]
    pub key: Option<String>,
    /// Text typed or pasted as is (at most 20,000 characters).
    #[schema(max_length = 20_000)]
    pub text: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct BrowserInputResult {
    pub url: String,
    pub title: String,
}

impl BrowserInputResult {
    pub(super) fn of(v: &serde_json::Value) -> Self {
        Self {
            url: v["url"].as_str().unwrap_or_default().into(),
            title: v["title"].as_str().unwrap_or_default().into(),
        }
    }
}

/// The page is not theirs now: never taken, or given back by itself after ten minutes without them.
pub(super) fn not_driven() -> Error {
    Error::conflict("control", "browser_not_driven", "Take control of the page first.")
}

/// What the person is told when the driver did not do what they asked.
pub(super) async fn refused(state: &AppState, scope: Scope, id: Uuid, e: DriverError) -> Error {
    match e {
        DriverError::Gone => {
            forget(state, scope, id).await;
            no_browser()
        }
        DriverError::Refused { message, reason } => match reason.as_str() {
            "invalid_file" => Error::conflict("file", "browser_file", message),
            "invalid_too_large" => Error::conflict("file", "browser_too_large", message),
            "invalid_no_room" => Error::conflict("file", "browser_no_room", message),
            "invalid_over" => Error::conflict("file", "browser_over", message),
            r if r.starts_with("invalid") => Error::new(ErrorKind::Validation, message),
            _ => Error::new(ErrorKind::Unavailable, message),
        },
        DriverError::Timeout => Error::new(ErrorKind::Unavailable, "The page did not answer in time."),
        DriverError::Unavailable(e) => e,
    }
}

/// Sends the person's input to the page; only while they hold control (which it extends).
#[utoipa::path(post, operation_id = "inputRunBrowser", path = "/api/v1/runs/{id}/browser/input", tag = "runs", params(("id" = Uuid, Path)),
    request_body = BrowserInput,
    responses((status = 200, body = BrowserInputResult), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn input(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<BrowserInput>,
) -> ApiResult<Json<BrowserInputResult>> {
    let scope = ctx.scope();
    let current = row(&state, scope, id).await?.ok_or_else(no_browser)?;
    if current.control(OffsetDateTime::now_utc()) != Control::Person {
        return Err(not_driven().into());
    }
    let session = session_of(&state, &current)?;
    {
        let mut tx = state.db.scoped(scope).await?;
        sessions::set_control(&mut tx, id, Control::Person).await?;
        tx.commit().await.map_err(db_err)?;
    }
    let params = json!({
        "kind": req.kind, "x": req.x, "y": req.y, "count": req.count, "delta": req.delta,
        "key": req.key, "text": req.text,
    });
    match sessions::command(&session, "input", params, Duration::from_secs(20)).await {
        Ok(v) => Ok(Json(BrowserInputResult::of(&v))),
        Err(e) => Err(refused(&state, scope, id, e).await.into()),
    }
}

// ── Recordings (BR-003, ADR-0030) ───────────────────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct BrowserSettingsDto {
    /// Whether this instance offers the browser at all.
    pub available: bool,
    /// `off` (nothing is kept) or `captures` (a picture after each of the assistant's steps).
    pub recording: bragnan_agent::browser_recording::Recording,
    /// Days pictures are kept (1–365), then deleted for good.
    pub retention_days: i32,
    /// Pictures kept now, and their size in bytes.
    pub kept: i64,
    pub kept_bytes: i64,
}

#[derive(Deserialize, ToSchema)]
pub struct BrowserSettingsUpdate {
    pub recording: bragnan_agent::browser_recording::Recording,
    #[schema(minimum = 1, maximum = 365)]
    pub retention_days: i32,
}

async fn settings_dto(state: &AppState, scope: Scope) -> Result<BrowserSettingsDto, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let s = recording::settings(&mut tx).await?;
    let (kept, kept_bytes) = recording::kept(&mut tx).await?;
    let on = super::sandbox::features_on(state, scope).await?;
    Ok(BrowserSettingsDto {
        available: on.browser,
        recording: s.recording,
        retention_days: s.retention_days,
        kept,
        kept_bytes,
    })
}

/// Whether the assistant keeps pictures of its browser steps, and for how long.
#[utoipa::path(get, operation_id = "getBrowserSettings", path = "/api/v1/browser/settings", tag = "agent",
    responses((status = 200, body = BrowserSettingsDto)))]
pub async fn get_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<BrowserSettingsDto>> {
    Ok(Json(settings_dto(&state, ctx.scope()).await?))
}

#[utoipa::path(put, operation_id = "setBrowserSettings", path = "/api/v1/browser/settings", tag = "agent",
    request_body = BrowserSettingsUpdate,
    responses((status = 200, body = BrowserSettingsDto), (status = 422, body = Problem)))]
pub async fn set_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<BrowserSettingsUpdate>,
) -> ApiResult<Json<BrowserSettingsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    recording::set(
        &mut tx,
        ctx.scope(),
        recording::Settings {
            recording: req.recording,
            retention_days: req.retention_days,
        },
    )
    .await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            metadata: json!({ "recording": req.recording, "retention_days": req.retention_days }),
            ..AuditEntry::new("browser.recording.updated", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(settings_dto(&state, ctx.scope()).await?))
}

#[derive(Serialize, ToSchema)]
pub struct DeletedRecordings {
    pub deleted: u64,
}

/// Deletes every picture of the caller's browser steps for good (not to the trash).
#[utoipa::path(delete, operation_id = "deleteBrowserRecordings", path = "/api/v1/browser/recordings", tag = "agent",
    responses((status = 200, body = DeletedRecordings)))]
pub async fn delete_recordings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<DeletedRecordings>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let deleted = recording::delete_all(&mut tx).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            metadata: json!({ "deleted": deleted }),
            ..AuditEntry::new("browser.recordings.deleted", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(DeletedRecordings { deleted }))
}

// ── Sites that remember the person (ADR-0152) ───────────────────────────────

#[derive(Serialize, ToSchema)]
pub struct BrowserSiteDto {
    pub id: Uuid,
    /// Its name, such as `example.com`.
    pub site: String,
    /// When the assistant last opened it (RFC 3339).
    #[schema(format = DateTime)]
    pub used_at: String,
}

#[derive(Serialize, ToSchema)]
pub struct BrowserSitesDto {
    /// Whether sites remember the person from one request to the next.
    pub keep: bool,
    /// The last used first.
    pub sites: Vec<BrowserSiteDto>,
}

#[derive(Deserialize, ToSchema)]
pub struct BrowserSitesUpdate {
    /// `false` also forgets every site.
    pub keep: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ForgottenSites {
    pub forgotten: u64,
}

async fn sites_dto(state: &AppState, scope: Scope) -> Result<BrowserSitesDto, Error> {
    let mut tx = state.db.scoped(scope).await?;
    Ok(BrowserSitesDto {
        keep: sites::on(&mut tx).await?,
        sites: sites::list(&mut tx)
            .await?
            .into_iter()
            .map(|s| BrowserSiteDto {
                id: s.id,
                site: s.site,
                used_at: s.used_at.format(&Rfc3339).unwrap_or_default(),
            })
            .collect(),
    })
}

fn said(ctx: &AuthContext, action: &'static str, metadata: serde_json::Value) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// The sites that remember the caller in the assistant's browser. What they left is never shown.
#[utoipa::path(get, operation_id = "listBrowserSites", path = "/api/v1/browser/sites", tag = "agent",
    responses((status = 200, body = BrowserSitesDto)))]
pub async fn list_sites(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<BrowserSitesDto>> {
    Ok(Json(sites_dto(&state, ctx.scope()).await?))
}

#[utoipa::path(put, operation_id = "setBrowserSites", path = "/api/v1/browser/sites", tag = "agent",
    request_body = BrowserSitesUpdate, responses((status = 200, body = BrowserSitesDto)))]
pub async fn set_sites(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<BrowserSitesUpdate>,
) -> ApiResult<Json<BrowserSitesDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let forgotten = sites::set(&mut tx, ctx.scope(), req.keep).await?;
    let entry = json!({ "keep": req.keep, "forgotten": forgotten });
    audit(&mut tx, said(&ctx, "browser.sites.updated", entry)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(sites_dto(&state, ctx.scope()).await?))
}

/// Forgets every site: the assistant is signed in nowhere any more.
#[utoipa::path(delete, operation_id = "forgetBrowserSites", path = "/api/v1/browser/sites", tag = "agent",
    responses((status = 200, body = ForgottenSites)))]
pub async fn forget_sites(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<ForgottenSites>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let forgotten = sites::forget_all(&mut tx).await?;
    audit(
        &mut tx,
        said(&ctx, "browser.sites.forgotten", json!({ "forgotten": forgotten })),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(ForgottenSites { forgotten }))
}

#[utoipa::path(delete, operation_id = "forgetBrowserSite", path = "/api/v1/browser/sites/{id}", tag = "agent", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn forget_site(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    sites::forget(&mut tx, id).await?;
    audit(
        &mut tx,
        said(&ctx, "browser.sites.forgotten", json!({ "forgotten": 1 })),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
