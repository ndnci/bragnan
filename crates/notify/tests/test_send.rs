#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Send a test" tells the truth: refused when nothing can reach the person, then, channel by
//! channel and device by device, what the push service or the mail server answered. The push
//! service here is as strict as Apple's: it refuses a message signed with a `localhost` contact.

use std::sync::{Arc, Mutex};

use axum::{Json, Router, extract::Path, extract::State, http::HeaderMap, http::StatusCode, routing::post};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify::deliver::{self, Channels};
use bragnan_notify::email::{Email, Mailer, SendError, SendFuture};
use bragnan_notify::settings::{self, Settings};
use bragnan_notify::test_send::{self, Available, Delivery, Readiness};
use bragnan_vault::{Envelope, Keyring};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Default)]
struct Mailbox(Mutex<Vec<Email>>, Mutex<Option<SendError>>);

impl Mailer for Mailbox {
    fn send<'a>(&'a self, email: &'a Email) -> SendFuture<'a> {
        Box::pin(async move {
            if let Some(e) = self.1.lock().unwrap().clone() {
                return Err(e);
            }
            self.0.lock().unwrap().push(email.clone());
            Ok(())
        })
    }
}

/// The `sub` claim of a VAPID `Authorization` header.
fn contact_of(headers: &HeaderMap) -> String {
    let auth = headers["authorization"].to_str().unwrap();
    let token = auth.strip_prefix("vapid t=").unwrap().split(',').next().unwrap();
    let claims: Value =
        serde_json::from_slice(&B64.decode(token.split('.').nth(1).unwrap()).unwrap()).unwrap();
    claims["sub"].as_str().unwrap().to_owned()
}

type Contacts = Arc<Mutex<Vec<String>>>;

/// `/push/201` takes the message, any other status is what it answers.
async fn push_service(
    State(contacts): State<Contacts>,
    Path(status): Path<u16>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    let contact = contact_of(&headers);
    contacts.lock().unwrap().push(contact.clone());
    let fine =
        (contact.starts_with("mailto:") || contact.starts_with("https://")) && !contact.contains("localhost");
    if fine {
        (StatusCode::from_u16(status).unwrap(), Json(json!({})))
    } else {
        (StatusCode::FORBIDDEN, Json(json!({ "reason": "BadJwtToken" })))
    }
}

async fn start_push_service() -> (String, Contacts) {
    let contacts = Contacts::default();
    let app = Router::new()
        .route("/push/{status}", post(push_service))
        .with_state(contacts.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (origin, contacts)
}

async fn person(db: &Db) -> Scope {
    let scope = Scope {
        tenant_id: Uuid::now_v7(),
        user_id: Uuid::now_v7(),
    };
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(scope.tenant_id)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, 'Ada')")
        .bind(scope.user_id)
        .bind(scope.tenant_id)
        .bind(format!("{}@example.test", scope.user_id))
        .execute(db.system())
        .await
        .unwrap();
    scope
}

/// Registers a browser. The API refuses plain HTTP endpoints, so the row is written directly.
async fn browser(db: &Db, who: Scope, endpoint: &str, label: &str) {
    let key = aws_lc_rs::agreement::PrivateKey::generate(&aws_lc_rs::agreement::ECDH_P256).unwrap();
    sqlx::query(
        "INSERT INTO push_subscriptions (id, tenant_id, user_id, endpoint, p256dh, auth, label)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::now_v7())
    .bind(who.tenant_id)
    .bind(who.user_id)
    .bind(endpoint)
    .bind(key.compute_public_key().unwrap().as_ref())
    .bind([3u8; 16].as_slice())
    .bind(label)
    .execute(db.system())
    .await
    .unwrap();
}

fn channels(mailer: Option<Arc<Mailbox>>, public_url: &'static str) -> Channels {
    // The contact is the one a server at this address sends when nobody set one.
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_PUBLIC_URL" => Some(public_url.into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        _ => None,
    })
    .unwrap();
    let mut ch = Channels::new(
        mailer.map(|m| m as Arc<dyn Mailer>),
        Envelope::new(Arc::new(Keyring::from_key(1, [9u8; 32]))),
        cfg.public_url.clone(),
        cfg.push_contact.clone(),
    );
    ch.push_policy = bragnan_net::Policy::AllowPrivate;
    ch
}

const NOTHING: Available = Available {
    email: false,
    chat: false,
    mobile_push: false,
};
const EMAIL: Available = Available {
    email: true,
    ..NOTHING
};

/// Sends a test as the API does, lets the worker deliver, and reads what happened.
async fn test(db: &Db, who: Scope, ch: &Channels, available: Available) -> Vec<Delivery> {
    let mut tx = db.scoped(who).await.unwrap();
    let s = settings::get(&mut tx).await.unwrap();
    let reach = test_send::reach(&mut tx, &s, available).await.unwrap();
    let id = test_send::send(&mut tx, &reach).await.unwrap();
    let waiting = test_send::deliveries(&mut tx, id).await.unwrap();
    assert!(waiting.iter().all(|d| d.status == "pending"));
    tx.commit().await.unwrap();
    deliver::run(db.system(), ch).await.unwrap();
    let mut tx = db.scoped(who).await.unwrap();
    test_send::deliveries(&mut tx, id).await.unwrap()
}

