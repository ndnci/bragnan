//! A Facebook Page on Messenger, through Meta's Send API (ADR-0103,
//! <https://developers.facebook.com/docs/messenger-platform>). Meta checks the webhook with the
//! verify token, then signs every call with the app secret, as for WhatsApp. A Page may answer
//! within 24 hours of the person's last message. Answers to press are quick replies, which
//! disappear once one is tapped. Pictures are uploaded with the message.

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, MessengerConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::RequestBuilder;
use bragnan_net::reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply, MenuCommand, Menus};
use crate::{Api, Attached, Inbound, Kind, Outgoing, short_label, unavailable, with_long_labels};

pub static ABOUT: About = About {
    id: "messenger",
    title: "Messenger",
    two_way: true,
    confirmed: false,
    setting: "messenger",
    secret_field: "page_token",
    link: "link {code}",
    stop: "/unlink",
    slash: "/",
    files: true,
    groups: false,
    topics: "",
    // Meta's standard messaging window.
    window_hours: Some(24),
    batches: true,
    buttons: true,
    callback: true,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.messenger {
        Some(c) => Some(Arc::new(Messenger::new(c)?)),
        None => None,
    })
}

/// Messenger takes text under 2,000 characters, and 13 quick replies of 20 characters.
const MAX_TEXT: usize = 1990;
const MAX_BUTTONS: usize = 13;
const MAX_LABEL: usize = 20;

pub struct Messenger {
    api: Api,
    page_id: String,
    token: String,
    app_secret: String,
    verify_token: String,
}

impl std::fmt::Debug for Messenger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Messenger").finish_non_exhaustive()
    }
}

impl Messenger {
    pub fn new(cfg: &MessengerConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            page_id: cfg.page_id.clone(),
            token: cfg.page_token.expose().clone(),
            app_secret: cfg.app_secret.expose().clone(),
            verify_token: cfg.verify_token.expose().clone(),
        })
    }

    /// The messages to this Page in a webhook call (echoes of its own messages are skipped).
    pub fn parse(&self, payload: &Value) -> Vec<Inbound> {
        if payload["object"].as_str() != Some("page") {
            return Vec::new();
        }
        let mut out = Vec::new();
        for m in payload["entry"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|e| e["messaging"].as_array().into_iter().flatten())
        {
            if m["recipient"]["id"].as_str() != Some(self.page_id.as_str()) {
                continue;
            }
            let Some(from) = m["sender"]["id"]
                .as_str()
                .filter(|s| s.len() <= 30 && s.chars().all(|c| c.is_ascii_digit()))
            else {
                continue;
            };
            let message = &m["message"];
            let postback = &m["postback"];
            let (id, kind) = if message.is_object() {
                if message["is_echo"].as_bool() == Some(true) {
                    continue;
                }
                let kind = match (
                    message["quick_reply"]["payload"].as_str(),
                    message["text"].as_str(),
                ) {
                    (Some(data), _) => Kind::Button {
                        data: data.to_owned(),
                        callback_id: None,
                        message_ref: None,
                    },
                    (None, text) => {
                        let files = message["attachments"].as_array().into_iter().flatten();
                        let files = files.filter_map(|a| {
                            let t = a["type"].as_str()?;
                            // A sticker is no picture to look at; a shared page is a link.
                            if !matches!(t, "image" | "audio" | "video" | "file")
                                || !a["payload"]["sticker_id"].is_null()
                            {
                                return None;
                            }
                            Some(Attached::new(a["payload"]["url"].as_str())?.spoken(t == "audio"))
                        });
                        Kind::said("", text.unwrap_or_default(), files.collect())
                    }
                };
                (message["mid"].as_str(), kind)
            } else if let Some(data) = postback["payload"].as_str() {
                let kind = Kind::Button {
                    data: data.to_owned(),
                    callback_id: None,
                    message_ref: None,
                };
                (postback["mid"].as_str(), kind)
            } else {
                continue;
            };
            let Some(id) = id.filter(|i| i.len() <= 200) else {
                continue;
            };
            // Messenger events do not say which language the person uses.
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

    async fn ask(
        &self,
        path: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let request = client.post(self.api.url(path)).bearer_auth(&self.token);
        let res = fill(request).send().await.map_err(|_| unavailable("Messenger"))?;
        let status = res.status();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(v);
        }
        // 10 with 2018278: outside the 24-hour window; 551: the person cannot be reached.
        let kind = match (
            status.as_u16(),
            v["error"]["code"].as_i64(),
            v["error"]["error_subcode"].as_i64(),
        ) {
            (_, Some(10), Some(2_018_278)) | (_, Some(551), _) => ErrorKind::Conflict,
            (429, _, _) | (_, Some(613 | 4 | 32), _) => ErrorKind::RateLimited,
            (401 | 403, _, _) | (_, Some(190 | 200), _) => ErrorKind::Forbidden,
            (400, _, _) => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(
            kind,
            format!("Messenger refused the message ({status})."),
        ))
    }

    fn messages(&self) -> String {
        format!("/{}/messages", self.page_id)
    }
}

