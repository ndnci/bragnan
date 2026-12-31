//! A Viber bot (ADR-0103, <https://developers.viber.com/docs/api/rest-bot-api/>). The worker
//! points the bot at this instance's webhook; every call is signed with the bot's token
//! (`X-Viber-Content-Signature`, hex HMAC-SHA256 of the body). Answers to press are a keyboard
//! whose buttons send their data back as a message. Viber takes pictures only from a public
//! address, so charts go as text. Since 2024, a new bot needs a commercial agreement with Viber.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::hmac;
use bragnan_core::config::{Config, ViberConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::{Api, Attached, Inbound, Kind, Outgoing, hex, short_label, unavailable, with_long_labels};

pub static ABOUT: About = About {
    id: "viber",
    title: "Viber",
    two_way: true,
    confirmed: false,
    setting: "viber",
    secret_field: "token",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: false,
    topics: "",
    window_hours: None,
    // Messages a person did not answer recently are paid for.
    batches: true,
    buttons: true,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.viber {
        Some(c) => Some(Arc::new(Viber::new(c)?)),
        None => None,
    })
}

/// What a button sends back starts with this, so that it is told from a typed message.
const PRESSED: &str = "bragnan:";
/// The name shown on messages takes at most 28 characters.
const MAX_NAME: usize = 28;
/// A button shows about 30 characters on one line.
const MAX_LABEL: usize = 30;
/// Viber takes 7,000 characters.
const MAX_TEXT: usize = 7000;

pub struct Viber {
    api: Api,
    token: String,
    /// The bot's name and its address in Viber, asked once.
    account: OnceCell<(String, String)>,
}

impl std::fmt::Debug for Viber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Viber").finish_non_exhaustive()
    }
}

impl Viber {
    pub fn new(cfg: &ViberConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            token: cfg.token.expose().clone(),
            account: OnceCell::new(),
        })
    }

    pub fn signed(&self, body: &[u8], header: Option<&str>) -> bool {
        let Some(given) = header else {
            return false;
        };
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.token.as_bytes());
        let expected = hex(hmac::sign(&key, body).as_ref());
        aws_lc_rs::constant_time::verify_slices_are_equal(
            expected.as_bytes(),
            given.to_ascii_lowercase().as_bytes(),
        )
        .is_ok()
    }

    /// What a webhook call carries: a message, or nothing to answer (the webhook's own check,
    /// a person opening the chat or leaving it, deliveries).
    pub fn parse(event: &Value) -> Option<Inbound> {
        if event["event"].as_str() != Some("message") {
            return None;
        }
        let sender = &event["sender"];
        let from = sender["id"].as_str().filter(|id| id.len() <= 64)?;
        let token = match &event["message_token"] {
            Value::Number(n) => n.to_string(),
            Value::String(s) if s.len() <= 64 => s.clone(),
            _ => return None,
        };
        let m = &event["message"];
        let kind = match (m["type"].as_str(), m["text"].as_str()) {
            (Some("text"), Some(text)) => match text.strip_prefix(PRESSED) {
                Some(data) => Kind::Button {
                    data: data.to_owned(),
                    callback_id: None,
                    message_ref: None,
                },
                None => Kind::Text {
                    name: sender["name"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(120)
                        .collect(),
                    text: text.to_owned(),
                },
            },
            (Some("picture" | "video" | "file"), caption) => {
                let file = Attached::new(m["media"].as_str())
                    .map(|f| f.named(m["file_name"].as_str()).sized(m["size"].as_u64()));
                let name = sender["name"].as_str().unwrap_or_default();
                Kind::said(name, caption.unwrap_or_default(), file.into_iter().collect())
            }
            _ => Kind::Other,
        };
        Some(Inbound {
            at: crate::At::default(),
            update_id: token,
            from: from.to_owned(),
            lang: sender["language"].as_str().map(str::to_owned),
            kind,
        })
    }

    async fn call(&self, method: &str, body: &Value) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let res = client
            .post(self.api.url(&format!("/{method}")))
            .header("X-Viber-Auth-Token", &self.token)
            .json(body)
            .send()
            .await
            .map_err(|_| unavailable("Viber"))?;
        let v: Value = res.json().await.map_err(|_| unavailable("Viber"))?;
        // Viber answers 200 with a status: 0 is done, 2 a wrong token, 6 a person who does not
        // follow the bot (any more), 12 too many requests.
        match v["status"].as_i64() {
            Some(0) => Ok(v),
            Some(2) => Err(Error::new(ErrorKind::Forbidden, "Viber refused the token.")),
            Some(5 | 6) => Err(Error::new(
                ErrorKind::Conflict,
                "This person no longer follows the bot on Viber.",
            )),
            Some(12) => Err(Error::new(ErrorKind::RateLimited, "Viber asks to slow down.")),
            _ => Err(Error::new(
                ErrorKind::Unavailable,
                format!(
                    "Viber refused the message ({}).",
                    v["status_message"].as_str().unwrap_or("?")
                ),
            )),
        }
    }

    async fn account(&self) -> Result<&(String, String), Error> {
        self.account
            .get_or_try_init(|| async {
                let v = self.call("get_account_info", &json!({})).await?;
                let name: String = v["name"]
                    .as_str()
                    .unwrap_or("Bragnan")
                    .chars()
                    .take(MAX_NAME)
                    .collect();
                Ok((name, v["uri"].as_str().unwrap_or_default().to_owned()))
            })
            .await
    }

    pub async fn message_body(&self, to: &str, out: &Outgoing) -> Result<Value, Error> {
        let name = self
            .account()
            .await
            .map_or("Bragnan", |(n, _)| n.as_str())
            .to_owned();
        let rich = out.rich_headed();
        let text = rich.fit(MAX_TEXT, |r| r.whatsapp());
        let mut body = json!({ "receiver": to, "min_api_version": 7, "sender": { "name": name },
                               "type": "text", "text": with_long_labels(&text, &out.buttons, MAX_LABEL) });
        if !out.buttons.is_empty() {
            let buttons: Vec<Value> = out
                .buttons
                .iter()
                .map(|b| {
                    json!({ "ActionType": "reply", "ActionBody": format!("{PRESSED}{}", b.data),
                            "Text": short_label(&b.label, MAX_LABEL), "Columns": 6, "Rows": 1, "Silent": true })
                })
                .collect();
            body["keyboard"] = json!({ "Type": "keyboard", "DefaultHeight": false, "Buttons": buttons });
        }
        Ok(body)
    }
}

