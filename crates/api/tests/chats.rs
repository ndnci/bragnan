//! Telegram, WhatsApp and text messages (C-002) through the API: link codes and their chat links,
//! the links people manage, the chat apps of the instance, and the webhooks, which need Telegram's
//! secret token, Meta's signature or Twilio's. The chat APIs are the shared stand-in that records
//! what was sent.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use aws_lc_rs::hmac;
use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_channels::testing::FakeChats;
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const SECRET: &str = "telegram-webhook-secret-0123456789";
const APP_SECRET: &str = "whatsapp-app-secret";
const TWILIO_TOKEN: &str = "twilio-auth-token";

type Who = (String, String);
type Calls = bragnan_channels::testing::Calls;

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, bytes.to_vec())
}

fn cookies(headers: &HeaderMap) -> Who {
    let get = |name: &str| {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|v| {
                let pair = v.to_str().ok()?.split(';').next()?;
                pair.strip_prefix(&format!("{name}="))
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            })
            .unwrap()
    };
    (get("bragnan_session"), get("bragnan_csrf"))
}

fn req(method: &str, uri: &str, who: &Who, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap()
}

async fn instance(with_chats: bool) -> (Router, Who, Calls) {
    let (app, who, calls, _) = instance_with(with_chats, false).await;
    (app, who, calls)
}

async fn instance_with(with_chats: bool, webhooks: bool) -> (Router, Who, Calls, bragnan_db::Db) {
    let fake = FakeChats::start().await;
    let (base, calls) = (fake.base.clone(), fake.recorded());

    let db = fresh_db().await;
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_TELEGRAM_BOT_TOKEN" if with_chats => Some("4242:test-bot-token".into()),
        "BRAGNAN_TELEGRAM_WEBHOOK_SECRET" if with_chats => Some(SECRET.into()),
        "BRAGNAN_TELEGRAM_API_URL" | "BRAGNAN_WHATSAPP_API_URL" if with_chats => Some(base.clone()),
        "BRAGNAN_WHATSAPP_PHONE_NUMBER_ID" if with_chats => Some("1055".into()),
        "BRAGNAN_WHATSAPP_ACCESS_TOKEN" if with_chats => Some("wa-token".into()),
        "BRAGNAN_WHATSAPP_APP_SECRET" if with_chats => Some(APP_SECRET.into()),
        "BRAGNAN_WHATSAPP_VERIFY_TOKEN" if with_chats => Some("wa-verify".into()),
        "BRAGNAN_WHATSAPP_NUMBER" if with_chats => Some("15550001111".into()),
        "BRAGNAN_TWILIO_API_URL" if with_chats => Some(format!("{base}/twilio")),
        // In parts: a whole Twilio-shaped identifier trips secret scanners.
        "BRAGNAN_TWILIO_ACCOUNT_SID" if with_chats => {
            Some(concat!("AC", "0123456789abcdef", "0123456789abcdef").into())
        }
        "BRAGNAN_TWILIO_AUTH_TOKEN" if with_chats => Some(TWILIO_TOKEN.into()),
        "BRAGNAN_TWILIO_FROM" if with_chats => Some("+15550002222".into()),
        "BRAGNAN_NOTIFY_WEBHOOKS" | "BRAGNAN_NOTIFY_WEBHOOKS_PRIVATE" if webhooks => Some("true".into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let (_, h, _) = call(
        &app,
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada", "locale": "en", "timezone": "UTC" })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    (app, cookies(&h), calls, db)
}

fn json_of(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(body)))
}

fn telegram(update: Value, secret: Option<&str>) -> Request<Body> {
    let mut r =
        Request::post("/api/v1/channels/telegram/webhook").header(header::CONTENT_TYPE, "application/json");
    if let Some(s) = secret {
        r = r.header("x-telegram-bot-api-secret-token", s);
    }
    r.body(Body::from(update.to_string())).unwrap()
}

fn telegram_text(update_id: i64, chat: i64, text: &str) -> Value {
    json!({ "update_id": update_id, "message": { "message_id": update_id, "text": text,
            "chat": { "id": chat, "type": "private" }, "from": { "id": chat, "first_name": "Ada", "username": "ada" } } })
}

