//! Chat apps (C-002, ADR-0022, ADR-0101): the chat apps of this instance, linking chats, and the
//! webhooks those services call. Webhooks are public: each chat app checks its own secret or
//! signature ([`bragnan_channels::ChatChannel::webhook`]). Updates are handled once.

use axum::{
    Json,
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_agent::chat_commands;
use bragnan_channels::{ALL, Channel, Hook, HookReply, Inbound, links, places};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::routes::memory::present;
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = ChatLink)]
pub struct ChatLinkDto {
    pub id: Uuid,
    /// The chat app, one of `GET /chats/channels`.
    pub channel: String,
    /// The name the chat app gave (Telegram user name, WhatsApp profile name), or what can be
    /// shown of a one-way app's destination.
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
#[schema(as = Chats)]
pub struct ChatsDto {
    /// The person's linked chats.
    pub links: Vec<ChatLinkDto>,
    /// The groups where their assistant answers them.
    pub groups: Vec<ChatGroupDto>,
    /// The groups and topics they wrote in, each a conversation of its own, the last used first.
    pub places: Vec<ChatPlaceDto>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ChatGroup)]
pub struct ChatGroupDto {
    pub id: Uuid,
    /// The chat it was connected from: unlinking that one disconnects it too.
    pub link_id: Uuid,
    pub channel: String,
    /// Its name in the app; empty when the app does not give it.
    pub title: String,
    /// Everything the person writes there is answered; otherwise only what mentions the assistant.
    pub every_message: bool,
    /// The shared space it is tied to: the members of that space are answered there when they call the assistant, with the
    /// files and the tasks of that space only (ADR-0221).
    pub space_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

fn group_dto(g: places::Group) -> ChatGroupDto {
    ChatGroupDto {
        id: g.id,
        link_id: g.link_id,
        channel: g.channel.as_str().into(),
        title: g.title,
        every_message: g.every_message,
        space_id: g.space_id,
        created_at: g.created_at,
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = ChatPlace)]
pub struct ChatPlaceDto {
    pub id: Uuid,
    pub link_id: Uuid,
    /// The group it is in; absent for a topic of the private chat.
    pub group_id: Option<Uuid>,
    /// A topic or thread, not the group outside of any.
    pub topic: bool,
    /// The name of the topic; empty when the app does not give it.
    pub title: String,
    /// The subject of the memory everything written there is about, when the person chose one.
    pub context_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub last_used_at: OffsetDateTime,
}

fn place_dto(p: places::Listed) -> ChatPlaceDto {
    ChatPlaceDto {
        id: p.id,
        link_id: p.link_id,
        group_id: p.group_id,
        topic: p.topic.is_some(),
        title: p.title,
        context_id: p.context_id,
        last_used_at: p.last_used_at,
    }
}

#[utoipa::path(get, operation_id = "listChats", path = "/api/v1/chats", tag = "chats",
    responses((status = 200, body = ChatsDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ChatsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = links::list(&mut tx).await?;
    let groups = places::groups(&mut tx).await?;
    let places = places::places(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(ChatsDto {
        links: all.into_iter().map(dto).collect(),
        groups: groups.into_iter().map(group_dto).collect(),
        places: places.into_iter().map(place_dto).collect(),
    }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = ChatChannel)]
pub struct ChatChannelDto {
    /// Its name in addresses and links (`telegram`).
    pub id: String,
    /// Its own name, never translated.
    pub title: String,
    /// This instance has it set up: people can link their chat.
    pub configured: bool,
    /// People talk to their assistant there; otherwise it only receives notifications.
    pub two_way: bool,
    /// Tried against the real service. When not, it may still need changes.
    pub confirmed: bool,
    /// What people write to there, when known (`@bragnan_bot`, `+15550001111`).
    pub address: Option<String>,
    /// What to send to link a chat; `{code}` is the link code. Empty when one-way: the person
    /// gives a destination instead (`POST /chats/destinations`).
    pub link: String,
    /// What to send to unlink it. Empty when one-way.
    pub stop: String,
    /// The service only lets the assistant answer within so many hours of the person's last
    /// message.
    pub window_hours: Option<i64>,
    /// The assistant can be added to a group there, and answers in it.
    pub groups: bool,
    /// How the app calls what has a conversation of its own inside a chat (`topic`, `thread`, `channel`);
    /// empty when it has none.
    pub topics: String,
    /// What to send in a group to connect it; empty where groups are not read.
    pub connect: String,
    /// The setting of the instance that sets it up.
    pub setting: String,
}

/// Every chat app Bragnan knows, and whether this instance has it.
#[utoipa::path(get, operation_id = "listChatChannels", path = "/api/v1/chats/channels", tag = "chats",
    responses((status = 200, body = Vec<ChatChannelDto>), (status = 401, body = Problem)))]
pub async fn channels(
    State(state): State<AppState>,
    Authed(_ctx): Authed,
) -> ApiResult<Json<Vec<ChatChannelDto>>> {
    let mut out = Vec::with_capacity(ALL.len());
    for c in ALL {
        let a = c.about();
        let live = state.chats.get(*c);
        let address = match live {
            Some(app) => app.address().await,
            None => None,
        };
        out.push(ChatChannelDto {
            id: a.id.into(),
            title: a.title.into(),
            configured: live.is_some(),
            two_way: a.two_way,
            confirmed: a.confirmed,
            address,
            link: a.link.into(),
            stop: a.stop.into(),
            window_hours: a.window_hours,
            groups: a.groups,
            topics: a.topics.into(),
            connect: if a.groups {
                chat_commands::written_in_group(*c, chat_commands::Command::Here)
            } else {
                String::new()
            },
            setting: a.setting.into(),
        });
    }
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
pub struct NewChatCode {
    /// The chat app, one of `GET /chats/channels` that is configured.
    pub channel: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ChatCode)]
pub struct ChatCodeDto {
    /// Send it from the chat, as the chat app's `link` says. Used once.
    pub code: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: OffsetDateTime,
    /// Opens the chat with the code ready to send, when the chat app has such an address.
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
        .filter(|c| c.about().two_way && state.chats.has(*c))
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
    let url = match state.chats.get(channel) {
        Some(app) => app.link_url(&code).await,
        None => None,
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
pub struct NewChatDestination {
    /// A configured chat app of `GET /chats/channels` that is not two-way.
    pub channel: String,
    /// Where it sends the person's notifications: an ntfy topic, a Gotify application token, a
    /// Pushover user key, a webhook address.
    pub destination: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ChatDestination)]
pub struct ChatDestinationDto {
    pub link: ChatLinkDto,
    /// A secret Bragnan made for this destination (the signing secret of a webhook). Shown this
    /// once: only the sealed destination keeps it.
    pub secret: Option<String>,
}

/// Links the caller with their destination on a one-way chat app (ADR-0106), replacing their
/// previous one there. The service is asked whether it accepts the destination when it can tell.
#[utoipa::path(post, operation_id = "createChatDestination", path = "/api/v1/chats/destinations",
    tag = "chats", request_body = NewChatDestination,
    responses((status = 201, body = ChatDestinationDto), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn create_destination(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<NewChatDestination>,
) -> ApiResult<(StatusCode, Json<ChatDestinationDto>)> {
    let channel = Channel::parse(&body.channel)
        .filter(|c| !c.about().two_way)
        .ok_or_else(|| Error::field("channel", "unsupported"))?;
    let app = state
        .chats
        .get(channel)
        .ok_or_else(|| Error::field("channel", "unsupported"))?;
    if body.destination.len() > 2048 {
        return Err(Error::field("destination", "too_long").into());
    }
    // Each try may call the service: as limited as link codes.
    if !state.auth_limiter.check(&format!("chat-code|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many tries. Try again in a few minutes.",
        )
        .into());
    }
    let found = app.destination(body.destination.trim()).await?;
    let id = links::new_link_id();
    let sealed = state.envelope.seal(
        ctx.tenant_id,
        id,
        links::DESTINATION_PURPOSE,
        found.send_to.as_bytes(),
    )?;
    let sealed = links::SealedDestination {
        key_version: i32::try_from(sealed.key_version).map_err(Error::internal)?,
        wrapped_dek: sealed.wrapped_dek,
        ciphertext: sealed.ciphertext,
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let link = links::add_destination(&mut tx, ctx.scope(), id, channel, &found.label, sealed).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((
        StatusCode::CREATED,
        Json(ChatDestinationDto {
            link: dto(link),
            secret: found.secret,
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
    bragnan_agent::chat::say_unlinked(&state.db, &state.chats, &link).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ChatGroupUpdate)]
pub struct ChatGroupPatch {
    /// Everything the person writes there is answered; otherwise only what mentions the assistant. A group tied to a shared
    /// space is always answered only when the assistant is mentioned.
    pub every_message: Option<bool>,
    /// The shared space to tie it to, of which the person is an owner or administrator; `null` unties it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Uuid>)]
    pub space_id: Option<Option<Uuid>>,
}

/// Changes what the assistant answers in a group. A group is connected from itself, with the command of
/// `GET /chats/channels`.
#[utoipa::path(patch, operation_id = "updateChatGroup", path = "/api/v1/chats/groups/{id}", tag = "chats",
    params(("id" = Uuid, Path)), request_body = ChatGroupPatch,
    responses((status = 200, body = ChatGroupDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_group(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<ChatGroupPatch>,
) -> ApiResult<Json<ChatGroupDto>> {
    if matches!(body.space_id, Some(Some(_))) && !state.cfg.features.has(places::SPACES) {
        return Err(Error::field("space_id", "feature_off").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut group = places::group_of(&mut tx, id).await?;
    if let Some(space) = body.space_id.filter(|s| *s != group.space_id) {
        group = places::set_space(&mut tx, ctx.scope(), id, space).await?;
    }
    if let Some(every) = body.every_message {
        group = places::set_group(&mut tx, id, every).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Json(group_dto(group)))
}

/// Disconnects a group: nothing is answered there any more. Its conversations stay in the app.
#[utoipa::path(delete, operation_id = "deleteChatGroup", path = "/api/v1/chats/groups/{id}", tag = "chats",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete_group(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    places::remove_group(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ChatPlaceUpdate)]
pub struct ChatPlacePatch {
    /// A subject of `GET /memory/contexts`; `null` lets the assistant find it for each request.
    #[schema(required)]
    pub context_id: Option<Uuid>,
}

/// Chooses the subject of the memory a group or a topic is about.
#[utoipa::path(patch, operation_id = "updateChatPlace", path = "/api/v1/chats/places/{id}", tag = "chats",
    params(("id" = Uuid, Path)), request_body = ChatPlacePatch,
    responses((status = 204), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_place(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<ChatPlacePatch>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    places::set_subject(&mut tx, id, body.context_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn handle_all(state: &AppState, channel: Channel, updates: Vec<Inbound>) {
    for u in updates {
        if let Err(e) = bragnan_agent::chat::handle(&state.db, &state.chats, channel, u).await {
            tracing::warn!(channel = channel.as_str(), error = %e, "chat update not handled");
        }
    }
}

/// Longest query string a webhook call may carry.
const MAX_QUERY: usize = 2048;

fn pairs(query: Option<&str>) -> Result<Vec<(String, String)>, Error> {
    let query = query.unwrap_or_default();
    if query.len() > MAX_QUERY {
        return Err(Error::field("query", "too_long"));
    }
    Ok(url::form_urlencoded::parse(query.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect())
}

/// Where a chat app calls this instance: `GET` checks the subscription (Meta echoes a challenge),
/// `POST` brings what happened. Each chat app checks its own secret or signature; an app that is
/// not set up here is not found.
#[utoipa::path(post, operation_id = "chatWebhook", path = "/api/v1/channels/{channel}/webhook", tag = "chats",
    params(("channel" = String, Path, description = "The chat app (`telegram`, `whatsapp`…)")),
    request_body(content = Object, description = "What the chat app sends, in its own format"),
    responses((status = 200), (status = 401, body = Problem), (status = 404, body = Problem)))]
pub async fn webhook(
    State(state): State<AppState>,
    Path(channel): Path<String>,
    method: Method,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let Some((channel, app)) =
        Channel::parse(&channel).and_then(|c| state.chats.get(c).cloned().map(|app| (c, app)))
    else {
        return Err(Error::not_found().into());
    };
    let at = crate::other_domain::called(&state, &headers)
        .await
        .map(|name| bragnan_channels::webhook_url(&format!("https://{name}"), channel.as_str()));
    let headers: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(k, v)| Some((k.as_str().to_owned(), v.to_str().ok()?.to_owned())))
        .collect();
    let query = pairs(query.as_deref())?;
    let hook = Hook {
        at: at.as_deref(),
        get: method == Method::GET,
        headers: &headers,
        query: &query,
        body: &body,
    };
    match app.receive(&hook).await? {
        HookReply::Echo(text) => Ok(text.into_response()),
        HookReply::Json(v) => Ok(axum::Json(v).into_response()),
        HookReply::Updates(updates) => {
            handle_all(&state, channel, updates).await;
            Ok(StatusCode::OK.into_response())
        }
        HookReply::Answer {
            updates,
            content_type,
            body,
        } => {
            handle_all(&state, channel, updates).await;
            Ok(([(header::CONTENT_TYPE, content_type)], body).into_response())
        }
    }
}

/// The subscription check of a chat app (Meta's `hub.challenge`), answered with the challenge.
#[utoipa::path(get, operation_id = "verifyChatWebhook", path = "/api/v1/channels/{channel}/webhook", tag = "chats",
    params(("channel" = String, Path, description = "The chat app (`whatsapp`…)")),
    responses((status = 200, body = String), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn verify(
    state: State<AppState>,
    channel: Path<String>,
    query: RawQuery,
    headers: HeaderMap,
) -> ApiResult<Response> {
    webhook(state, channel, Method::GET, query, headers, Bytes::new()).await
}
