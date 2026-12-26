//! The connection a chat app keeps open to send what is written to the bot (Discord's Gateway,
//! Slack's Socket Mode, Mattermost, Rocket.Chat): opened through the egress guard, read by the
//! worker's poll loop ([`crate::ChatChannel::poll`]), which opens it again when it closes.

use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_net::Policy;
use bragnan_net::ws::{self, Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;

use crate::unavailable;

/// Largest message read: an event of a chat app is a few kilobytes, but Discord describes a whole server in one.
const MAX_MESSAGE: usize = 8 << 20;

/// How long one poll waits for news, like Telegram's long polling.
pub(crate) const WAIT: Duration = Duration::from_secs(25);

pub(crate) async fn open(
    url: &str,
    policy: Policy,
    headers: &[(&str, &str)],
    app: &str,
) -> Result<WebSocket, Error> {
    ws::connect(url, policy, headers, MAX_MESSAGE)
        .await
        .map_err(|_| unavailable(app))
}

/// What came: a JSON message, nothing before `until`, or the end of the connection (an error).
pub(crate) enum Read {
    Json(Value),
    Quiet,
}

/// Reads the next JSON message, waiting at most until `until`. Pings are answered by the
/// WebSocket itself; a closed connection is an error, so that the caller opens a new one.
pub(crate) async fn read(ws: &mut WebSocket, until: tokio::time::Instant, app: &str) -> Result<Read, Error> {
    read_or_code(ws, until).await.map_err(|_| unavailable(app))
}

/// [`read`]; when the connection is closed, the code the service gave, if any.
pub(crate) async fn read_or_code(
    ws: &mut WebSocket,
    until: tokio::time::Instant,
) -> Result<Read, Option<u16>> {
    loop {
        let next = match tokio::time::timeout_at(until, ws.next()).await {
            Err(_) => return Ok(Read::Quiet),
            Ok(next) => next,
        };
        match next {
            Some(Ok(Message::Text(t))) => {
                if let Ok(v) = serde_json::from_str(t.as_str()) {
                    return Ok(Read::Json(v));
                }
            }
            Some(Ok(Message::Binary(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
            Some(Ok(Message::Close(why))) => return Err(why.map(|w| w.code.into())),
            Some(Err(_)) | None => return Err(None),
        }
    }
}

pub(crate) async fn send(ws: &mut WebSocket, v: &Value, app: &str) -> Result<(), Error> {
    ws.send(Message::text(v.to_string()))
        .await
        .map_err(|_| unavailable(app))
}

/// A WebSocket ping, for servers that close a quiet connection.
pub(crate) async fn ping(ws: &mut WebSocket, app: &str) -> Result<(), Error> {
    ws.send(Message::Ping(Vec::new().into()))
        .await
        .map_err(|_| unavailable(app))
}

/// `https://host/path` as `wss://host/path` (and `http` as `ws`, for local test servers).
pub(crate) fn ws_url(http: &str) -> String {
    if let Some(rest) = http.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = http.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        http.to_owned()
    }
}
