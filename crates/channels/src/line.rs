//! A LINE Official Account through the Messaging API (ADR-0103,
//! <https://developers.line.biz/en/reference/messaging-api/>). LINE calls the webhook with the
//! body signed with the channel secret (`x-line-signature`, base64 HMAC-SHA256). Answers are pushed
//! (replies would have to come within a minute), and every pushed message counts against the
//! account's monthly allowance. Answers to press are quick replies, which disappear once one is
//! tapped. LINE takes pictures only from a public address, so charts go as text.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::hmac;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::config::{Config, LineConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::{Api, Attached, Inbound, Kind, Outgoing, short_label, unavailable, with_long_labels};

pub static ABOUT: About = About {
    id: "line",
    title: "LINE",
    two_way: true,
    confirmed: false,
    setting: "line",
    secret_field: "channel_token",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: false,
    topics: "",
    window_hours: None,
    // Every pushed message counts against the monthly allowance.
    batches: true,
    buttons: true,
    callback: true,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.line {
        Some(c) => Some(Arc::new(Line::new(c)?)),
        None => None,
    })
}

/// LINE counts 5,000 UTF-16 code units; this stays under it in characters of any kind.
const MAX_TEXT: usize = 2500;
/// A quick reply holds at most 13 buttons of 20 characters.
const MAX_BUTTONS: usize = 13;
const MAX_LABEL: usize = 20;

pub struct Line {
    api: Api,
    secret: String,
    token: String,
    /// The account's `@id`, asked once.
    basic_id: OnceCell<String>,
}

impl std::fmt::Debug for Line {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Line").finish_non_exhaustive()
    }
}

impl Line {
    pub fn new(cfg: &LineConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            secret: cfg.channel_secret.expose().clone(),
            token: cfg.channel_token.expose().clone(),
            basic_id: OnceCell::new(),
        })
    }

    pub fn signed(&self, body: &[u8], header: Option<&str>) -> bool {
        let Some(given) = header else {
            return false;
        };
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_bytes());
        let expected = STANDARD.encode(hmac::sign(&key, body).as_ref());
        aws_lc_rs::constant_time::verify_slices_are_equal(expected.as_bytes(), given.as_bytes()).is_ok()
    }

    /// The messages and taps of one-to-one chats in a webhook call.
    pub fn parse(payload: &Value) -> Vec<Inbound> {
        let mut out = Vec::new();
        for e in payload["events"].as_array().into_iter().flatten() {
            if e["source"]["type"].as_str() != Some("user") {
                continue;
            }
            let (Some(id), Some(from)) = (e["webhookEventId"].as_str(), e["source"]["userId"].as_str())
            else {
                continue;
            };
            if id.len() > 64 || from.len() > 64 {
                continue;
            }
            let kind = match (e["type"].as_str(), e["message"]["type"].as_str()) {
                (Some("message"), Some("text")) => Kind::Text {
                    name: String::new(),
                    text: e["message"]["text"].as_str().unwrap_or_default().to_owned(),
                },
                (Some("message"), Some(t @ ("image" | "audio" | "video" | "file")))
                    if matches!(
                        e["message"]["contentProvider"]["type"].as_str(),
                        None | Some("line")
                    ) =>
                {
                    let m = &e["message"];
                    let file = Attached::new(m["id"].as_str()).map(|f| {
                        // What is recorded there is an audio message.
                        f.named(m["fileName"].as_str())
                            .sized(m["fileSize"].as_u64())
                            .spoken(t == "audio")
                    });
                    Kind::said("", "", file.into_iter().collect())
                }
                (Some("message"), _) => Kind::Other,
                (Some("postback"), _) => match e["postback"]["data"].as_str() {
                    Some(data) => Kind::Button {
                        data: data.to_owned(),
                        callback_id: None,
                        message_ref: None,
                    },
                    None => continue,
                },
                // Follows, unfollows, reads…
                _ => continue,
            };
            // LINE does not say which language the person uses.
            out.push(Inbound {
                at: crate::At::default(),
                update_id: id.to_owned(),
                from: from.to_owned(),
                lang: None,
                kind,
            });
        }
        out
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let url = self.api.url(path);
        let request = match body {
            Some(b) => client.post(url).json(b),
            None if method == "GET" => client.get(url),
            None => client.post(url),
        };
        let res = request
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| unavailable("LINE"))?;
        let status = res.status();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(v);
        }
        // 429 is also the answer once the month's messages are used up.
        let kind = match status.as_u16() {
            429 => ErrorKind::RateLimited,
            401 | 403 => ErrorKind::Forbidden,
            400 => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(kind, format!("LINE refused the message ({status}).")))
    }

    async fn basic_id(&self) -> Result<&String, Error> {
        self.basic_id
            .get_or_try_init(|| async {
                let v = self.call("GET", "/v2/bot/info", None).await?;
                Ok(v["basicId"].as_str().unwrap_or_default().to_owned())
            })
            .await
    }
}

