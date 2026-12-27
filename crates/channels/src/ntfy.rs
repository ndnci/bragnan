// Ids of the examples of ntfy's documentation. cspell:ignore Iyuabi
//! ntfy (ADR-0106, <https://docs.ntfy.sh/publish/>): notifications only. Each person gives a
//! topic of the instance's ntfy server and subscribes to it in the ntfy app; Bragnan publishes
//! there as JSON to the server's root. A topic is the only secret of a public server ("the topic
//! is essentially a password"), so it is sealed like one.

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, NtfyConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};

use crate::channel::{About, Channel, ChatChannel, Destination, Fut};
use crate::{Api, Outgoing, clip_bytes, unavailable};

pub static ABOUT: About = About {
    id: "ntfy",
    title: "ntfy",
    two_way: false,
    confirmed: false,
    setting: "ntfy",
    secret_field: "token",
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
    Ok(match &cfg.ntfy {
        Some(c) => Some(Arc::new(Ntfy::new(c)?)),
        None => None,
    })
}

/// ntfy keeps a message of up to 4,096 bytes; a longer one arrives as a file.
const MAX_MESSAGE: usize = 4096;
/// The title is limited to 1 KB.
const MAX_TITLE: usize = 1024;

pub struct Ntfy {
    /// The server is the administrator's: it may be on their own network.
    api: Api,
    host: String,
    token: Option<String>,
}

impl std::fmt::Debug for Ntfy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ntfy")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

