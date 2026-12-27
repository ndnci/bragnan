// A token Gotify would refuse. cspell:ignore Awrong
//! Gotify (ADR-0106, <https://gotify.net/docs/pushmsg>): notifications only, on the server the
//! administrator gives. Each person makes an application in their own Gotify account and gives
//! its token: "only the user who created the application can see its messages". The token only
//! sends messages, and nothing of Gotify's checks one without sending: it is kept sealed, and a
//! person tries it with a test notification.

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, GotifyConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};

use crate::channel::{About, Channel, ChatChannel, Destination, Fut};
use crate::{Api, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "gotify",
    title: "Gotify",
    two_way: false,
    confirmed: false,
    setting: "gotify",
    secret_field: "url",
    link: "",
    stop: "",
    slash: "",
    files: false,
    groups: false,
    topics: "",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.gotify {
        Some(c) => Some(Arc::new(Gotify::new(c)?)),
        None => None,
    })
}

/// Gotify sets no length for a message; this keeps one readable on a phone.
const MAX_MESSAGE: usize = 4000;
const MAX_TITLE: usize = 250;

pub struct Gotify {
    /// The server is the administrator's: it may be on their own network.
    api: Api,
    host: String,
}

impl std::fmt::Debug for Gotify {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gotify")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

/// An application token: printable, without spaces. Its shape changed with Gotify 3
/// (`gtfya.…`; older ones start with `A`), so nothing more is assumed.
fn is_token(t: &str) -> bool {
    (8..=200).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_graphic())
}

impl Gotify {
    pub fn new(cfg: &GotifyConfig) -> Result<Self, Error> {
        let host = url::Url::parse(&cfg.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .ok_or_else(|| Error::field("url", "invalid"))?;
        Ok(Self {
            api: Api::private(&cfg.url, Duration::from_secs(20))?,
            host,
        })
    }
}

impl ChatChannel for Gotify {
    fn channel(&self) -> Channel {
        Channel::GOTIFY
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let message: String = out.text.chars().take(MAX_MESSAGE).collect();
            let mut body = json!({ "message": message });
            if let Some(h) = &out.heading {
                body["title"] = json!(h.chars().take(MAX_TITLE).collect::<String>());
            }
            if out.markdown {
                body["extras"] = json!({ "client::display": { "contentType": "text/markdown" } });
            }
            let client = self.api.client().await?;
            let res = client
                .post(self.api.url("/message"))
                .header("X-Gotify-Key", to)
                .json(&body)
                .send()
                .await
                .map_err(|_| unavailable("Gotify"))?;
            let status = res.status().as_u16();
            let v: Value = res.json().await.unwrap_or(Value::Null);
            match status {
                200 => Ok(v["id"].as_i64().map(|id| id.to_string()).unwrap_or_default()),
                401 | 403 => Err(Error::new(
                    ErrorKind::Forbidden,
                    "Gotify refused the application token.",
                )),
                400..=499 => Err(Error::new(
                    ErrorKind::BadRequest,
                    format!("Gotify refused the message ({status})."),
                )),
                _ => Err(unavailable("Gotify")),
            }
        })
    }

    /// Whether the server and its database are well (`/health`, which needs no token).
    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async move {
            let client = self.api.client().await?;
            let res = client
                .get(self.api.url("/health"))
                .send()
                .await
                .map_err(|_| unavailable("Gotify"))?;
            let v: Value = res.json().await.map_err(|_| unavailable("Gotify"))?;
            if v["health"] == "green" && v["database"] == "green" {
                Ok(())
            } else {
                Err(unavailable("Gotify"))
            }
        })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async move { Some(self.host.clone()) })
    }

    fn destination<'a>(&'a self, given: &'a str) -> Fut<'a, Result<Destination, Error>> {
        Box::pin(async move {
            let token = given.trim();
            if !is_token(token) {
                return Err(Error::field("destination", "invalid"));
            }
            let end: String = token
                .chars()
                .rev()
                .take(3)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            Ok(Destination {
                label: format!("{} · …{end}", self.host),
                send_to: token.to_owned(),
                secret: None,
            })
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::{get, post};
    use std::sync::Mutex;

    const TOKEN: &str = "gtfya.Q2hlY2tlZEJ5QnJhZ25hbg";
    type Seen = Arc<Mutex<Vec<Value>>>;

    async fn message(
        State(seen): State<Seen>,
        headers: HeaderMap,
        body: String,
    ) -> (StatusCode, axum::Json<Value>) {
        if headers.get("x-gotify-key").and_then(|v| v.to_str().ok()) != Some(TOKEN) {
            return (
                StatusCode::UNAUTHORIZED,
                axum::Json(json!({ "error": "Unauthorized", "errorCode": 401,
                    "errorDescription": "you need to provide a valid access token or user credentials to access this api" })),
            );
        }
        seen.lock().unwrap().push(serde_json::from_str(&body).unwrap());
        (
            StatusCode::OK,
            axum::Json(json!({ "id": 25, "appid": 5, "message": "x" })),
        )
    }

    #[tokio::test]
    async fn messages_go_with_the_persons_application_token() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route("/message", post(message))
            .route(
                "/health",
                get(|| async { axum::Json(json!({ "health": "green", "database": "green" })) }),
            )
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let gotify = Gotify::new(&GotifyConfig {
            url: format!("http://{addr}"),
        })
        .unwrap();

        gotify.check().await.unwrap();
        let d = gotify.destination(&format!(" {TOKEN} ")).await.unwrap();
        assert_eq!(
            (d.send_to.as_str(), d.label.as_str()),
            (TOKEN, "127.0.0.1 · …hbg")
        );
        assert!(gotify.destination("with space").await.is_err());

        let id = gotify
            .send(TOKEN, &Outgoing::markdown("**Done**").headed("Backups"))
            .await
            .unwrap();
        assert_eq!(id, "25");
        assert_eq!(
            seen.lock().unwrap()[0],
            json!({ "message": "**Done**", "title": "Backups",
                    "extras": { "client::display": { "contentType": "text/markdown" } } })
        );
        let refused = gotify.send("Awrong", &Outgoing::text("Hi")).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Forbidden);
    }
}
