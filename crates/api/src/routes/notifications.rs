//! Notification channels (T-003): the caller's settings, Web Push devices and a test notification.
//! The inbox itself is in `routes::tasks`.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::Error;
use bragnan_db::db_err;
use bragnan_notify::settings::{self, PushDevice, Settings};
use bragnan_notify::{self as notify, New, Priority};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct ChannelAvailability {
    /// The instance can send email (SMTP is configured).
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
    /// The instance's VAPID public key (base64url), for `PushManager.subscribe`.
    pub push_public_key: String,
}

#[utoipa::path(get, operation_id = "getNotificationSettings", path = "/api/v1/notifications/settings", tag = "notifications",
    responses((status = 200, body = NotificationSettingsView)))]
pub async fn get_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<NotificationSettingsView>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let settings = settings::get(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let key = bragnan_notify::deliver::vapid_public_key(state.db.system(), &state.envelope).await?;
    Ok(Json(NotificationSettingsView {
        settings,
        available: ChannelAvailability {
            email: state.cfg.smtp.is_some(),
            push: true,
            chat: state.chats.any(),
            mobile_push: state.cfg.mobile_push.is_some(),
        },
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

#[derive(Serialize, ToSchema)]
pub struct TestSent {
    /// `None` when a test was already sent this minute.
    pub id: Option<Uuid>,
}

/// Sends a high-priority test notification to oneself, through every channel that is on.
#[utoipa::path(post, operation_id = "sendTestNotification", path = "/api/v1/notifications/test", tag = "notifications",
    responses((status = 201, body = TestSent)))]
pub async fn send_test(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<(StatusCode, Json<TestSent>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let locale: String = bragnan_db::sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    let t = bragnan_notify::text::texts(&locale);
    let minute = time::OffsetDateTime::now_utc().unix_timestamp() / 60;
    let id = notify::notify(
        &mut tx,
        New {
            user_id: ctx.user_id,
            kind: "system.test",
            title: t.test_title.into(),
            body: Some(t.test_body.into()),
            subject: serde_json::json!({ "kind": "settings", "id": "notifications" }),
            priority: Priority::High,
            group_key: None,
            dedup_key: Some(format!("test:{minute}")),
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(TestSent { id })))
}
