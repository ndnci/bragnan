#![allow(clippy::unwrap_used, clippy::expect_used)]
//! One local stand-in for every chat app's API, for the tests of any crate (feature `testing`).
//! It records each call, `(the last part of its path, its body)`, and answers like the real
//! services: the Telegram Bot API, the WhatsApp Cloud API, Zulip's API under `/zulip` and Twilio's
//! under `/twilio` (their calls are recorded as `zulip:<last part>` and `twilio:<last part>`, their
//! forms as JSON objects).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::response::{IntoResponse, Response};
use axum::{Json, Router, body::Bytes, extract::State, http::Uri};
use bragnan_core::config::{TelegramConfig, WhatsAppConfig, ZulipConfig};
use bragnan_core::redact::Secret;
use serde_json::{Value, json};

use crate::{Clients, telegram::Telegram, whatsapp::WhatsApp, zulip::Zulip};

pub const TELEGRAM_TOKEN: &str = "4242:test-bot-token";
pub const TELEGRAM_BOT: &str = "nova_test_bot";
pub const WHATSAPP_PHONE_ID: &str = "1055";
pub const WHATSAPP_NUMBER: &str = "15550001111";
pub const WHATSAPP_APP_SECRET: &str = "wa-app-secret";
pub const WHATSAPP_TEMPLATE: &str = "bragnan_notice";
pub const ZULIP_BOT: &str = "nova-bot@zulip.test";

/// What the files of the stand-in hold: a recording when its name says so, else a picture.
pub const OGG: &[u8] = b"OggS\0\x02 a short recording";
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

pub type Calls = Arc<Mutex<Vec<(String, Value)>>>;

#[derive(Clone, Default)]
struct Shared {
    calls: Calls,
    topics: Arc<AtomicBool>,
}

/// The stand-in, listening on a local port until the test ends.
#[derive(Clone)]
pub struct FakeChats {
    pub base: String,
    shared: Shared,
}

/// The files people send, then everything else.
async fn answer(state: State<Shared>, headers: axum::http::HeaderMap, uri: Uri, body: Bytes) -> Response {
    let path = uri.path();
    let content = path.starts_with("/file/bot")
        || path.starts_with("/zulip/user_uploads/temporary/")
        || path.starts_with("/lookaside/");
    if content {
        return if path.contains("voice") { OGG } else { PNG }.into_response();
    }
    // WhatsApp gives the address of a file by its id.
    if let Some(id) = path.strip_prefix("/wa-") {
        let host = headers
            .get("host")
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default();
        return Json(json!({ "url": format!("http://{host}/lookaside/{id}") })).into_response();
    }
    if path.starts_with("/zulip/api/v1/user_uploads/") {
        return Json(json!({ "result": "success", "url": "/user_uploads/temporary/a.png" })).into_response();
    }
    called(state, uri, body).await.into_response()
}

async fn called(State(s): State<Shared>, uri: Uri, body: Bytes) -> Json<Value> {
    let path = uri.path().to_owned();
    let zulip = path.starts_with("/zulip/");
    let twilio = path.starts_with("/twilio/");
    // A picture is not JSON: what is kept is its text, where its fields can be read.
    let body: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) if (zulip || twilio) && !body.is_empty() && !body.starts_with(b"--") => {
            let form: serde_json::Map<String, Value> = url::form_urlencoded::parse(&body)
                .map(|(k, v)| (k.into_owned(), Value::String(v.into_owned())))
                .collect();
            Value::Object(form)
        }
        Err(_) => json!({ "multipart": String::from_utf8_lossy(&body) }),
    };
    let mut last = path.rsplit('/').next().unwrap_or_default().to_owned();
    if zulip {
        last = format!("zulip:{last}");
    }
    if twilio {
        last = format!("twilio:{last}");
    }
    let asked = body.clone();
    let n = {
        let mut c = s.calls.lock().unwrap();
        c.push((last.clone(), body));
        c.len()
    };
    // Zulip.
    if zulip {
        return Json(match last.as_str() {
            "zulip:me" => json!({ "result": "success", "user_id": 1, "email": ZULIP_BOT }),
            "zulip:messages" => json!({ "result": "success", "id": 900 + n }),
            "zulip:register" => json!({ "result": "success", "queue_id": "q1", "last_event_id": -1 }),
            "zulip:events" => json!({ "result": "success", "events": [] }),
            "zulip:user_uploads" => json!({ "result": "success", "url": "/user_uploads/1/chart.png" }),
            _ => json!({ "result": "success" }),
        });
    }
    // Twilio.
    if twilio {
        return Json(json!({ "sid": format!("SM{n:032}"), "status": "queued" }));
    }
    // WhatsApp Cloud API.
    match last.as_str() {
        "media" => return Json(json!({ "id": "media-1" })),
        "messages" => return Json(json!({ "messages": [{ "id": format!("wamid.{n}") }] })),
        _ => {}
    }
    // Telegram Bot API.
    let result = match last.as_str() {
        "getMe" => json!({ "id": 1, "is_bot": true, "username": TELEGRAM_BOT,
                           "has_topics_enabled": s.topics.load(Ordering::Relaxed) }),
        "sendMessage" => json!({ "message_id": 500 + n }),
        "createForumTopic" => json!({ "message_thread_id": 55, "name": "x", "icon_color": 7_322_096 }),
        // Two people in every group, where the bot reads everything.
        "getChatMemberCount" => json!(2),
        "getChatMember" => json!({ "status": "administrator" }),
        "getUpdates" => json!([]),
        "getFile" => {
            json!({ "file_path": format!("files/{}", asked["file_id"].as_str().unwrap_or_default()) })
        }
        _ => json!(true),
    };
    Json(json!({ "ok": true, "result": result }))
}

