//! Chat apps (C-002, ADR-0022): linking Telegram and WhatsApp chats, and the webhooks those
//! services call. Webhooks are public: Telegram's carries the configured secret token, WhatsApp's
//! is signed with the app secret. Updates are handled once.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use bragnan_channels::{Channel, Inbound, links};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = ChatLink)]
pub struct ChatLinkDto {
    pub id: Uuid,
    /// `telegram` or `whatsapp`.
    pub channel: String,
    /// The name the chat app gave (Telegram user name, WhatsApp profile name).
    pub display_name: String,
    /// Approval requests of runs started there come with Allow / Deny buttons.
    pub approvals: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

fn dto(l: links::Link) -> ChatLinkDto {
    ChatLinkDto {
        id: l.id,
        channel: l.channel.as_str().into(),
        display_name: l.display_name,
        approvals: l.approvals,
        created_at: l.created_at,
    }
}

#[derive(Serialize, ToSchema)]
pub struct TelegramInfo {
    /// The bot's user name, when Telegram answered.
    pub bot: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct WhatsAppInfo {
    /// The business number (digits), when the administrator gave it.
    pub number: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = Chats)]
pub struct ChatsDto {
    /// Present when this instance has a Telegram bot.
    pub telegram: Option<TelegramInfo>,
    /// Present when this instance has a WhatsApp number.
    pub whatsapp: Option<WhatsAppInfo>,
    pub links: Vec<ChatLinkDto>,
}

#[utoipa::path(get, operation_id = "listChats", path = "/api/v1/chats", tag = "chats",
    responses((status = 200, body = ChatsDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ChatsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = links::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let telegram = match &state.chats.telegram {
        Some(t) => Some(TelegramInfo {
            bot: t.username().await.ok(),
        }),
        None => None,
    };
    Ok(Json(ChatsDto {
        telegram,
        whatsapp: state.chats.whatsapp.as_ref().map(|w| WhatsAppInfo {
            number: w.number.clone(),
        }),
        links: all.into_iter().map(dto).collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct NewChatCode {
    /// `telegram` or `whatsapp`.
    pub channel: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ChatCode)]
pub struct ChatCodeDto {
    /// Send it from the chat (Telegram: `/start CODE`; WhatsApp: `link CODE`). Used once.
    pub code: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: OffsetDateTime,
    /// Opens the chat with the code ready to send, when the bot name or number is known.
    pub url: Option<String>,
}

#[utoipa::path(post, operation_id = "createChatCode", path = "/api/v1/chats/codes", tag = "chats",
    request_body = NewChatCode,
    responses((status = 201, body = ChatCodeDto), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn create_code(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<NewChatCode>,
) -> ApiResult<(StatusCode, Json<ChatCodeDto>)> {
    let channel = Channel::parse(&body.channel)
        .filter(|c| state.chats.has(*c))
        .ok_or_else(|| Error::field("channel", "unsupported"))?;
    if !state.auth_limiter.check(&format!("chat-code|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many codes. Try again in a few minutes.",
        )
        .into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (code, expires_at) = links::create_code(&mut tx, ctx.scope(), channel).await?;
    tx.commit().await.map_err(db_err)?;
    let url = match channel {
        Channel::Telegram => match &state.chats.telegram {
            Some(t) => t
                .username()
                .await
                .ok()
                .map(|bot| format!("https://t.me/{bot}?start={code}")),
            None => None,
        },
        Channel::Whatsapp => state
            .chats
            .whatsapp
            .as_ref()
            .and_then(|w| w.number.as_ref())
            .map(|n| format!("https://wa.me/{n}?text=link%20{code}")),
    };
    Ok((
        StatusCode::CREATED,
        Json(ChatCodeDto {
            code,
            expires_at,
            url,
        }),
    ))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ChatLinkUpdate)]
pub struct ChatLinkPatch {
    pub approvals: bool,
}

#[utoipa::path(patch, operation_id = "updateChatLink", path = "/api/v1/chats/{id}", tag = "chats",
    params(("id" = Uuid, Path)), request_body = ChatLinkPatch,
    responses((status = 200, body = ChatLinkDto), (status = 404, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<ChatLinkPatch>,
) -> ApiResult<Json<ChatLinkDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let link = links::set_approvals(&mut tx, id, body.approvals).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(dto(link)))
}

#[utoipa::path(delete, operation_id = "deleteChatLink", path = "/api/v1/chats/{id}", tag = "chats",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let link = links::delete(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    let _ = state
        .chats
        .send(
            &link,
            &bragnan_channels::Outgoing::text("This chat is no longer linked to Bragnan."),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn handle_all(state: &AppState, channel: Channel, updates: Vec<Inbound>) {
    for u in updates {
        if let Err(e) = bragnan_agent::chat::handle(&state.db, &state.chats, channel, u).await {
            tracing::warn!(channel = channel.as_str(), error = %e, "chat update not handled");
        }
    }
}

/// Called by Telegram with one update; requires the configured secret token.
#[utoipa::path(post, operation_id = "telegramWebhook", path = "/api/v1/channels/telegram/webhook", tag = "chats",
    params(("X-Telegram-Bot-Api-Secret-Token" = String, Header)),
    request_body(content = Object, description = "A Telegram Update"),
    responses((status = 200), (status = 401, body = Problem), (status = 404, body = Problem)))]
pub async fn telegram_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<StatusCode> {
    let Some(t) = state.chats.telegram.clone() else {
        return Err(Error::not_found().into());
    };
    let secret = headers
        .get("x-telegram-bot-api-secret-token")
        .and_then(|v| v.to_str().ok());
    if !t.webhook_allowed(secret) {
        return Err(Error::new(ErrorKind::Unauthenticated, "Invalid or missing secret token.").into());
    }
    let update: Value = serde_json::from_slice(&body).map_err(|_| Error::field("body", "invalid"))?;
    let parsed = bragnan_channels::telegram::parse_update(&update);
    handle_all(&state, Channel::Telegram, parsed.into_iter().collect()).await;
    Ok(StatusCode::OK)
}

#[derive(Deserialize, IntoParams)]
pub struct VerifyQuery {
    #[serde(rename = "hub.mode")]
    pub mode: Option<String>,
    #[serde(rename = "hub.verify_token")]
    pub verify_token: Option<String>,
    #[serde(rename = "hub.challenge")]
    pub challenge: Option<String>,
}

/// Meta's webhook verification: echoes the challenge when the verify token matches.
#[utoipa::path(get, operation_id = "verifyWhatsAppWebhook", path = "/api/v1/channels/whatsapp/webhook", tag = "chats",
    params(VerifyQuery),
    responses((status = 200, body = String), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn whatsapp_verify(
    State(state): State<AppState>,
    Query(q): Query<VerifyQuery>,
) -> ApiResult<String> {
    let Some(w) = state.chats.whatsapp.clone() else {
        return Err(Error::not_found().into());
    };
    w.verify(
        q.mode.as_deref(),
        q.verify_token.as_deref(),
        q.challenge.as_deref(),
    )
    .filter(|c| c.len() <= 200)
    .map(str::to_owned)
    .ok_or_else(|| Error::new(ErrorKind::Forbidden, "Verification failed.").into())
}

/// Called by Meta with messages; the body must be signed with the app secret.
#[utoipa::path(post, operation_id = "whatsAppWebhook", path = "/api/v1/channels/whatsapp/webhook", tag = "chats",
    params(("X-Hub-Signature-256" = String, Header)),
    request_body(content = Object, description = "A WhatsApp Business webhook notification"),
    responses((status = 200), (status = 401, body = Problem), (status = 404, body = Problem)))]
pub async fn whatsapp_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<StatusCode> {
    let Some(w) = state.chats.whatsapp.clone() else {
        return Err(Error::not_found().into());
    };
    let signature = headers.get("x-hub-signature-256").and_then(|v| v.to_str().ok());
    if !w.signed(&body, signature) {
        return Err(Error::new(ErrorKind::Unauthenticated, "Invalid or missing signature.").into());
    }
    let payload: Value = serde_json::from_slice(&body).map_err(|_| Error::field("body", "invalid"))?;
    handle_all(&state, Channel::Whatsapp, w.parse(&payload)).await;
    Ok(StatusCode::OK)
}