/// The message to send: text, with its answers to press as quick replies.
pub fn message_body(to: &str, out: &Outgoing) -> Value {
    let rich = out.rich_headed();
    let buttons = &out.buttons[..out.buttons.len().min(MAX_BUTTONS)];
    let text: String = with_long_labels(&rich.text, buttons, MAX_LABEL)
        .chars()
        .take(MAX_TEXT)
        .collect();
    let mut message = json!({ "text": text });
    if !buttons.is_empty() {
        let replies: Vec<Value> = buttons
            .iter()
            .map(|b| json!({ "content_type": "text", "title": short_label(&b.label, MAX_LABEL), "payload": b.data }))
            .collect();
        message["quick_replies"] = json!(replies);
    }
    json!({ "recipient": { "id": to }, "messaging_type": "RESPONSE", "message": message })
}

/// Meta's names for the languages of Bragnan.
fn meta_locale(locale: &str) -> Option<&'static str> {
    Some(match locale {
        "en" => "en_US",
        "fr" => "fr_FR",
        "es" => "es_ES",
        "it" => "it_IT",
        "de" => "de_DE",
        "nl" => "nl_NL",
        "pt" => "pt_PT",
        "sv" => "sv_SE",
        "da" => "da_DK",
        "nb" => "nb_NO",
        "fi" => "fi_FI",
        "zh" => "zh_CN",
        "ja" => "ja_JP",
        "ko" => "ko_KR",
        "ar" => "ar_AR",
        "hi" => "hi_IN",
        "az" => "az_AZ",
        "hy" => "hy_AM",
        "ka" => "ka_GE",
        "tr" => "tr_TR",
        "ru" => "ru_RU",
        "uk" => "uk_UA",
        _ => return None,
    })
}

/// The commands of a Page in one language: at most 64 characters each.
fn menu_of(locale: &str, commands: &[MenuCommand]) -> Value {
    let commands: Vec<Value> = commands
        .iter()
        .map(|c| json!({ "name": c.name, "description": c.line(64) }))
        .collect();
    json!({ "locale": locale, "commands": commands })
}

impl ChatChannel for Messenger {
    fn channel(&self) -> Channel {
        Channel::MESSENGER
    }