fn whatsapp(payload: &Value, key: &str) -> Request<Body> {
    let body = payload.to_string();
    let tag = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes()),
        body.as_bytes(),
    );
    let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    Request::post("/api/v1/channels/whatsapp/webhook")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-hub-signature-256", format!("sha256={hex}"))
        .body(Body::from(body))
        .unwrap()
}

fn whatsapp_text(id: &str, from: &str, text: &str) -> Value {
    json!({ "object": "whatsapp_business_account", "entry": [{ "id": "1", "changes": [{ "field": "messages",
        "value": { "messaging_product": "whatsapp", "metadata": { "phone_number_id": "1055" },
                   "contacts": [{ "wa_id": from, "profile": { "name": "Ada" } }],
                   "messages": [{ "id": id, "from": from, "type": "text", "text": { "body": text } }] } }] }] })
}

/// A text message as Twilio posts it, signed with `key` over the webhook's address.
fn sms(fields: &[(&str, &str)], key: &str) -> Request<Body> {
    use base64::Engine;
    let body: String = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    let mut sorted = fields.to_vec();
    sorted.sort();
    let mut data = "http://localhost:3000/api/v1/channels/sms/webhook".to_owned();
    for (k, v) in sorted {
        data.push_str(k);
        data.push_str(v);
    }
    let tag = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key.as_bytes()),
        data.as_bytes(),
    );
    Request::post("/api/v1/channels/sms/webhook")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(
            "x-twilio-signature",
            base64::engine::general_purpose::STANDARD.encode(tag.as_ref()),
        )
        .body(Body::from(body))
        .unwrap()
}

