//! Notification channels (T-003): the caller's settings, Web Push devices and a test notification.
//! The inbox itself is in `routes::tasks`.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::Error;
use bragnan_db::db_err;
use bragnan_notify::desktop::{News, news};
use bragnan_notify::settings::{self, PushDevice, Settings};
use bragnan_notify::test_send::{self, Available, Delivery, Reach};
use bragnan_queue::NewJob;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct ChannelAvailability {
    /// The instance can send email (an administrator set its outgoing email).
    pub email: bool,
    /// Web Push can be used (always, given a browser that supports it).
    pub push: bool,
    /// The instance has a Telegram bot or a WhatsApp number (the person may not have linked one).
    pub chat: bool,
    /// Paired phones can get content-free pushes through Expo (`BRAGNAN_MOBILE_PUSH=expo`).
    pub mobile_push: bool,
}

#[derive(Serialize, ToSchema)]
pub struct NotificationSettingsView {
    pub settings: Settings,
    pub available: ChannelAvailability,
    /// What can reach the person right now with the saved settings, and what is missing.
    pub reach: Reach,
    /// Where their email goes: the address they sign in with.
    pub email_address: String,
    /// The instance's VAPID public key (base64url), for `PushManager.subscribe`.
    pub push_public_key: String,
}

#[derive(Deserialize, IntoParams)]
pub struct ComputerQuery {
    /// `next` of the last answer; the moment the app started, the first time.
    #[serde(with = "time::serde::rfc3339")]
    #[param(value_type = String, format = DateTime)]
    pub after: OffsetDateTime,
}

/// What the desktop app shows as notifications of the computer (ADR-0143), as the settings of push
/// notifications say. Asked every half minute.
#[utoipa::path(get, operation_id = "getComputerNotifications", path = "/api/v1/notifications/computer",
    tag = "notifications", params(ComputerQuery), responses((status = 200, body = News)))]
pub async fn computer(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ComputerQuery>,
) -> ApiResult<Json<News>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let news = news(&mut tx, q.after, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(news))
}

async fn available(state: &AppState) -> Result<Available, Error> {
    Ok(Available {
        email: state.outgoing.is_set(state.db.system()).await?,
        chat: state.chats.any(),
        mobile_push: state.cfg.mobile_push.is_some(),
    })
}

#[utoipa::path(get, operation_id = "getNotificationSettings", path = "/api/v1/notifications/settings", tag = "notifications",
    responses((status = 200, body = NotificationSettingsView)))]
pub async fn get_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<NotificationSettingsView>> {
    let available = available(&state).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let settings = settings::get(&mut tx).await?;
    let reach = test_send::reach(&mut tx, &settings, available).await?;
    let email_address = own_address(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let key = bragnan_notify::deliver::vapid_public_key(state.db.system(), &state.envelope).await?;
    Ok(Json(NotificationSettingsView {
        settings,
        available: ChannelAvailability {
            email: available.email,
            push: true,
            chat: available.chat,
            mobile_push: available.mobile_push,
        },
        reach,
        email_address,
        push_public_key: B64.encode(key),
    }))
}

#[utoipa::path(put, operation_id = "putNotificationSettings", path = "/api/v1/notifications/settings", tag = "notifications",
    request_body = Settings, responses((status = 200, body = Settings), (status = 422, body = Problem)))]
pub async fn put_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Settings>,
) -> ApiResult<Json<Settings>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let saved = settings::put(&mut tx, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(saved))
}

/// What was just opened, as the `subject` of a notification says it.
#[derive(Deserialize, ToSchema)]
pub struct Seen {
    /// `task`, `automation`, `settings`…
    pub kind: String,
    /// What it names; none when there is only one (`health`).
    pub id: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct SeenResult {
    /// How many notifications are read now.
    pub updated: u64,
}

/// The caller opened something: what they were told about it is read, unless it waits for a decision or
/// they turned this off.
#[utoipa::path(post, operation_id = "seenElsewhere", path = "/api/v1/notifications/seen", tag = "notifications",
    request_body = Seen, responses((status = 200, body = SeenResult), (status = 422, body = Problem)))]
pub async fn seen(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Seen>,
) -> ApiResult<Json<SeenResult>> {
    if req.kind.len() > 60 || req.id.as_ref().is_some_and(|i| i.len() > 2000) {
        return Err(Error::field("kind", "invalid").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let updated = bragnan_notify::follow::opened(&mut tx, &req.kind, req.id.as_deref()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(SeenResult { updated }))
}

#[utoipa::path(get, operation_id = "listPushDevices", path = "/api/v1/notifications/devices", tag = "notifications",
    responses((status = 200, body = [PushDevice])))]
pub async fn list_devices(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<PushDevice>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let devices = settings::devices(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(devices))
}

