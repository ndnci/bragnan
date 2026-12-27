//! Talking with Bragnan in real time (ADR-0203): what one talks with, and the connection of a talk.
//!
//! A talk is opened with a ticket, which an ordinary request gives: a browser signs a WebSocket by itself, whichever
//! page opens it, and only a page of Bragnan can make that request.

use axum::{
    Json,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::StatusCode,
    response::Response,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use bragnan_agent::talks::{self, Choice, Event, FromPerson, Place, TalkService, ToPerson};
use bragnan_core::error::Error;
use bragnan_db::db_err;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// A picture, as text. Of sound, devices send ten pieces a second.
const MAX_MESSAGE: usize = talks::PICTURE / 3 * 4 + 1024;

#[derive(Serialize, ToSchema)]
pub struct TalkDto {
    /// Whether an administrator lets people talk in real time.
    pub offered: bool,
    /// The services of the person that can, theirs first. Empty: a provider that can is to be added.
    pub services: Vec<TalkService>,
    pub choice: Choice,
    /// A talk ends by itself after this many minutes.
    pub longest_minutes: u64,
}

fn dto(state: &AppState, services: Vec<TalkService>, choice: Choice) -> TalkDto {
    TalkDto {
        offered: state.cfg.features.has(talks::FEATURE),
        services,
        choice,
        longest_minutes: talks::LONGEST.as_secs() / 60,
    }
}

/// What the person talks with in real time, and what they could.
#[utoipa::path(get, operation_id = "getTalk", path = "/api/v1/voice/talk", tag = "voice",
    responses((status = 200, body = TalkDto)))]
pub async fn get(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<TalkDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let services = talks::services(&mut tx).await?;
    let choice = talks::choice(&mut tx).await?;
    Ok(Json(dto(&state, services, choice)))
}

/// Chooses the service, the model and the voice of the talks; what is left empty is the usual one.
#[utoipa::path(put, operation_id = "setTalk", path = "/api/v1/voice/talk", tag = "voice",
    request_body = Choice,
    responses((status = 200, body = TalkDto), (status = 422, body = Problem)))]
pub async fn set(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Choice>,
) -> ApiResult<Json<TalkDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let choice = talks::choose(&mut tx, ctx.scope(), req).await?;
    let services = talks::services(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(dto(&state, services, choice)))
}

#[derive(Serialize, ToSchema)]
pub struct TalkTicket {
    /// Opens the talk, once, within a minute: a WebSocket to `/api/v1/voice/talks/{ticket}`.
    pub ticket: Uuid,
    /// Samples a second of the sound, both ways: 16 bits, one channel.
    pub rate: u32,
}

/// Begins a talk in real time. Its connection carries sound as binary messages, both ways, and as text what happens
/// (`TalkEvent`) one way, `{"type":"unplayed","ms":…}`, `{"type":"shown","jpeg":…}` (base64) or `{"type":"stop"}` the
/// other.
#[utoipa::path(post, operation_id = "beginTalk", path = "/api/v1/voice/talks", tag = "voice",
    responses((status = 201, body = TalkTicket), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn begin(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<(StatusCode, Json<TalkTicket>)> {
    if !state.cfg.features.has(talks::FEATURE) {
        return Err(Error::field("talk", "feature_off").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let sees = state.cfg.features.has(talks::SIGHT);
    let plan = talks::plan(&mut tx, &state.envelope, ctx.scope(), sees).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((
        StatusCode::CREATED,
        Json(TalkTicket {
            ticket: talks::ticket(ctx.user_id, plan),
            rate: bragnan_providers::talk::RATE,
        }),
    ))
}

/// The connection of a talk that was just begun.
#[utoipa::path(get, operation_id = "holdTalk", path = "/api/v1/voice/talks/{ticket}", tag = "voice",
    params(("ticket" = Uuid, Path)),
    responses((status = 101, description = "The talk, as a WebSocket", body = Event), (status = 404, body = Problem)))]
pub async fn hold(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(ticket): Path<Uuid>,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    let plan = talks::redeem(ctx.user_id, ticket).ok_or_else(Error::not_found)?;
    let place = Place {
        db: state.db.clone(),
        hub: state.hub.clone(),
        mode: state.cfg.mode,
        scope: ctx.scope(),
    };
    Ok(upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| async move {
            let (device, from_device) = mpsc::channel(256);
            let (told, to_device) = mpsc::channel(256);
            tokio::join!(
                talks::hold(place, plan, from_device, told),
                carry(socket, device, to_device)
            );
        }))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Told {
    Unplayed { ms: u32 },
    Shown { jpeg: String },
    Stop,
}

/// Between the device and the talk, until either is over.
async fn carry(socket: WebSocket, device: mpsc::Sender<FromPerson>, mut told: mpsc::Receiver<ToPerson>) {
    let (mut out, mut from) = socket.split();
    let mut device = Some(device);
    loop {
        tokio::select! {
            what = told.recv() => {
                let message = match what {
                    Some(ToPerson::Sound(bytes)) => Message::Binary(bytes.into()),
                    Some(ToPerson::Tell(event)) => match serde_json::to_string(&event) {
                        Ok(text) => Message::Text(text.into()),
                        Err(_) => continue,
                    },
                    None => {
                        let _ = out.close().await;
                        return;
                    }
                };
                if out.send(message).await.is_err() {
                    return;
                }
            }
            came = from.next(), if device.is_some() => {
                let what = match came {
                    Some(Ok(Message::Binary(bytes))) => FromPerson::Sound(bytes.to_vec()),
                    Some(Ok(Message::Text(text))) => match serde_json::from_str(text.as_str()) {
                        Ok(Told::Unplayed { ms }) => FromPerson::Unplayed(ms),
                        Ok(Told::Shown { jpeg }) => match STANDARD.decode(jpeg) {
                            Ok(bytes) => FromPerson::Sight(bytes),
                            Err(_) => continue,
                        },
                        Ok(Told::Stop) => FromPerson::Stop,
                        Err(_) => continue,
                    },
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => {
                        // The talk ends when nothing can come from the device any more.
                        device = None;
                        continue;
                    }
                };
                if let Some(d) = &device
                    && d.send(what).await.is_err()
                {
                    device = None;
                }
            }
        }
    }
}