async fn code(app: &Router, who: &Who, channel: &str) -> Value {
    let (st, _, body) = call(
        app,
        req("POST", "/api/v1/chats/codes", who, json!({ "channel": channel })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{}", String::from_utf8_lossy(&body));
    json_of(&body)
}

#[tokio::test]
async fn telegram_codes_links_and_the_webhook_secret() {
    let (app, who, calls) = instance(true).await;

    let (st, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_of(&body), json!({ "links": [], "groups": [], "places": [] }));
    let (st, _, body) = call(&app, req("GET", "/api/v1/chats/channels", &who, Value::Null)).await;
    assert_eq!(st, StatusCode::OK);
    let channels = json_of(&body);
    assert_eq!(
        channels[0],
        json!({ "id": "telegram", "title": "Telegram", "configured": true, "two_way": true,
                "confirmed": true, "address": "@nova_test_bot", "link": "/start {code}",
                "stop": "/unlink", "window_hours": null, "setting": "telegram",
                "groups": true, "topics": channels[0]["topics"], "connect": "/here" })
    );
    assert_eq!(
        (
            channels[1]["id"].as_str(),
            channels[1]["address"].as_str(),
            channels[1]["window_hours"].as_i64()
        ),
        (Some("whatsapp"), Some("+15550001111"), Some(24))
    );

    let c = code(&app, &who, "telegram").await;
    let code = c["code"].as_str().unwrap().to_owned();
    assert_eq!(c["url"], format!("https://t.me/nova_test_bot?start={code}"));
    let (st, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/chats/codes",
            &who,
            json!({ "channel": "signal" }),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json_of(&body)["fields"][0]["field"], "channel");
    // Not signed in: no code.
    let (st, _, _) = call(
        &app,
        Request::post("/api/v1/chats/codes")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "channel": "telegram" }).to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // The webhook needs the secret token; without it nothing is linked.
    let update = telegram_text(1, 777, &format!("/start {code}"));
    for wrong in [None, Some("telegram-webhook-secret-wrong-wrong")] {
        let (st, _, _) = call(&app, telegram(update.clone(), wrong)).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    assert_eq!(json_of(&body)["links"], json!([]));
    let (st, _, _) = call(&app, telegram(update, Some(SECRET))).await;
    assert_eq!(st, StatusCode::OK);
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    let link = json_of(&body)["links"][0].clone();
    assert_eq!(
        (
            link["channel"].as_str(),
            link["display_name"].as_str(),
            link["approvals"].as_bool()
        ),
        (Some("telegram"), Some("@ada"), Some(true))
    );
    let replies: Vec<String> = calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, _)| m == "sendMessage")
        .map(|(_, b)| b["text"].as_str().unwrap().to_owned())
        .collect();
    assert!(replies[0].contains("now linked"), "{replies:?}");

    // Approvals from the chat can be turned off; the link can be removed (and the chat told).
    let id = link["id"].as_str().unwrap();
    let (st, _, body) = call(
        &app,
        req(
            "PATCH",
            &format!("/api/v1/chats/{id}"),
            &who,
            json!({ "approvals": false }),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(json_of(&body)["approvals"], false);
    let (st, _, _) = call(
        &app,
        req("DELETE", &format!("/api/v1/chats/{id}"), &who, Value::Null),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (st, _, _) = call(
        &app,
        req("DELETE", &format!("/api/v1/chats/{id}"), &who, Value::Null),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let last = calls.lock().unwrap().last().unwrap().1.clone();
    assert_eq!(
        (last["chat_id"].as_str(), last["text"].as_str()),
        (Some("777"), Some("This chat is no longer linked to Bragnan."))
    );
}

#[tokio::test]
async fn whatsapp_verification_and_signed_webhooks() {
    let (app, who, calls) = instance(true).await;
    let verify = |token: &str| {
        Request::get(format!(
            "/api/v1/channels/whatsapp/webhook?hub.mode=subscribe&hub.verify_token={token}&hub.challenge=1158201444"
        ))
        .body(Body::empty())
        .unwrap()
    };
    let (st, _, body) = call(&app, verify("wa-verify")).await;
    assert_eq!((st, body.as_slice()), (StatusCode::OK, b"1158201444".as_slice()));
    let (st, _, _) = call(&app, verify("guess")).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let c = code(&app, &who, "whatsapp").await;
    let code = c["code"].as_str().unwrap().to_owned();
    assert_eq!(c["url"], format!("https://wa.me/15550001111?text=link%20{code}"));
    let payload = whatsapp_text("wamid.in.1", "33612345678", &format!("link {code}"));
    // Signed with another key, or not at all: refused, nothing linked.
    let (st, _, _) = call(&app, whatsapp(&payload, "another-secret")).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let mut unsigned = whatsapp(&payload, APP_SECRET);
    unsigned.headers_mut().remove("x-hub-signature-256");
    let (st, _, _) = call(&app, unsigned).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert!(calls.lock().unwrap().is_empty());

    let (st, _, _) = call(&app, whatsapp(&payload, APP_SECRET)).await;
    assert_eq!(st, StatusCode::OK);
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    let links = json_of(&body)["links"].clone();
    assert_eq!(
        (links[0]["channel"].as_str(), links[0]["display_name"].as_str()),
        (Some("whatsapp"), Some("Ada"))
    );
    let messages = || -> Vec<Value> {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == "messages")
            .map(|(_, b)| b.clone())
            .collect()
    };
    let sent = messages().pop().unwrap();
    assert_eq!(sent["to"], "33612345678");
    assert!(sent["text"]["body"].as_str().unwrap().contains("now linked"));
    // Meta retries: the same message is handled once.
    let (st, _, _) = call(&app, whatsapp(&payload, APP_SECRET)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(messages().len(), 1);
}

#[tokio::test]
async fn text_messages_are_signed_by_twilio_and_answered_with_twiml() {
    let (app, who, calls) = instance(true).await;
    // Administration shows the address to give Twilio.
    let (st, _, body) = call(&app, req("GET", "/api/v1/admin/settings", &who, Value::Null)).await;
    assert_eq!(st, StatusCode::OK);
    let hooks = json_of(&body)["chat_webhooks"].clone();
    assert_eq!(
        (
            hooks["sms"].as_str(),
            hooks["whatsapp"].as_str(),
            hooks.get("telegram")
        ),
        (
            Some("http://localhost:3000/api/v1/channels/sms/webhook"),
            Some("http://localhost:3000/api/v1/channels/whatsapp/webhook"),
            None
        )
    );

    let c = code(&app, &who, "sms").await;
    let code = c["code"].as_str().unwrap().to_owned();
    assert_eq!(c["url"], format!("sms:+15550002222?body=link%20{code}"));
    let text = format!("link {code}");
    let link = [
        ("MessageSid", "SM1"),
        (
            "AccountSid",
            concat!("AC", "0123456789abcdef", "0123456789abcdef"),
        ),
        ("From", "+33612345678"),
        ("To", "+15550002222"),
        ("Body", text.as_str()),
        ("NumMedia", "0"),
    ];
    // Signed with another token: refused, nothing linked.
    let (st, _, _) = call(&app, sms(&link, "another-token")).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert!(calls.lock().unwrap().is_empty());

    let (st, h, body) = call(&app, sms(&link, TWILIO_TOKEN)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "text/xml");
    assert!(String::from_utf8_lossy(&body).ends_with("<Response></Response>"));
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    assert_eq!(json_of(&body)["links"][0]["channel"], "sms");
    let sent = || -> Vec<Value> {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == "twilio:Messages.json")
            .map(|(_, b)| b.clone())
            .collect()
    };
    let linked = sent().pop().unwrap();
    assert_eq!(
        (linked["To"].as_str(), linked["From"].as_str()),
        (Some("+33612345678"), Some("+15550002222"))
    );
    assert!(linked["Body"].as_str().unwrap().contains("now linked"));

    // STOP is Twilio's: it answers it, and Bragnan leaves it alone.
    let stop = [
        ("MessageSid", "SM2"),
        ("From", "+33612345678"),
        ("Body", "STOP"),
        ("OptOutType", "STOP"),
    ];
    let (st, _, _) = call(&app, sms(&stop, TWILIO_TOKEN)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(sent().len(), 1);
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    assert_eq!(json_of(&body)["links"].as_array().map(Vec::len), Some(1));

    // The word that unlinks is `unlink`, with or without its slash.
    let unlink = [
        ("MessageSid", "SM3"),
        ("From", "+33612345678"),
        ("Body", "unlink"),
    ];
    let (st, _, _) = call(&app, sms(&unlink, TWILIO_TOKEN)).await;
    assert_eq!(st, StatusCode::OK);
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    assert_eq!(json_of(&body)["links"], json!([]));
    assert!(
        sent().pop().unwrap()["Body"]
            .as_str()
            .unwrap()
            .contains("no longer linked")
    );
}

#[tokio::test]
async fn without_chat_apps_there_is_nothing_to_link() {
    let (app, who, _) = instance(false).await;
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    assert_eq!(json_of(&body), json!({ "links": [], "groups": [], "places": [] }));
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats/channels", &who, Value::Null)).await;
    let channels = json_of(&body);
    assert!(
        channels
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["configured"] == false && c["address"].is_null()),
        "{channels}"
    );
    let (st, _, _) = call(
        &app,
        Request::post("/api/v1/channels/carrier-pigeon/webhook")
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _, _) = call(
        &app,
        req(
            "POST",
            "/api/v1/chats/codes",
            &who,
            json!({ "channel": "telegram" }),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let (st, _, _) = call(&app, telegram(telegram_text(1, 777, "hi"), Some(SECRET))).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _, _) = call(&app, whatsapp(&whatsapp_text("w.1", "336", "hi"), APP_SECRET)).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_one_way_app_keeps_the_destination_people_give_sealed() {
    let (app, who, _, db) = instance_with(false, true).await;
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats/channels", &who, Value::Null)).await;
    let channels = json_of(&body);
    let webhook = channels
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "webhook")
        .unwrap();
    assert_eq!(
        (&webhook["configured"], &webhook["two_way"], &webhook["link"]),
        (&json!(true), &json!(false), &json!(""))
    );
    // No code: nothing is written there.
    let (st, _, _) = call(
        &app,
        req(
            "POST",
            "/api/v1/chats/codes",
            &who,
            json!({ "channel": "webhook" }),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let add = |destination: &str| {
        req(
            "POST",
            "/api/v1/chats/destinations",
            &who,
            json!({ "channel": "webhook", "destination": destination }),
        )
    };
    let (st, _, body) = call(&app, add("ftp://hooks.example.test/x")).await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let (st, _, body) = call(&app, add("http://127.0.0.1:9/first")).await;
    assert_eq!(st, StatusCode::CREATED);
    let first = json_of(&body);
    let (st, _, body) = call(&app, add("http://127.0.0.1:9/hook")).await;
    assert_eq!(st, StatusCode::CREATED);
    let created = json_of(&body);
    let secret = created["secret"].as_str().unwrap().to_owned();
    assert!(secret.starts_with("whsec_"), "{created}");
    assert_eq!(created["link"]["display_name"], "127.0.0.1");

    // One destination per person and app: the second replaced the first.
    let (_, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
    let links = json_of(&body)["links"].clone();
    assert_eq!(links.as_array().unwrap().len(), 1);
    assert_eq!(links[0]["id"], created["link"]["id"]);
    assert_ne!(links[0]["id"], first["link"]["id"]);
    assert!(!links.to_string().contains("whsec_"));

    // Sealed in the database: neither the address nor the secret is readable there.
    let id: uuid::Uuid = created["link"]["id"].as_str().unwrap().parse().unwrap();
    let (external_id, ciphertext): (String, Vec<u8>) =
        bragnan_db::sqlx::query_as("SELECT external_id, ciphertext FROM chat_links WHERE id = $1")
            .bind(id)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(external_id, format!("d:{id}"));
    let raw = String::from_utf8_lossy(&ciphertext);
    assert!(!raw.contains("127.0.0.1") && !raw.contains(&secret[6..]));

    // Nobody answers there: approvals stay off.
    let (st, _, _) = call(
        &app,
        req(
            "PATCH",
            &format!("/api/v1/chats/{id}"),
            &who,
            json!({ "approvals": true }),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _, _) = call(
        &app,
        req("DELETE", &format!("/api/v1/chats/{id}"), &who, Value::Null),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
}

/// What somebody writes in a topic of a Telegram group.
fn in_topic(update_id: i64, words: &str) -> Value {
    json!({ "update_id": update_id, "message": {
        "message_id": update_id, "text": words, "message_thread_id": 7, "is_topic_message": true,
        "chat": { "id": -1001, "type": "supergroup", "title": "Family", "is_forum": true },
        "from": { "id": 777, "first_name": "Ada", "username": "ada" } } })
}

#[tokio::test]
async fn a_group_is_connected_from_itself_and_set_from_the_app() {
    let (app, who, _calls) = instance(true).await;
    let c = code(&app, &who, "telegram").await;
    let start = telegram_text(1, 777, &format!("/start {}", c["code"].as_str().unwrap()));
    for update in [start, in_topic(2, "/here"), in_topic(3, "The trip to Rome")] {
        let (st, _, _) = call(&app, telegram(update, Some(SECRET))).await;
        assert_eq!(st, StatusCode::OK);
    }
    let chats = async || {
        let (st, _, body) = call(&app, req("GET", "/api/v1/chats", &who, Value::Null)).await;
        assert_eq!(st, StatusCode::OK);
        json_of(&body)
    };
    let all = chats().await;
    let group = &all["groups"][0];
    assert_eq!(
        (group["title"].as_str(), group["every_message"].as_bool()),
        (Some("Family"), Some(true))
    );
    let topic = &all["places"][0];
    assert_eq!(
        (&topic["group_id"], &topic["topic"]),
        (&group["id"], &json!(true))
    );

    // Only what mentions the assistant; the subject its topic is about.
    let path = format!("/api/v1/chats/groups/{}", group["id"].as_str().unwrap());
    let patch = req("PATCH", &path, &who, json!({ "every_message": false }));
    let (st, _, body) = call(&app, patch).await;
    assert_eq!(
        (st, &json_of(&body)["every_message"]),
        (StatusCode::OK, &json!(false))
    );
    let body = json!({ "title": "Rome" });
    let (st, _, body) = call(&app, req("POST", "/api/v1/memory/contexts", &who, body)).await;
    assert_eq!(st, StatusCode::CREATED, "{}", String::from_utf8_lossy(&body));
    let subject = json_of(&body)["id"].clone();
    let place = format!("/api/v1/chats/places/{}", topic["id"].as_str().unwrap());
    let body = json!({ "context_id": subject });
    let (st, _, _) = call(&app, req("PATCH", &place, &who, body)).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(chats().await["places"][0]["context_id"], subject);
    // A subject that is nobody's is refused, and so is the group of nobody.
    let body = json!({ "context_id": uuid::Uuid::now_v7() });
    let (st, _, _) = call(&app, req("PATCH", &place, &who, body)).await;
    assert!(st.is_client_error(), "{st}");

    let (st, _, _) = call(&app, req("DELETE", &path, &who, Value::Null)).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (st, _, _) = call(&app, req("DELETE", &path, &who, Value::Null)).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let left = chats().await;
    assert_eq!((&left["groups"], &left["places"]), (&json!([]), &json!([])));
    assert_eq!(left["links"].as_array().unwrap().len(), 1);
}