/// One text message, with its answers to press as quick replies.
pub fn message(out: &Outgoing) -> Value {
    let rich = out.rich_headed();
    let text: String = rich.text.chars().take(MAX_TEXT).collect();
    let buttons = &out.buttons[..out.buttons.len().min(MAX_BUTTONS)];
    let mut m = json!({ "type": "text", "text": with_long_labels(&text, buttons, MAX_LABEL) });
    if !buttons.is_empty() {
        let items: Vec<Value> = buttons
            .iter()
            .map(|b| {
                let label = short_label(&b.label, MAX_LABEL);
                json!({ "type": "action", "action": { "type": "postback", "label": label,
                        "data": b.data, "displayText": b.label.chars().take(300).collect::<String>() } })
            })
            .collect();
        m["quickReply"] = json!({ "items": items });
    }
    m
}

impl ChatChannel for Line {
    fn channel(&self) -> Channel {
        Channel::LINE
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let body = json!({ "to": to, "messages": [message(out)] });
            let v = self.call("POST", "/v2/bot/message/push", Some(&body)).await?;
            Ok(v["sentMessages"][0]["id"].as_str().unwrap_or_default().to_owned())
        })
    }

    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if hook.get {
            return Err(Error::not_found());
        }
        if !self.signed(hook.body, hook.header("x-line-signature")) {
            return Err(Error::new(
                ErrorKind::Unauthenticated,
                "Invalid or missing signature.",
            ));
        }
        let payload: Value =
            serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
        Ok(HookReply::Updates(Self::parse(&payload)))
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move {
            // Files are on a server of their own.
            let policy = self.api.policy();
            let base = match policy {
                bragnan_net::Policy::AllowPrivate => self.api.url(""),
                _ => "https://api-data.line.me".to_owned(),
            };
            let at = format!("{base}/v2/bot/message/{}/content", crate::segment(&file.id));
            let (client, at) = crate::media::client_at(&at, &["line.me"], policy, "LINE").await?;
            let res = client
                .get(at)
                .bearer_auth(&self.token)
                .send()
                .await
                .map_err(|_| unavailable("LINE"))?;
            crate::media::read(res, "LINE", max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.call("GET", "/v2/bot/info", None).await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { self.basic_id().await.ok().filter(|b| !b.is_empty()).cloned() })
    }

    /// Opens the account's chat with the code written.
    fn link_url<'a>(&'a self, code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            let id = self.basic_id().await.ok().filter(|b| !b.is_empty())?;
            Some(format!(
                "https://line.me/R/oaMessage/{}/?{}",
                crate::segment(id),
                crate::segment(&format!("link {code}"))
            ))
        })
    }

    /// The loading animation, while the assistant works.
    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            let body = json!({ "chatId": to, "loadingSeconds": 20 });
            let _ = self.call("POST", "/v2/bot/chat/loading/start", Some(&body)).await;
        })
    }
}

#[cfg(test)]
mod tests {
    use bragnan_core::redact::Secret;

    use super::*;
    use crate::Button;

    #[test]
    fn calls_are_signed_with_the_channel_secret() {
        let l = Line::new(&LineConfig {
            channel_secret: Secret::new("secret".into()),
            channel_token: Secret::new("t".into()),
            api_url: "https://api.line.me".into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let body = br#"{"destination":"U1","events":[]}"#;
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"secret");
        let good = STANDARD.encode(hmac::sign(&key, body).as_ref());
        assert!(l.signed(body, Some(&good)));
        assert!(!l.signed(b"{}", Some(&good)));
        assert!(!l.signed(body, None));
    }

    #[test]
    fn messages_and_taps_of_one_to_one_chats_are_read() {
        let payload = json!({ "destination": "U0bot", "events": [
            { "type": "message", "webhookEventId": "01H1", "source": { "type": "user", "userId": "U4af4980629" },
              "message": { "id": "1", "type": "text", "text": "link ABCD" } },
            { "type": "postback", "webhookEventId": "01H2", "source": { "type": "user", "userId": "U4af4980629" },
              "postback": { "data": "a:1:y" } },
            { "type": "message", "webhookEventId": "01H3", "source": { "type": "user", "userId": "U4af4980629" },
              "message": { "id": "2", "type": "sticker" } },
            { "type": "message", "webhookEventId": "01H4", "source": { "type": "group", "groupId": "C1", "userId": "U2" },
              "message": { "id": "3", "type": "text", "text": "in a group" } },
            { "type": "follow", "webhookEventId": "01H5", "source": { "type": "user", "userId": "U4af4980629" } }
        ] });
        let got = Line::parse(&payload);
        assert_eq!(got.len(), 3, "{got:?}");
        assert!(matches!(&got[0].kind, Kind::Text { text, .. } if text == "link ABCD"));
        assert_eq!(got[0].from, "U4af4980629");
        assert!(matches!(&got[1].kind, Kind::Button { data, .. } if data == "a:1:y"));
        assert!(matches!(&got[2].kind, Kind::Other));
    }

    #[test]
    fn answers_to_press_are_quick_replies() {
        let out = Outgoing {
            buttons: vec![
                Button {
                    label: "Allow".into(),
                    data: "a:1:y".into(),
                },
                Button {
                    label: "The Sunday after the holidays".into(),
                    data: "c:1:1".into(),
                },
            ],
            ..Outgoing::text("Which day?")
        };
        let m = message(&out);
        assert_eq!(m["text"], "Which day?\n- The Sunday after the holidays");
        let items = &m["quickReply"]["items"];
        assert_eq!(items[0]["action"]["data"], "a:1:y");
        assert_eq!(items[1]["action"]["label"], "The Sunday after th…");
        assert!(message(&Outgoing::text("hi")).get("quickReply").is_none());
    }
}
