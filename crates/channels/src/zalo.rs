//! A bot of the Zalo Bot Platform (ADR-0105, <https://bot.zapps.me/docs/>). The worker points the
//! bot at this instance's webhook with a secret derived from its token, which Zalo puts in the
//! `X-Bot-Api-Secret-Token` header of every call. Zalo has no buttons: answers are numbered.
//! Every message sent counts against the bot's monthly allowance, so notifications are gathered.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::hmac;
use bragnan_core::config::{Config, ZaloConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::RequestBuilder;
use bragnan_net::reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::{Api, Attached, Inbound, Kind, Outgoing, hex, unavailable};

pub static ABOUT: About = About {
    id: "zalo",
    title: "Zalo",
    two_way: true,
    confirmed: false,
    setting: "zalo",
    secret_field: "token",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: false,
    topics: "",
    window_hours: None,
    // The free plan allows a few thousand messages a month.
    batches: true,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.zalo {
        Some(c) => Some(Arc::new(Zalo::new(c)?)),
        None => None,
    })
}

/// Zalo takes 2,000 characters in a message and in a caption.
const MAX_TEXT: usize = 2000;

pub struct Zalo {
    api: Api,
    token: String,
    /// What Zalo sends back in `X-Bot-Api-Secret-Token`.
    secret: String,
}

impl std::fmt::Debug for Zalo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Zalo").finish_non_exhaustive()
    }
}

impl Zalo {
    pub fn new(cfg: &ZaloConfig) -> Result<Self, Error> {
        let token = cfg.token.expose().clone();
        // The webhook's secret is the token's own, so that nobody has one more value to keep.
        let key = hmac::Key::new(hmac::HMAC_SHA256, token.as_bytes());
        let secret = hex(hmac::sign(&key, b"bragnan zalo webhook").as_ref());
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            token,
            secret,
        })
    }

    /// What a call carries: a message of a person in a chat with the bot, or nothing to answer
    /// (groups, the bot's own messages).
    pub fn parse(event: &Value) -> Option<Inbound> {
        let name = event["event_name"].as_str()?;
        if !name.starts_with("message.") {
            return None;
        }
        let m = &event["message"];
        if m["chat"]["chat_type"].as_str() != Some("PRIVATE") || m["from"]["is_bot"].as_bool() == Some(true) {
            return None;
        }
        let from = m["chat"]["id"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 64)?;
        let id = m["message_id"].as_str().filter(|id| id.len() <= 64)?;
        let kind = match (name, m["text"].as_str()) {
            ("message.text.received", Some(text)) => Kind::Text {
                name: m["from"]["display_name"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(120)
                    .collect(),
                text: text.to_owned(),
            },
            _ => {
                let of = |key: &str, voice: bool| {
                    Attached::new(m[key].as_str()).map(|f| f.named(m["file_name"].as_str()).spoken(voice))
                };
                let file = of("photo_url", false)
                    .or_else(|| of("voice_url", true))
                    .or_else(|| of("file_url", false));
                let caption = m["caption"].as_str().filter(|_| file.is_some());
                Kind::said(
                    m["from"]["display_name"].as_str().unwrap_or_default(),
                    caption.unwrap_or_default(),
                    file.into_iter().collect(),
                )
            }
        };
        Some(Inbound {
            at: crate::At::default(),
            update_id: id.to_owned(),
            from: from.to_owned(),
            lang: None,
            kind,
        })
    }

    async fn call(
        &self,
        method: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let url = self.api.url(&format!("/bot{}/{method}", self.token));
        let res = fill(client.post(url))
            .send()
            .await
            .map_err(|_| unavailable("Zalo"))?;
        let v: Value = res.json().await.map_err(|_| unavailable("Zalo"))?;
        if v["ok"].as_bool() == Some(true) {
            return Ok(v["result"].clone());
        }
        let code = v["error_code"].as_i64().unwrap_or_default();
        let kind = match code {
            401 => ErrorKind::Unauthenticated,
            410 | 422 => ErrorKind::Forbidden,
            400 | 423 | 424 => ErrorKind::BadRequest,
            429 => ErrorKind::RateLimited,
            _ => ErrorKind::Unavailable,
        };
        let message = match code {
            401 => "Zalo refused the bot's token.".to_owned(),
            429 => "The Zalo bot has used up its messages for this month.".to_owned(),
            423 => "Zalo refused the message as sensitive.".to_owned(),
            _ => format!("Zalo refused the request ({code})."),
        };
        Err(Error::new(kind, message))
    }
}