#[tokio::test]
async fn a_test_is_refused_when_nothing_can_reach_the_person() {
    let db = fresh_db().await;
    let ada = person(&db).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let mut s = Settings::default();

    // Just installed: push is on but no browser was registered, email has no account to send from.
    let reach = test_send::reach(&mut tx, &s, NOTHING).await.unwrap();
    assert_eq!(
        (reach.push, reach.email, reach.chat),
        (
            Readiness::NoDevice,
            Readiness::NotConfigured,
            Readiness::NotConfigured
        )
    );
    let refused = test_send::send(&mut tx, &reach).await.unwrap_err();
    assert_eq!(
        (refused.fields[0].field.as_str(), refused.fields[0].code.as_str()),
        ("channels", "no_channel")
    );

    s.push_enabled = false;
    let all = Available {
        email: true,
        chat: true,
        mobile_push: true,
    };
    let reach = test_send::reach(&mut tx, &s, all).await.unwrap();
    assert_eq!(
        (reach.push, reach.email, reach.chat),
        (Readiness::Off, Readiness::Off, Readiness::NoChat)
    );
    drop(tx);
    let inbox: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(inbox, 0, "a refused test leaves nothing behind");
}

#[tokio::test]
async fn each_device_says_what_its_push_service_answered() {
    let db = fresh_db().await;
    let ada = person(&db).await;
    let (service, contacts) = start_push_service().await;
    browser(&db, ada, &format!("{service}/push/201"), "Firefox · Linux").await;
    browser(&db, ada, &format!("{service}/push/410"), "Chrome · Android").await;
    browser(&db, ada, &format!("{service}/push/403"), "Safari · macOS").await;
    // Nobody listens on the discard port.
    browser(&db, ada, "http://127.0.0.1:9/push", "Edge · Windows").await;

    // Quiet hours all day, urgent ones included: someone asked for this one, it goes out.
    let mut tx = db.scoped(ada).await.unwrap();
    let quiet = Settings {
        quiet_start: Some(0),
        quiet_end: Some(1439),
        quiet_allow_urgent: false,
        ..Settings::default()
    };
    settings::put(&mut tx, &quiet).await.unwrap();
    tx.commit().await.unwrap();

    let ch = channels(None, "http://localhost:3100");
    let result = test(&db, ada, &ch, NOTHING).await;
    assert_eq!(result.len(), 1, "push only");
    assert_eq!(
        (result[0].channel.as_str(), result[0].status.as_str()),
        ("push", "sent")
    );
    let mut said: Vec<_> = result[0]
        .outcomes
        .iter()
        .map(|o| {
            (
                o.name.as_deref().unwrap(),
                o.delivered,
                o.reason.as_deref(),
                o.status,
                o.removed,
            )
        })
        .collect();
    said.sort();
    assert_eq!(
        said,
        vec![
            ("Chrome · Android", false, Some("expired"), Some(410), true),
            ("Edge · Windows", false, Some("unreachable"), None, false),
            ("Firefox · Linux", true, None, None, false),
            ("Safari · macOS", false, Some("unauthorized"), Some(403), false),
        ]
    );
    // The owner's bug: at http://localhost:3100 the contact was that address, which Apple refuses.
    for contact in contacts.lock().unwrap().iter() {
        assert!(
            contact.starts_with("https://") && !contact.contains("localhost"),
            "{contact}"
        );
    }

    // Again at once, with the expired browser forgotten; nothing waits for a retry.
    let again = test(&db, ada, &ch, NOTHING).await;
    assert_eq!(again[0].outcomes.len(), 3);
    let waiting: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notification_deliveries WHERE status = 'pending'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(waiting, 0);
}

#[tokio::test]
async fn a_test_that_reaches_no_device_says_so_and_is_not_sent_later() {
    let db = fresh_db().await;
    let ada = person(&db).await;
    let (service, _) = start_push_service().await;
    browser(&db, ada, &format!("{service}/push/503"), "Firefox").await;
    let result = test(&db, ada, &channels(None, "https://b.example.org"), NOTHING).await;
    assert_eq!(
        (result[0].status.as_str(), result[0].reason.as_deref()),
        ("failed", Some("server_error"))
    );
    assert_eq!(result[0].outcomes[0].status, Some(503));
}

#[tokio::test]
async fn email_is_tested_too_and_its_failure_is_named() {
    let db = fresh_db().await;
    let ada = person(&db).await;
    let mailbox = Arc::new(Mailbox::default());
    let ch = channels(Some(mailbox.clone()), "https://b.example.org");
    let mut tx = db.scoped(ada).await.unwrap();
    let on = Settings {
        email_enabled: true,
        digest_enabled: true,
        ..Settings::default()
    };
    settings::put(&mut tx, &on).await.unwrap();
    tx.commit().await.unwrap();

    let result = test(&db, ada, &ch, EMAIL).await;
    assert_eq!(
        (result[0].channel.as_str(), result[0].status.as_str()),
        ("email", "sent")
    );
    assert_eq!(
        mailbox.0.lock().unwrap()[0].to,
        format!("{}@example.test", ada.user_id)
    );

    *mailbox.1.lock().unwrap() = Some(SendError::Retry("unreachable"));
    let result = test(&db, ada, &ch, EMAIL).await;
    assert_eq!(
        (result[0].status.as_str(), result[0].reason.as_deref()),
        ("failed", Some("unreachable"))
    );

    // Nobody else reads it.
    let eve = person(&db).await;
    let id: Uuid = sqlx::query_scalar("SELECT id FROM notifications LIMIT 1")
        .fetch_one(db.system())
        .await
        .unwrap();
    let mut tx = db.scoped(eve).await.unwrap();
    assert!(test_send::deliveries(&mut tx, id).await.is_err());
}
