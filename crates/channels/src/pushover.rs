//! Pushover (ADR-0106, <https://pushover.net/api>): notifications only, from an application the
//! administrator registered. Each person gives their user key (or a group key), and the names of
//! their devices when not all of them should ring; Pushover checks both before they are kept.
//! Every message counts against the monthly allowance of the account that owns the application.

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, PushoverConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};

use crate::channel::{About, Channel, ChatChannel, Destination, Fut};
use crate::{Api, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "pushover",
    title: "Pushover",
    two_way: false,
    confirmed: false,
    setting: "pushover",
    secret_field: "token",
    link: "",
    stop: "",
    slash: "",
    files: false,
    groups: false,
    topics: "",
    window_hours: None,
    // Each message counts against the month's allowance.
    batches: true,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.pushover {
        Some(c) => Some(Arc::new(Pushover::new(c)?)),
        None => None,
    })
}

/// "Messages are currently limited to 1024 UTF-8 characters, with a title of up to 250."
const MAX_MESSAGE: usize = 1024;
const MAX_TITLE: usize = 250;

pub struct Pushover {
    api: Api,
    token: String,
}

impl std::fmt::Debug for Pushover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pushover").finish_non_exhaustive()
    }
}

/// A person's destination: their user or group key, then the devices, if any.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub user: String,
    pub devices: Option<String>,
}

/// User and group keys are 30 letters and digits.
fn is_key(k: &str) -> bool {
    k.len() == 30 && k.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A device name: up to 25 of `[A-Za-z0-9_-]`.
fn is_device(d: &str) -> bool {
    (1..=25).contains(&d.len())
        && d.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl Target {
    /// `KEY`, or `KEY phone,tablet`.
    pub fn parse(given: &str) -> Option<Self> {
        let mut parts = given.split_whitespace();
        let user = parts.next().filter(|k| is_key(k))?.to_owned();
        let devices = match parts.next() {
            Some(d) => {
                let names: Vec<&str> = d.split(',').collect();
                if names.len() > 10 || !names.iter().all(|n| is_device(n)) {
                    return None;
                }
                Some(names.join(","))
            }
            None => None,
        };
        parts.next().is_none().then_some(Self { user, devices })
    }

    fn write(&self) -> String {
        match &self.devices {
            Some(d) => format!("{} {d}", self.user),
            None => self.user.clone(),
        }
    }
}

impl Pushover {
    pub fn new(cfg: &PushoverConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(20))?,
            token: cfg.token.expose().clone(),
        })
    }

    /// Posts to the API; the answer's `status` is 1 when it was accepted. A refusal (4xx) is never
    /// tried again: Pushover blocks addresses that keep sending invalid requests.
    async fn call(&self, path: &str, body: &Value) -> Result<(u16, Value), Error> {
        let client = self.api.client().await?;
        let res = client
            .post(self.api.url(path))
            .json(body)
            .send()
            .await
            .map_err(|_| unavailable("Pushover"))?;
        let status = res.status().as_u16();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if status >= 500 || (status < 400 && status != 200) {
            return Err(unavailable("Pushover"));
        }
        Ok((status, v))
    }

    fn token_refused(v: &Value) -> bool {
        v["token"] == "invalid"
    }
}

