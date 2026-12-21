#![allow(clippy::unwrap_used, clippy::expect_used)]
//! One local stand-in for every chat app's API, for the tests of any crate (feature `testing`).
//! It records each call, `(the last part of its path, its body)`, and answers like the real
//! services: the Telegram Bot API and the WhatsApp Cloud API so far.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::{Json, Router, body::Bytes, extract::State, http::Uri};
use bragnan_core::config::{TelegramConfig, WhatsAppConfig};
use bragnan_core::redact::Secret;
use serde_json::{Value, json};

use crate::{Clients, telegram::Telegram, whatsapp::WhatsApp};

pub const TELEGRAM_TOKEN: &str = "4242:test-bot-token";
pub const TELEGRAM_BOT: &str = "nova_test_bot";
pub const WHATSAPP_PHONE_ID: &str = "1055";
pub const WHATSAPP_NUMBER: &str = "15550001111";
pub const WHATSAPP_APP_SECRET: &str = "wa-app-secret";
pub const WHATSAPP_TEMPLATE: &str = "bragnan_notice";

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

async fn answer(State(s): State<Shared>, uri: Uri, body: Bytes) -> Json<Value> {
    // A picture is not JSON: what is kept is its text, where its fields can be read.
    let body: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|_| json!({ "multipart": String::from_utf8_lossy(&body) }));
    let path = uri.path().to_owned();
    let last = path.rsplit('/').next().unwrap_or_default().to_owned();
    let n = {
        let mut c = s.calls.lock().unwrap();
        c.push((last.clone(), body));
        c.len()
    };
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
        "getUpdates" => json!([]),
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

    /// Every chat app of the stand-in: Telegram by polling, WhatsApp with a template.
    pub fn clients(&self) -> Clients {
        Clients::new(vec![
            Arc::new(Telegram::new(&self.telegram_config(None)).unwrap()),
            Arc::new(WhatsApp::new(&self.whatsapp_config()).unwrap()),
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

    /// The texts of every message sent, Telegram's then WhatsApp's.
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
        out
    }

    pub fn clear(&self) {
        self.shared.calls.lock().unwrap().clear();
    }
}