impl ChatChannel for Viber {
    fn channel(&self) -> Channel {
        Channel::VIBER
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let body = self.message_body(to, out).await?;
            let v = self.call("send_message", &body).await?;
            Ok(v["message_token"].to_string().trim_matches('"').to_owned())
        })
    }

    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if hook.get {
            return Err(Error::not_found());
        }
        if !self.signed(hook.body, hook.header("x-viber-content-signature")) {
            return Err(Error::new(
                ErrorKind::Unauthenticated,
                "Invalid or missing signature.",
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
        Box::pin(async move { crate::media::at_address(&file.id, self.api.policy(), "Viber", max).await })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.call("get_account_info", &json!({})).await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { self.account().await.ok().map(|(name, _)| name.clone()) })
    }

    /// Opens the bot's chat; the code is then sent as a message.
    fn link_url<'a>(&'a self, _code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            let (_, uri) = self.account().await.ok()?;
            (!uri.is_empty()).then(|| format!("viber://pa?chatURI={}", crate::segment(uri)))
        })
    }

    /// Viber is told the address once the server starts; `None` takes it away.
    fn set_webhook<'a>(&'a self, url: Option<&'a str>) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let body = json!({ "url": url.unwrap_or_default(),
                               "event_types": ["conversation_started", "unsubscribed"] });
            self.call("set_webhook", &body).await.map(|_| ())
        })
    }
}

#[cfg(test)]
mod tests {
    use bragnan_core::redact::Secret;

    use super::*;

    #[test]
    fn calls_are_signed_with_the_token() {
        let v = Viber::new(&ViberConfig {
            token: Secret::new("viber-test-token-0123456789".into()),
            api_url: "https://chatapi.viber.com/pa".into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
        let body = br#"{"event":"webhook","timestamp":1457764197627,"message_token":241256543215}"#;
        let key = hmac::Key::new(hmac::HMAC_SHA256, v.token.as_bytes());
        let good = hex(hmac::sign(&key, body).as_ref());
        assert!(v.signed(body, Some(&good)));
        assert!(v.signed(body, Some(&good.to_ascii_uppercase())));
        assert!(!v.signed(b"{}", Some(&good)));
        assert!(!v.signed(body, None));
        let headers = [("x-viber-content-signature".to_owned(), good)];
        let hook = Hook {
            at: None,
            get: false,
            headers: &headers,
            query: &[],
            body,
        };
        // The webhook's own check is answered, with nothing to handle.
        assert_eq!(
            ChatChannel::webhook(&v, &hook).ok(),
            Some(HookReply::Updates(Vec::new()))
        );
    }

    #[test]
    fn messages_and_pressed_buttons_are_read() {
        let text = json!({ "event": "message", "timestamp": 1, "message_token": 4912661846655238145_u64,
            "sender": { "id": "01234567890A=", "name": "Ada", "language": "fr", "country": "FR" },
            "message": { "type": "text", "text": "link ABCD" } });
        assert_eq!(
            Viber::parse(&text),
            Some(Inbound {
                at: crate::At::default(),
                update_id: "4912661846655238145".into(),
                from: "01234567890A=".into(),
                lang: Some("fr".into()),
                kind: Kind::Text {
                    name: "Ada".into(),
                    text: "link ABCD".into()
                }
            })
        );
        let mut pressed = text.clone();
        pressed["message"]["text"] = json!("bragnan:a:1:y");
        assert!(
            matches!(Viber::parse(&pressed).map(|i| i.kind), Some(Kind::Button { data, .. }) if data == "a:1:y")
        );
        let mut sticker = text.clone();
        sticker["message"] = json!({ "type": "sticker", "sticker_id": 46105 });
        assert!(matches!(
            Viber::parse(&sticker).map(|i| i.kind),
            Some(Kind::Other)
        ));
        assert_eq!(
            Viber::parse(&json!({ "event": "subscribed", "user": { "id": "x" } })),
            None
        );
    }
}