    fn set_menu<'a>(&'a self, menus: &'a Menus) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let Some((_, first)) = menus.first() else {
                return Ok(());
            };
            let mut all = vec![menu_of("default", first)];
            let path = format!("/{}/messenger_profile", self.page_id);
            all.extend(
                menus
                    .iter()
                    .filter_map(|(l, commands)| Some(menu_of(meta_locale(l)?, commands))),
            );
            let every = json!({ "commands": all });
            match self.ask(&path, |r| r.json(&every)).await {
                // One language Meta does not take refuses them all: the first alone is better than none.
                Err(e) if e.kind == ErrorKind::BadRequest => {
                    let one = json!({ "commands": [menu_of("default", first)] });
                    self.ask(&path, |r| r.json(&one)).await.map(|_| ())
                }
                other => other.map(|_| ()),
            }
        })
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let body = message_body(to, out);
            let v = self.ask(&self.messages(), |r| r.json(&body)).await?;
            Ok(v["message_id"].as_str().unwrap_or_default().to_owned())
        })
    }

    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if let Some(reply) = crate::meta::check(hook, &self.verify_token, &self.app_secret)? {
            return Ok(reply);
        }
        let payload: Value =
            serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
        Ok(HookReply::Updates(self.parse(&payload)))
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move { crate::media::at_address(&file.id, self.api.policy(), "Messenger", max).await })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async {
            let client = self.api.client().await?;
            let res = client
                .get(self.api.url(&format!("/{}?fields=id", self.page_id)))
                .bearer_auth(&self.token)
                .send()
                .await
                .map_err(|_| unavailable("Messenger"))?;
            match res.status().as_u16() {
                200..=299 => Ok(()),
                400..=499 => Err(Error::new(
                    ErrorKind::Forbidden,
                    "Meta refused the Page or its token.",
                )),
                _ => Err(unavailable("Messenger")),
            }
        })
    }

    /// Opens the Page's conversation with the code written.
    fn link_url<'a>(&'a self, code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move { Some(format!("https://m.me/{}?text=link%20{code}", self.page_id)) })
    }

    /// The picture is uploaded with its message; its words follow in another one.
    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let file = Part::bytes(png)
                .file_name("chart.png")
                .mime_str("image/png")
                .map_err(Error::internal)?;
            let form = Form::new()
                .text("recipient", json!({ "id": to }).to_string())
                .text("messaging_type", "RESPONSE")
                .text(
                    "message",
                    json!({ "attachment": { "type": "image", "payload": { "is_reusable": false } } })
                        .to_string(),
                )
                .part("filedata", file);
            self.ask(&self.messages(), |r| r.multipart(form)).await?;
            if !caption.is_empty() {
                ChatChannel::send(self, to, &Outgoing::text(caption)).await?;
            }
            Ok(())
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            let body = json!({ "recipient": { "id": to }, "sender_action": "typing_on" });
            let _ = self.ask(&self.messages(), |r| r.json(&body)).await;
        })
    }
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::hmac;
    use bragnan_core::redact::Secret;

    use super::*;
    use crate::{Button, hex};

    fn page() -> Messenger {
        Messenger::new(&MessengerConfig {
            page_id: "1055".into(),
            page_token: Secret::new("t".into()),
            app_secret: Secret::new("app-secret".into()),
            verify_token: Secret::new("verify-me".into()),
            api_url: "https://graph.facebook.com/v23.0".into(),
        })
        .unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn meta_checks_then_signs() {
        let p = page();
        let query = [
            ("hub.mode".to_owned(), "subscribe".to_owned()),
            ("hub.verify_token".to_owned(), "verify-me".to_owned()),
            ("hub.challenge".to_owned(), "42".to_owned()),
        ];
        let check = Hook {
            at: None,
            get: true,
            headers: &[],
            query: &query,
            body: b"",
        };
        assert_eq!(
            ChatChannel::webhook(&p, &check).ok(),
            Some(HookReply::Echo("42".into()))
        );
        let body = br#"{"object":"page","entry":[]}"#;
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"app-secret");
        let headers = [(
            "x-hub-signature-256".to_owned(),
            format!("sha256={}", hex(hmac::sign(&key, body).as_ref())),
        )];
        let post = Hook {
            at: None,
            get: false,
            headers: &headers,
            query: &[],
            body,
        };
        assert_eq!(
            ChatChannel::webhook(&p, &post).ok(),
            Some(HookReply::Updates(Vec::new()))
        );
        assert!(ChatChannel::webhook(&p, &Hook { headers: &[], ..post }).is_err());
    }

    #[test]
    fn messages_to_this_page_are_read() {
        let payload = json!({ "object": "page", "entry": [{ "id": "1055", "messaging": [
            { "sender": { "id": "2468" }, "recipient": { "id": "1055" }, "timestamp": 1,
              "message": { "mid": "m_1", "text": "link ABCD" } },
            { "sender": { "id": "2468" }, "recipient": { "id": "1055" }, "timestamp": 2,
              "message": { "mid": "m_2", "text": "Allow", "quick_reply": { "payload": "a:1:y" } } },
            { "sender": { "id": "2468" }, "recipient": { "id": "1055" }, "timestamp": 3,
              "postback": { "mid": "m_3", "title": "Five", "payload": "c:1:4" } },
            { "sender": { "id": "2468" }, "recipient": { "id": "1055" }, "timestamp": 4,
              "message": { "mid": "m_4", "attachments": [{ "type": "image" }] } },
            { "sender": { "id": "1055" }, "recipient": { "id": "2468" }, "timestamp": 5,
              "message": { "mid": "m_5", "is_echo": true, "text": "our own" } },
            { "sender": { "id": "2468" }, "recipient": { "id": "9999" }, "timestamp": 6,
              "message": { "mid": "m_6", "text": "another page" } },
            { "sender": { "id": "2468" }, "recipient": { "id": "1055" }, "timestamp": 7, "read": { "watermark": 1 } },
            { "sender": { "id": "2468" }, "recipient": { "id": "1055" }, "timestamp": 8,
              "message": { "mid": "m_8", "text": "and this", "attachments": [
                { "type": "audio", "payload": { "url": "https://cdn.fbsbx.com/v/a.mp4" } },
                { "type": "image", "payload": { "url": "https://scontent.xx.fbcdn.net/s.png", "sticker_id": 3 } }] } }
        ] }] });
        let got = page().parse(&payload);
        assert_eq!(got.len(), 5, "{got:?}");
        assert!(matches!(&got[0].kind, Kind::Text { text, .. } if text == "link ABCD"));
        assert_eq!((got[0].from.as_str(), got[0].update_id.as_str()), ("2468", "m_1"));
        assert!(matches!(&got[1].kind, Kind::Button { data, .. } if data == "a:1:y"));
        assert!(matches!(&got[2].kind, Kind::Button { data, .. } if data == "c:1:4"));
        assert!(matches!(&got[3].kind, Kind::Other));
        // A voice message; the sticker beside it is left alone.
        assert!(matches!(&got[4].kind, Kind::Files { text, files, .. }
            if text == "and this" && files.len() == 1 && files[0].voice));
        assert!(
            page()
                .parse(&json!({ "object": "whatsapp_business_account" }))
                .is_empty()
        );
    }

    #[test]
    fn answers_to_press_are_quick_replies() {
        let out = Outgoing {
            buttons: vec![Button {
                label: "The Sunday after the holidays".into(),
                data: "c:1:1".into(),
            }],
            ..Outgoing::text("Which day?").headed("Trip")
        };
        let body = message_body("2468", &out);
        assert_eq!(body["messaging_type"], "RESPONSE");
        assert_eq!(
            body["message"]["text"],
            "Trip\nWhich day?\n- The Sunday after the holidays"
        );
        assert_eq!(
            body["message"]["quick_replies"][0]["title"],
            "The Sunday after th…"
        );
        assert_eq!(body["message"]["quick_replies"][0]["payload"], "c:1:1");
    }
}