#[derive(Deserialize, ToSchema)]
pub struct PushSubscribe {
    /// `PushSubscription.endpoint` (HTTPS).
    pub endpoint: String,
    /// `PushSubscription.getKey("p256dh")`, base64url.
    pub p256dh: String,
    /// `PushSubscription.getKey("auth")`, base64url.
    pub auth: String,
    /// A name for this browser, e.g. "Firefox on Linux".
    pub label: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct PushSubscribed {
    pub id: Uuid,
}

#[utoipa::path(post, operation_id = "addPushDevice", path = "/api/v1/notifications/devices", tag = "notifications",
    request_body = PushSubscribe, responses((status = 201, body = PushSubscribed), (status = 422, body = Problem)))]
pub async fn add_device(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<PushSubscribe>,
) -> ApiResult<(StatusCode, Json<PushSubscribed>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let id = settings::subscribe(
        &mut tx,
        &req.endpoint,
        &req.p256dh,
        &req.auth,
        req.label.as_deref(),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(PushSubscribed { id })))
}

#[utoipa::path(delete, operation_id = "deletePushDevice", path = "/api/v1/notifications/devices/{id}", tag = "notifications",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete_device(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    if !settings::unsubscribe(&mut tx, Some(id), None).await? {
        return Err(Error::not_found().into());
    }
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct PushForget {
    pub endpoint: String,
}

/// Removes this browser's subscription (when notifications are turned off here, or on sign-out).
#[utoipa::path(post, operation_id = "forgetPushDevice", path = "/api/v1/notifications/devices/forget", tag = "notifications",
    request_body = PushForget, responses((status = 204)))]
pub async fn forget_device(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<PushForget>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    settings::unsubscribe(&mut tx, None, Some(req.endpoint.trim())).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct PhoneRegister {
    /// The Expo push token, `ExponentPushToken[…]`.
    pub token: String,
    /// `ios` or `android`.
    pub platform: String,
    /// A name for this phone, e.g. "Ada's phone".
    pub label: Option<String>,
}

/// The paired phone calling (its mobile device session) asks for content-free pushes. Refused for
/// other sessions, and when the instance has no mobile push.
#[utoipa::path(post, operation_id = "registerPhone", path = "/api/v1/notifications/phone", tag = "notifications",
    request_body = PhoneRegister,
    responses((status = 201, body = PushSubscribed), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn register_phone(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<PhoneRegister>,
) -> ApiResult<(StatusCode, Json<PushSubscribed>)> {
    if state.cfg.mobile_push.is_none() {
        return Err(Error::not_found().into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let id = settings::register_phone(
        &mut tx,
        ctx.session_id,
        &req.token,
        req.platform.trim(),
        req.label.as_deref(),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(PushSubscribed { id })))
}

/// The paired phone calling stops its pushes (turned off in the app, or before signing out).
#[utoipa::path(delete, operation_id = "forgetPhone", path = "/api/v1/notifications/phone", tag = "notifications",
    responses((status = 204)))]
pub async fn forget_phone(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    settings::forget_phone(&mut tx, ctx.session_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The caller's email address.
pub(crate) async fn own_address(tx: &mut bragnan_db::Tx) -> Result<String, Error> {
    bragnan_db::sqlx::query_scalar("SELECT email::text FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

#[derive(Serialize, ToSchema)]
pub struct TestSent {
    pub id: Uuid,
    /// The channels it goes through, waiting for the worker.
    pub deliveries: Vec<Delivery>,
}

/// Sends a test notification to oneself, through every channel that can reach the caller; refused
/// when none can (field `channels`, code `no_channel`). The worker delivers it right away:
/// `getNotificationDeliveries` tells what happened.
#[utoipa::path(post, operation_id = "sendTestNotification", path = "/api/v1/notifications/test", tag = "notifications",
    responses((status = 201, body = TestSent), (status = 422, body = Problem)))]
pub async fn send_test(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<(StatusCode, Json<TestSent>)> {
    let available = available(&state).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let settings = settings::get(&mut tx).await?;
    let reach = test_send::reach(&mut tx, &settings, available).await?;
    let id = test_send::send(&mut tx, &reach).await?;
    let deliveries = test_send::deliveries(&mut tx, id).await?;
    // With the notification: it is never sent without a worker woken for it.
    let job = NewJob::new(
        "default",
        bragnan_notify::deliver::JOB_KIND,
        serde_json::json!({}),
    )
    .tenant(ctx.tenant_id)
    .idempotency_key(format!("notify.test:{id}"))
    .priority(10)
    .max_attempts(1);
    bragnan_queue::Queue::enqueue_in(&mut tx, job).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(TestSent { id, deliveries })))
}

/// What became of one of the caller's notifications on each channel and device.
#[utoipa::path(get, operation_id = "getNotificationDeliveries", path = "/api/v1/notifications/{id}/deliveries", tag = "notifications",
    params(("id" = Uuid, Path)), responses((status = 200, body = [Delivery]), (status = 404, body = Problem)))]
pub async fn deliveries(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<Delivery>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = test_send::deliveries(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(found))
}
