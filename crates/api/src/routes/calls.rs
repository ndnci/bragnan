//! The sound of a phone call placed for a person (ADR-0205), as Twilio brings it: a WebSocket that begins with a word
//! only the call knows, then pieces of sound both ways.
//! <https://www.twilio.com/docs/voice/media-streams/websocket-messages>

use std::time::Duration;

use axum::{
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::Response,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use bragnan_agent::calls::{self, FromPhone, ToPhone};
use bragnan_agent::talks::Place;
use bragnan_core::error::Error;
use bragnan_db::Scope;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{
    error::{ApiResult, Problem},
    state::AppState,
};

/// A piece of sound is a fiftieth of a second.
const MAX_MESSAGE: usize = 64 * 1024;
/// How long a connection has to say which call it is.
const SAYS_WHO: Duration = Duration::from_secs(10);

/// The sound of a call, brought by the telephone service. For it alone: it says the word that the call was placed with.
#[utoipa::path(get, operation_id = "holdCall", path = "/api/v1/calls/{id}", tag = "voice",
    params(("id" = Uuid, Path)),
    responses((status = 101, description = "The call, as a WebSocket"), (status = 404, body = Problem)))]
pub async fn hold(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    if !state.cfg.features.has(calls::FEATURE) {
        return Err(Error::not_found().into());
    }
    Ok(upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| carry(state, id, socket)))
}

#[derive(Deserialize)]
struct Began {
    #[serde(rename = "streamSid")]
    stream: String,
    start: Start,
}

#[derive(Deserialize)]
struct Start {
    #[serde(rename = "customParameters")]
    custom: Custom,
}

#[derive(Deserialize)]
struct Custom {
    word: String,
}

/// The first message that says which call it is.
async fn began(socket: &mut WebSocket) -> Option<Began> {
    let wait = async {
        // `connected` comes first.
        for _ in 0..5 {
            let Ok(Message::Text(text)) = socket.recv().await? else {
                continue;
            };
            let v: Value = serde_json::from_str(text.as_str()).ok()?;
            if v["event"] == "start" {
                return serde_json::from_value(v).ok();
            }
        }
        None
    };
    tokio::time::timeout(SAYS_WHO, wait).await.ok().flatten()
}

async fn carry(state: AppState, id: Uuid, mut socket: WebSocket) {
    let Some(began) = began(&mut socket).await else {
        return;
    };
    let place = Place {
        db: state.db.clone(),
        hub: state.hub.clone(),
        mode: state.cfg.mode,
        // That of the person of the call, once its word was read.
        scope: Scope {
            tenant_id: Uuid::nil(),
            user_id: Uuid::nil(),
        },
    };
    let call = match calls::answered(place, &state.envelope, id, &began.start.custom.word).await {
        Ok(call) => call,
        Err(e) => {
            tracing::warn!(error = %e.message, "a call could not be held");
            return;
        }
    };
    let (phone, from_phone) = mpsc::channel(256);
    let (says, to_phone) = mpsc::channel(256);
    tokio::join!(
        calls::hold(call, from_phone, says),
        both_ways(socket, &began.stream, phone, to_phone)
    );
}

/// Between the telephone and the model, until either leaves. Twilio ends the call when this connection closes.
async fn both_ways(
    mut socket: WebSocket,
    stream: &str,
    phone: mpsc::Sender<FromPhone>,
    mut says: mpsc::Receiver<ToPhone>,
) {
    let (mut last, mut rest) = (0, Vec::new());
    loop {
        tokio::select! {
            what = says.recv() => {
                let message = match what {
                    Some(ToPhone::Sound(bytes)) => {
                        let payload = STANDARD.encode(calls::to_phone(&bytes, &mut rest));
                        json!({ "event": "media", "streamSid": stream, "media": { "payload": payload } })
                    }
                    Some(ToPhone::Hush) => {
                        rest.clear();
                        json!({ "event": "clear", "streamSid": stream })
                    }
                    Some(ToPhone::Keys(digits)) => {
                        json!({ "event": "dtmf", "streamSid": stream, "dtmf": { "digits": digits } })
                    }
                    None => {
                        let _ = socket.send(Message::Close(None)).await;
                        return;
                    }
                };
                if socket.send(Message::Text(message.to_string().into())).await.is_err() {
                    return;
                }
            }
            came = socket.recv() => {
                let text = match came {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Binary(_) | Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => {
                        let _ = phone.send(FromPhone::Left).await;
                        return;
                    }
                };
                let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                let what = match v["event"].as_str() {
                    Some("media") => {
                        let Some(bytes) = v["media"]["payload"].as_str().and_then(|p| STANDARD.decode(p).ok())
                        else {
                            continue;
                        };
                        FromPhone::Sound(calls::from_phone(&bytes, &mut last))
                    }
                    Some("stop") => FromPhone::Left,
                    _ => continue,
                };
                // The model has left: what it still says is told first, above.
                if phone.send(what).await.is_err() {
                    continue;
                }
            }
        }
    }
}