impl FakeChats {
    pub async fn start() -> Self {
        let shared = Shared::default();
        let app = Router::new().fallback(answer).with_state(shared.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { base, shared }
    }

    /// Whether the Telegram bot says it has topics in private chats.
    pub fn with_topics(self, on: bool) -> Self {
        self.shared.topics.store(on, Ordering::Relaxed);
        self
    }

    pub fn telegram_config(&self, webhook_secret: Option<&str>) -> TelegramConfig {
        TelegramConfig {
            token: Secret::new(TELEGRAM_TOKEN.into()),
            webhook_secret: webhook_secret.map(|s| Secret::new(s.into())),
            topics: None,
            api_url: self.base.clone(),
        }
    }

    pub fn whatsapp_config(&self) -> WhatsAppConfig {
        WhatsAppConfig {
            phone_number_id: WHATSAPP_PHONE_ID.into(),
            access_token: Secret::new("wa-token".into()),
            app_secret: Secret::new(WHATSAPP_APP_SECRET.into()),
            verify_token: Secret::new("wa-verify".into()),
            number: Some(WHATSAPP_NUMBER.into()),
            template: Some((WHATSAPP_TEMPLATE.into(), "en".into())),
            api_url: self.base.clone(),
        }
    }

    pub fn zulip_config(&self) -> ZulipConfig {
        ZulipConfig {
            server_url: format!("{}/zulip", self.base),
            email: ZULIP_BOT.into(),
            api_key: Secret::new("zulip-key".into()),
        }
    }

    /// Every chat app of the stand-in: Telegram by polling, WhatsApp with a template, and Zulip,
    /// which has no buttons.
    pub fn clients(&self) -> Clients {
        Clients::new(vec![
            Arc::new(Telegram::new(&self.telegram_config(None)).unwrap()),
            Arc::new(WhatsApp::new(&self.whatsapp_config()).unwrap()),
            Arc::new(Zulip::new(&self.zulip_config()).unwrap()),
        ])
    }

    pub fn calls(&self) -> Vec<(String, Value)> {
        self.shared.calls.lock().unwrap().clone()
    }

    pub fn recorded(&self) -> Calls {
        self.shared.calls.clone()
    }

    /// The bodies of the calls to one method (`sendMessage`, `messages`…).
    pub fn sent(&self, method: &str) -> Vec<Value> {
        self.calls()
            .into_iter()
            .filter(|(m, _)| m == method)
            .map(|(_, b)| b)
            .collect()
    }

    /// The texts of every message sent: Telegram's, WhatsApp's, then Zulip's.
    pub fn texts(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .sent("sendMessage")
            .into_iter()
            .map(|b| b["text"].as_str().unwrap_or_default().to_owned())
            .collect();
        out.extend(self.sent("messages").into_iter().map(|b| {
            b["text"]["body"]
                .as_str()
                .or(b["interactive"]["body"]["text"].as_str())
                .unwrap_or_default()
                .to_owned()
        }));
        out.extend(
            self.sent("zulip:messages")
                .into_iter()
                .map(|b| b["content"].as_str().unwrap_or_default().to_owned()),
        );
        out
    }

    pub fn clear(&self) {
        self.shared.calls.lock().unwrap().clear();
    }
}