impl ChatChannel for Pushover {
    fn channel(&self) -> Channel {
        Channel::PUSHOVER
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let target = Target::parse(to).ok_or_else(|| Error::field("destination", "invalid"))?;
            // Plain text: Pushover's HTML has five tags and is only shown once the app is open.
            let text = if out.markdown {
                out.rich().text
            } else {
                out.text.clone()
            };
            let mut body = json!({
                "token": self.token,
                "user": target.user,
                "message": crate::clip_chars(&text, MAX_MESSAGE),
            });
            if let Some(d) = &target.devices {
                body["device"] = json!(d);
            }
            if let Some(h) = &out.heading {
                body["title"] = json!(crate::clip_chars(h, MAX_TITLE));
            }
            let (status, v) = self.call("/1/messages.json", &body).await?;
            if v["status"].as_i64() == Some(1) {
                return Ok(v["request"].as_str().unwrap_or_default().to_owned());
            }
            Err(match status {
                429 => Error::new(
                    ErrorKind::RateLimited,
                    "The Pushover application has used up its messages for this month.",
                ),
                _ if Self::token_refused(&v) => {
                    Error::new(ErrorKind::Forbidden, "Pushover refused the application's token.")
                }
                _ => Error::new(
                    ErrorKind::BadRequest,
                    "Pushover refused the message: the user key or a device is no longer valid.",
                ),
            })
        })
    }

    /// Pushover answers a validation without a user by naming what is wrong: the token too when
    /// it is. Nothing is sent and nothing counts.
    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async move {
            let (_, v) = self
                .call(
                    "/1/users/validate.json",
                    &json!({ "token": self.token, "user": "" }),
                )
                .await?;
            if Self::token_refused(&v) {
                return Err(Error::new(
                    ErrorKind::Unauthenticated,
                    "Pushover refused the application's token.",
                ));
            }
            Ok(())
        })
    }

    /// Asks Pushover whether the key (and the devices) can receive: "status set to 1 if the user
    /// is valid and has at least one active device".
    fn destination<'a>(&'a self, given: &'a str) -> Fut<'a, Result<Destination, Error>> {
        Box::pin(async move {
            let target = Target::parse(given).ok_or_else(|| Error::field("destination", "invalid"))?;
            let mut body = json!({ "token": self.token, "user": target.user });
            if let Some(d) = &target.devices {
                body["device"] = json!(d);
            }
            let (_, v) = self.call("/1/users/validate.json", &body).await?;
            if Self::token_refused(&v) {
                return Err(Error::new(
                    ErrorKind::Unavailable,
                    "Pushover refused the instance's application token.",
                ));
            }
            if v["status"].as_i64() != Some(1) {
                return Err(Error::field("destination", "refused"));
            }
            let end = &target.user[target.user.len() - 4..];
            let label = match &target.devices {
                Some(d) => format!("…{end} · {}", d.replace(',', ", ")),
                None => format!("…{end}"),
            };
            Ok(Destination {
                send_to: target.write(),
                label,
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
    use axum::extract::{Path, State};
    use axum::http::StatusCode;
    use axum::routing::post;
    use std::sync::Mutex;

    const USER: &str = "UserKeyOfAdaForBragnanTest0001";
    const APP: &str = "AppTokenOfBragnanTests00000001";
    type Seen = Arc<Mutex<Vec<(String, Value)>>>;

    async fn api(
        State(seen): State<Seen>,
        Path(call): Path<String>,
        body: String,
    ) -> (StatusCode, axum::Json<Value>) {
        let body: Value = serde_json::from_str(&body).unwrap();
        seen.lock().unwrap().push((call.clone(), body.clone()));
        let refused = |field: &str| {
            let mut v = json!({ "status": 0, "errors": [format!("{field} is invalid")], "request": "r" });
            v[field] = json!("invalid");
            (StatusCode::BAD_REQUEST, axum::Json(v))
        };
        if body["token"] != APP {
            return refused("token");
        }
        if body["user"] != USER || body["device"] == "tv" {
            return refused("user");
        }
        let ok = match call.as_str() {
            "messages.json" => json!({ "status": 1, "request": "647d2300-702c-4b38-8b2f-d56326ae460b" }),
            _ => {
                json!({ "status": 1, "devices": ["phone", "tablet"], "licenses": ["Android"], "request": "r" })
            }
        };
        (StatusCode::OK, axum::Json(ok))
    }

    #[test]
    fn keys_and_devices_are_read() {
        assert_eq!(
            Target::parse(&format!("{USER} phone,tablet")),
            Some(Target {
                user: USER.into(),
                devices: Some("phone,tablet".into())
            })
        );
        assert_eq!(Target::parse(USER).unwrap().devices, None);
        for bad in ["short", &format!("{USER} a b"), &format!("{USER} bad/name"), ""] {
            assert_eq!(Target::parse(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn keys_are_validated_before_they_are_kept_and_messages_are_plain() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route("/1/users/{call}", post(api))
            .route("/1/{call}", post(api))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let make = |token: &str| {
            Pushover::new(&PushoverConfig {
                token: bragnan_core::redact::Secret::new(token.into()),
                api_url: url.clone(),
            })
            .unwrap()
        };
        let pushover = make(APP);

        pushover.check().await.unwrap();
        assert_eq!(
            make(&"b".repeat(30)).check().await.unwrap_err().kind,
            ErrorKind::Unauthenticated
        );
        let d = pushover.destination(&format!("{USER} phone")).await.unwrap();
        assert_eq!(d.send_to, format!("{USER} phone"));
        assert_eq!(d.label, "…0001 · phone");
        let refused = pushover.destination(&format!("{USER} tv")).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Validation);

        let id = pushover
            .send(
                USER,
                &Outgoing::markdown("The **backup** is done.").headed("Server"),
            )
            .await
            .unwrap();
        assert_eq!(id, "647d2300-702c-4b38-8b2f-d56326ae460b");
        let (_, sent) = seen.lock().unwrap().last().unwrap().clone();
        assert_eq!(
            sent,
            json!({ "token": APP, "user": USER, "message": "The backup is done.", "title": "Server" })
        );
    }
}