impl ChatChannel for Zalo {
    fn channel(&self) -> Channel {
        Channel::ZALO
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let text = out.rich_headed().fit(MAX_TEXT, crate::format::Rich::markdown);
            let body = json!({ "chat_id": to, "text": text, "parse_mode": "markdown" });
            let v = self.call("sendMessage", |r| r.json(&body)).await?;
            Ok(v["message_id"].as_str().unwrap_or_default().to_owned())
        })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let photo = Part::bytes(png)
                .file_name("chart.png")
                .mime_str("image/png")
                .map_err(Error::internal)?;
            let mut form = Form::new().text("chat_id", to.to_owned()).part("photo", photo);
            let caption: String = caption.chars().take(MAX_TEXT).collect();
            if !caption.trim().is_empty() {
                form = form.text("caption", caption);
            }
            self.call("sendPhoto", |r| r.multipart(form)).await.map(|_| ())
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            let body = json!({ "chat_id": to, "action": "typing" });
            let _ = self.call("sendChatAction", |r| r.json(&body)).await;
        })
    }

    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if hook.get {
            return Err(Error::not_found());
        }
        let given = hook.header("x-bot-api-secret-token").unwrap_or_default();
        if aws_lc_rs::constant_time::verify_slices_are_equal(given.as_bytes(), self.secret.as_bytes())
            .is_err()
        {
            return Err(Error::new(
                ErrorKind::Unauthenticated,
                "Invalid or missing secret.",
            ));
        }
        let event: Value = serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
        Ok(HookReply::Updates(Self::parse(&event).into_iter().collect()))
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move { crate::media::at_address(&file.id, self.api.policy(), "Zalo", max).await })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.call("getMe", |r| r).await.map(|_| ()) })
    }

    /// Zalo is told the address once the server starts; `None` takes it away.
    fn set_webhook<'a>(&'a self, url: Option<&'a str>) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            match url {
                Some(url) => {
                    let body = json!({ "url": url, "secret_token": self.secret });
                    self.call("setWebhook", |r| r.json(&body)).await.map(|_| ())
                }
                None => self.call("deleteWebhook", |r| r).await.map(|_| ()),
            }
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::extract::{Path, State};
    use axum::routing::post;
    use std::sync::Mutex;

    fn event(chat_type: &str) -> Value {
        json!({ "event_name": "message.text.received",
                "message": { "message_id": "2d758cb5e222177a4e35", "date": 1_750_316_131_602_i64,
                             "message_type": "CHAT_TEXT",
                             "from": { "id": "6ede9afa66b88fe6d6a9", "display_name": "Ted", "is_bot": false },
                             "chat": { "id": "6ede9afa66b88fe6d6a9", "chat_type": chat_type },
                             "text": "link 123456" } })
    }

    #[test]
    fn private_messages_are_read_groups_are_not() {
        assert_eq!(
            Zalo::parse(&event("PRIVATE")),
            Some(Inbound {
                at: crate::At::default(),
                update_id: "2d758cb5e222177a4e35".into(),
                from: "6ede9afa66b88fe6d6a9".into(),
                lang: None,
                kind: Kind::Text {
                    name: "Ted".into(),
                    text: "link 123456".into()
                },
            })
        );
        assert!(Zalo::parse(&event("GROUP")).is_none());
        let mut sticker = event("PRIVATE");
        sticker["event_name"] = json!("message.sticker.received");
        assert_eq!(Zalo::parse(&sticker).unwrap().kind, Kind::Other);
    }

    type Seen = Arc<Mutex<Vec<(String, Value)>>>;

    async fn api(State(seen): State<Seen>, Path(method): Path<String>, body: String) -> axum::Json<Value> {
        let body = serde_json::from_str(&body).unwrap_or(Value::Null);
        seen.lock().unwrap().push((method.clone(), body));
        axum::Json(match method.as_str() {
            "sendMessage" => json!({ "ok": true, "result": { "message_id": "82599fa32f56d00e8941" } }),
            "setWebhook" => json!({ "ok": true, "result": { "url": "x" } }),
            _ => json!({ "ok": false, "error_code": 401, "description": "Unauthorized" }),
        })
    }

    #[tokio::test]
    async fn the_webhook_carries_a_secret_of_the_token_and_answers_go_as_markdown() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route("/bot1234567890:AbCd/{method}", post(api))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let zalo = Zalo::new(&ZaloConfig {
            token: bragnan_core::redact::Secret::new("1234567890:AbCd".into()),
            api_url: url,
        })
        .unwrap();

        zalo.set_webhook(Some("https://b.example.test/api/v1/channels/zalo/webhook"))
            .await
            .unwrap();
        let secret = seen.lock().unwrap()[0].1["secret_token"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(secret.len(), 64);
        let hook = |given: &str| {
            let headers = vec![("x-bot-api-secret-token".to_owned(), given.to_owned())];
            let body = event("PRIVATE").to_string();
            zalo.webhook(&Hook {
                at: None,
                get: false,
                headers: &headers,
                query: &[],
                body: body.as_bytes(),
            })
        };
        assert!(matches!(hook(&secret), Ok(HookReply::Updates(u)) if u.len() == 1));
        assert_eq!(hook("wrong").unwrap_err().kind, ErrorKind::Unauthenticated);

        let id = zalo
            .send("6ede9afa66b88fe6d6a9", &Outgoing::markdown("**Hi** Ted"))
            .await
            .unwrap();
        assert_eq!(id, "82599fa32f56d00e8941");
        let sent = seen.lock().unwrap()[1].1.clone();
        assert_eq!(
            sent,
            json!({ "chat_id": "6ede9afa66b88fe6d6a9", "text": "**Hi** Ted", "parse_mode": "markdown" })
        );
        assert_eq!(zalo.check().await.unwrap_err().kind, ErrorKind::Unauthenticated);
    }
}