/// `^[-_A-Za-z0-9]{1,64}$`, as the server checks it.
fn is_topic(t: &str) -> bool {
    (1..=64).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Ntfy {
    pub fn new(cfg: &NtfyConfig) -> Result<Self, Error> {
        let api = Api::private(&cfg.url, Duration::from_secs(20))?;
        let host = url::Url::parse(&cfg.url)
            .ok()
            .and_then(|u| {
                let host = u.host_str()?.to_owned();
                Some(match u.port() {
                    Some(p) => format!("{host}:{p}"),
                    None => host,
                })
            })
            .ok_or_else(|| Error::field("url", "invalid"))?;
        Ok(Self {
            api,
            host,
            token: cfg.token.as_ref().map(|t| t.expose().clone()),
        })
    }

    /// The topic a person gave: its name, or its address on this server
    /// (`https://ntfy.sh/my-topic`).
    pub fn topic_of(&self, given: &str) -> Result<String, Error> {
        let given = given.trim();
        let topic = match url::Url::parse(given) {
            Ok(u) if matches!(u.scheme(), "http" | "https") => {
                let host = match (u.host_str(), u.port()) {
                    (Some(h), Some(p)) => format!("{h}:{p}"),
                    (Some(h), None) => h.to_owned(),
                    (None, _) => String::new(),
                };
                if !host.eq_ignore_ascii_case(&self.host) {
                    return Err(Error::field("destination", "other_server"));
                }
                u.path().trim_matches('/').to_owned()
            }
            _ => given.to_owned(),
        };
        if !is_topic(&topic) {
            return Err(Error::field("destination", "invalid"));
        }
        Ok(topic)
    }

    fn refused(status: u16, v: &Value) -> Error {
        let code = v["code"].as_i64().unwrap_or_default();
        match status {
            401 | 403 => Error::new(
                ErrorKind::Forbidden,
                "The ntfy server refused to publish to this topic.",
            ),
            429 if code == 42908 => Error::new(
                ErrorKind::RateLimited,
                "The ntfy server's daily allowance of messages is used up.",
            ),
            429 => Error::new(ErrorKind::RateLimited, "The ntfy server asks to slow down."),
            400..=499 => Error::new(
                ErrorKind::BadRequest,
                format!("The ntfy server refused the message ({code})."),
            ),
            _ => unavailable("ntfy"),
        }
    }
}

impl ChatChannel for Ntfy {
    fn channel(&self) -> Channel {
        Channel::NTFY
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let mut body = json!({
                "topic": to,
                "message": clip_bytes(&out.text, MAX_MESSAGE),
            });
            if let Some(h) = &out.heading {
                body["title"] = json!(clip_bytes(h, MAX_TITLE));
            }
            if out.markdown {
                body["markdown"] = json!(true);
            }
            let client = self.api.client().await?;
            let mut req = client.post(self.api.url("/")).json(&body);
            if let Some(t) = &self.token {
                req = req.bearer_auth(t);
            }
            let res = req.send().await.map_err(|_| unavailable("ntfy"))?;
            let status = res.status().as_u16();
            let v: Value = res.json().await.unwrap_or(Value::Null);
            if status == 200 {
                return Ok(v["id"].as_str().unwrap_or_default().to_owned());
            }
            Err(Self::refused(status, &v))
        })
    }

    /// Whether the server answers and says it is healthy (`/v1/health`). Nothing tells whether the
    /// token may publish without publishing.
    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async move {
            let client = self.api.client().await?;
            let res = client
                .get(self.api.url("/v1/health"))
                .send()
                .await
                .map_err(|_| unavailable("ntfy"))?;
            let v: Value = res.json().await.map_err(|_| unavailable("ntfy"))?;
            if v["healthy"].as_bool() == Some(true) {
                Ok(())
            } else {
                Err(unavailable("ntfy"))
            }
        })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async move { Some(self.host.clone()) })
    }

    /// A topic name; ntfy cannot tell whether Bragnan may publish there without publishing.
    fn destination<'a>(&'a self, given: &'a str) -> Fut<'a, Result<Destination, Error>> {
        Box::pin(async move {
            let topic = self.topic_of(given)?;
            let start: String = topic.chars().take(2).collect();
            Ok(Destination {
                label: format!("{}/{start}…", self.host),
                send_to: topic,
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
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use std::sync::Mutex;

    type Seen = Arc<Mutex<Vec<(Option<String>, Value)>>>;

    async fn publish(
        State(seen): State<Seen>,
        headers: HeaderMap,
        body: String,
    ) -> (axum::http::StatusCode, axum::Json<Value>) {
        let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        seen.lock().unwrap().push((auth, body.clone()));
        if body["topic"] == "closed" {
            return (
                axum::http::StatusCode::FORBIDDEN,
                axum::Json(json!({ "code": 40301, "http": 403, "error": "forbidden" })),
            );
        }
        (
            axum::http::StatusCode::OK,
            axum::Json(json!({ "id": "xE73Iyuabi", "event": "message", "topic": body["topic"] })),
        )
    }

    #[tokio::test]
    async fn topics_are_checked_and_messages_published_as_json() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route("/", post(publish))
            .route(
                "/v1/health",
                get(|| async { axum::Json(json!({ "healthy": true })) }),
            )
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let ntfy = Ntfy::new(&NtfyConfig {
            url: format!("http://{addr}"),
            token: Some(bragnan_core::redact::Secret::new(
                "tk_0123456789abcdefghijklmnopqrs".into(),
            )),
        })
        .unwrap();

        ntfy.check().await.unwrap();
        let d = ntfy
            .destination(&format!("http://{addr}/bragnan-ted_42"))
            .await
            .unwrap();
        assert_eq!(d.send_to, "bragnan-ted_42");
        assert_eq!(d.label, format!("{addr}/br…"));
        assert!(d.secret.is_none());
        assert_eq!(ntfy.topic_of(" alerts ").unwrap(), "alerts");
        for bad in ["a/b", "two words", "", &"x".repeat(65)] {
            assert_eq!(
                ntfy.topic_of(bad).unwrap_err().kind,
                ErrorKind::Validation,
                "{bad}"
            );
        }
        assert!(ntfy.topic_of("https://ntfy.example.org/alerts").is_err());

        let id = ntfy
            .send("alerts", &Outgoing::text("The backup is done.").headed("Server"))
            .await
            .unwrap();
        assert_eq!(id, "xE73Iyuabi");
        let (auth, body) = seen.lock().unwrap()[0].clone();
        assert_eq!(auth.as_deref(), Some("Bearer tk_0123456789abcdefghijklmnopqrs"));
        assert_eq!(
            body,
            json!({ "topic": "alerts", "message": "The backup is done.", "title": "Server" })
        );
        let long = "é".repeat(3000);
        ntfy.send("alerts", &Outgoing::markdown(long)).await.unwrap();
        let body = seen.lock().unwrap()[1].1.clone();
        assert!(body["message"].as_str().unwrap().len() <= MAX_MESSAGE);
        assert_eq!(body["markdown"], json!(true));

        let refused = ntfy.send("closed", &Outgoing::text("Hi")).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Forbidden);
    }
}
