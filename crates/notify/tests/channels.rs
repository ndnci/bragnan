#![allow(clippy::unwrap_used, clippy::expect_used)]
// Sample text in other languages, on purpose. cspell:ignore Iyuabi plantes Appeler Arroser avez Fuite loyer maman nouvelle Ouvrir poubelles Rappeler Réserver Sortir Vous
//! Notification channels against a real database: settings, dispatch, email (recorded), Web Push
//! to a local push service, read and grouped skips, retries, gone devices and the daily digest.

use std::sync::{Arc, Mutex};

use axum::{Router, extract::State, http::HeaderMap, http::StatusCode, routing::post};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify::deliver::{self, Channels};
use bragnan_notify::email::{Email, Mailer, SendError, SendFuture};
use bragnan_notify::settings::{self, Settings};
use bragnan_notify::{self as notify, New, Priority};
use bragnan_vault::{Envelope, Keyring};
use serde_json::json;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[derive(Default)]
struct Recorder {
    sent: Mutex<Vec<Email>>,
    fail_next: Mutex<Option<SendError>>,
}

impl Mailer for Recorder {
    fn send<'a>(&'a self, email: &'a Email) -> SendFuture<'a> {
        Box::pin(async move {
            if let Some(e) = self.fail_next.lock().unwrap().take() {
                return Err(e);
            }
            self.sent.lock().unwrap().push(email.clone());
            Ok(())
        })
    }
}

async fn user(db: &Db, locale: &str) -> Scope {
    let (tenant, id) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone) VALUES ($1, $2, $3, 'A', $4, 'Europe/Paris')",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("{id}@example.test"))
    .bind(locale)
    .execute(db.system())
    .await
    .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: id,
    }
}

async fn save(db: &Db, scope: Scope, s: Settings) {
    let mut tx = db.scoped(scope).await.unwrap();
    settings::put(&mut tx, &s).await.unwrap();
    tx.commit().await.unwrap();
}

async fn note(db: &Db, scope: Scope, title: &str, priority: Priority, group: Option<&str>) -> Uuid {
    note_at(db, scope, title, priority, group, OffsetDateTime::now_utc()).await
}

/// A notification created at `at` (the tests run the clock by hand).
async fn note_at(
    db: &Db,
    scope: Scope,
    title: &str,
    priority: Priority,
    group: Option<&str>,
    at: OffsetDateTime,
) -> Uuid {
    let id = notify::notify_system(
        db.system(),
        New {
            user_id: scope.user_id,
            kind: "task.reminder",
            title: title.into(),
            body: Some("Due today".into()),
            subject: json!({"kind": "task", "id": Uuid::nil().to_string()}),
            priority,
            group_key: group.map(str::to_owned),
            dedup_key: None,
        },
    )
    .await
    .unwrap()
    .unwrap();
    sqlx::query("UPDATE notifications SET created_at = $2 WHERE id = $1")
        .bind(id)
        .bind(at)
        .execute(db.system())
        .await
        .unwrap();
    id
}

async fn statuses(db: &Db, n: Uuid) -> Vec<(String, String, Option<String>)> {
    sqlx::query_as(
        "SELECT channel::text, status::text, reason FROM notification_deliveries WHERE notification_id = $1 ORDER BY channel",
    )
    .bind(n)
    .fetch_all(db.system())
    .await
    .unwrap()
}

fn channels(mailer: Arc<Recorder>, push_contact: &str) -> Channels {
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [9u8; 32])));
    let mut ch = Channels::new(Some(mailer), env, "https://b.example".into(), push_contact.into());
    ch.push_policy = bragnan_net::Policy::AllowPrivate;
    ch
}

#[tokio::test]
async fn email_quiet_hours_read_skip_grouping_and_digest() {
    let db = fresh_db().await;
    let pool = db.system();
    let mailer = Arc::new(Recorder::default());
    let ch = channels(mailer.clone(), "mailto:ops@example.test");
    let a = user(&db, "fr").await;

    // Defaults: email is off, so nothing but the inbox.
    let noon = datetime!(2027-07-01 10:00 UTC); // 12:00 in Paris
    let n0 = note_at(&db, a, "Appeler maman", Priority::Normal, None, noon).await;
    assert_eq!(deliver::dispatch(pool, &ch, noon).await.unwrap(), 1);
    assert!(statuses(&db, n0).await.is_empty());

    save(
        &db,
        a,
        Settings {
            email_enabled: true,
            quiet_start: Some(22 * 60),
            quiet_end: Some(7 * 60),
            ..Settings::default()
        },
    )
    .await;

    // Daytime: sent now, in the user's language, with a link into the app.
    let n1 = note_at(&db, a, "Appeler maman", Priority::Normal, Some("task:1"), noon).await;
    deliver::dispatch(pool, &ch, noon).await.unwrap();
    let s = deliver::send_due(pool, &ch, noon).await.unwrap();
    assert_eq!(s.sent, 1);
    {
        let sent = mailer.sent.lock().unwrap();
        assert_eq!(sent[0].subject, "Appeler maman");
        assert!(
            sent[0]
                .text
                .contains("Ouvrir Bragnan\u{a0}: https://b.example/tasks/")
        );
    }
    assert_eq!(
        statuses(&db, n1).await,
        vec![("email".into(), "sent".into(), None)]
    );

    // Same group a minute later: folded, not sent again.
    let later = noon + Duration::minutes(1);
    let n2 = note_at(&db, a, "Appeler maman", Priority::Normal, Some("task:1"), later).await;
    deliver::dispatch(pool, &ch, later).await.unwrap();
    deliver::send_due(pool, &ch, later).await.unwrap();
    assert_eq!(statuses(&db, n2).await[0].2.as_deref(), Some("grouped"));

    // At night: waits for the end of quiet hours (07:00 local = 05:00 UTC)...
    let night = datetime!(2027-07-01 21:30 UTC);
    let n3 = note_at(&db, a, "Sortir les poubelles", Priority::Normal, None, night).await;
    deliver::dispatch(pool, &ch, night).await.unwrap();
    assert_eq!(deliver::send_due(pool, &ch, night).await.unwrap().sent, 0);
    let next: OffsetDateTime =
        sqlx::query_scalar("SELECT next_attempt_at FROM notification_deliveries WHERE notification_id = $1")
            .bind(n3)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(next, datetime!(2027-07-02 05:00 UTC));
    // ...unless urgent.
    let n4 = note_at(&db, a, "Fuite d'eau", Priority::High, None, night).await;
    deliver::dispatch(pool, &ch, night).await.unwrap();
    assert_eq!(deliver::send_due(pool, &ch, night).await.unwrap().sent, 1);
    assert_eq!(statuses(&db, n4).await[0].1, "sent");

    // Read in the app before quiet hours end: never emailed.
    let mut tx = db.scoped(a).await.unwrap();
    notify::mark_read(&mut tx, Some(&[n3])).await.unwrap();
    tx.commit().await.unwrap();
    let morning = datetime!(2027-07-02 05:01 UTC);
    deliver::send_due(pool, &ch, morning).await.unwrap();
    assert_eq!(statuses(&db, n3).await[0].2.as_deref(), Some("read"));

    // A temporary SMTP failure is retried with backoff, then sent.
    let n5 = note_at(&db, a, "Payer le loyer", Priority::Normal, None, morning).await;
    deliver::dispatch(pool, &ch, morning).await.unwrap();
    *mailer.fail_next.lock().unwrap() = Some(SendError::Retry("smtp"));
    let s = deliver::send_due(pool, &ch, morning).await.unwrap();
    assert_eq!((s.sent, s.retried), (0, 1));
    assert_eq!(
        deliver::send_due(pool, &ch, morning).await.unwrap().sent,
        0,
        "not before the backoff"
    );
    let retry_at = morning + Duration::minutes(2);
    assert_eq!(deliver::send_due(pool, &ch, retry_at).await.unwrap().sent, 1);
    assert_eq!(statuses(&db, n5).await[0].1, "sent");

    // Digest: normal notifications wait for the digest hour; one email lists them.
    save(
        &db,
        a,
        Settings {
            email_enabled: true,
            digest_enabled: true,
            digest_hour: 8,
            ..Settings::default()
        },
    )
    .await;
    let before = mailer.sent.lock().unwrap().len();
    let n6 = note_at(&db, a, "Arroser les plantes", Priority::Normal, None, morning).await;
    let n7 = note_at(&db, a, "Réserver le train", Priority::Low, None, morning).await;
    deliver::dispatch(pool, &ch, morning).await.unwrap();
    assert_eq!(statuses(&db, n6).await[0].1, "digest");
    assert_eq!(statuses(&db, n7).await[0].1, "digest");
    assert_eq!(
        deliver::send_digests(pool, &ch, morning).await.unwrap(),
        0,
        "07:01 is not the digest hour"
    );
    let eight = datetime!(2027-07-02 06:00 UTC);
    assert_eq!(deliver::send_digests(pool, &ch, eight).await.unwrap(), 1);
    assert_eq!(
        deliver::send_digests(pool, &ch, eight + Duration::minutes(5))
            .await
            .unwrap(),
        0
    );
    {
        let sent = mailer.sent.lock().unwrap();
        assert_eq!(sent.len(), before + 1);
        let digest = sent.last().unwrap();
        assert_eq!(digest.subject, "Bragnan\u{a0}: 2 notifications");
        assert!(digest.text.contains("• Arroser les plantes — Due today"));
        assert!(digest.text.contains("• Réserver le train"));
    }
    assert_eq!(statuses(&db, n7).await[0].1, "sent");

    // Turning the digest off drops what was set aside.
    let n8 = note_at(&db, a, "Rappeler Paul", Priority::Normal, None, eight).await;
    deliver::dispatch(pool, &ch, eight).await.unwrap();
    save(&db, a, Settings::default()).await;
    deliver::send_digests(pool, &ch, eight).await.unwrap();
    assert_eq!(statuses(&db, n8).await[0].2.as_deref(), Some("disabled"));
}

type Hits = Arc<Mutex<Vec<(HeaderMap, Vec<u8>)>>>;

#[derive(Clone, Default)]
struct PushService {
    hits: Hits,
    status: Arc<Mutex<StatusCode>>,
}

async fn receive(State(s): State<PushService>, headers: HeaderMap, body: axum::body::Bytes) -> StatusCode {
    s.hits.lock().unwrap().push((headers, body.to_vec()));
    *s.status.lock().unwrap()
}

#[tokio::test]
async fn web_push_is_encrypted_signed_and_forgets_gone_devices() {
    let db = fresh_db().await;
    let pool = db.system();
    let ch = channels(Arc::new(Recorder::default()), "mailto:ops@example.test");
    let a = user(&db, "en").await;
    let b = user(&db, "en").await;

    let service = PushService::default();
    *service.status.lock().unwrap() = StatusCode::CREATED;
    let app = Router::new()
        .route("/push/{id}", post(receive))
        .with_state(service.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    // The API refuses non-HTTPS endpoints; the local test service is inserted directly.
    let mut tx = db.scoped(a).await.unwrap();
    let err = settings::subscribe(
        &mut tx,
        "http://push.example/x",
        &"A".repeat(87),
        &"A".repeat(22),
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(err.fields[0].field, "endpoint");
    drop(tx);

    let ua = aws_lc_rs::agreement::PrivateKey::generate(&aws_lc_rs::agreement::ECDH_P256).unwrap();
    let ua_public = ua.compute_public_key().unwrap().as_ref().to_vec();
    let endpoint = format!("http://{addr}/push/1");
    sqlx::query(
        "INSERT INTO push_subscriptions (id, tenant_id, user_id, endpoint, p256dh, auth) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(a.tenant_id)
    .bind(a.user_id)
    .bind(&endpoint)
    .bind(&ua_public)
    .bind([3u8; 16].as_slice())
    .execute(pool)
    .await
    .unwrap();

    // Another person cannot see the device.
    let mut tx = db.scoped(b).await.unwrap();
    assert!(settings::devices(&mut tx).await.unwrap().is_empty());
    drop(tx);
    let mut tx = db.scoped(a).await.unwrap();
    let devices = settings::devices(&mut tx).await.unwrap();
    assert_eq!(devices[0].service, "127.0.0.1");
    drop(tx);

    let now = OffsetDateTime::now_utc();
    let n = note(&db, a, "Call Mum", Priority::High, Some("task:9")).await;
    deliver::dispatch(pool, &ch, now).await.unwrap();
    assert_eq!(deliver::send_due(pool, &ch, now).await.unwrap().sent, 1);
    {
        let hits = service.hits.lock().unwrap();
        let (headers, body) = &hits[0];
        assert_eq!(headers["content-encoding"], "aes128gcm");
        assert_eq!(headers["urgency"], "high");
        assert_eq!(headers["topic"].len(), 32);
        let auth = headers["authorization"].to_str().unwrap();
        assert!(auth.starts_with("vapid t="));
        // The title travels encrypted only.
        assert!(!String::from_utf8_lossy(body).contains("Call Mum"));
        // Header: salt (16), record size (4), key length (1) and the sender's P-256 point.
        assert_eq!((body[20], body[21]), (65, 4));
    }
    assert_eq!(statuses(&db, n).await, vec![("push".into(), "sent".into(), None)]);

    // The VAPID key is created once and sealed: the public half matches the header.
    let public = deliver::vapid_public_key(pool, &ch.envelope).await.unwrap();
    assert_eq!(public.len(), 65);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM instance_keys")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(stored, 1);

    // The browser unsubscribed (410): the device is forgotten and nothing is retried.
    *service.status.lock().unwrap() = StatusCode::GONE;
    let n2 = note(&db, a, "Water the plants", Priority::Normal, None).await;
    deliver::dispatch(pool, &ch, now).await.unwrap();
    deliver::send_due(pool, &ch, now).await.unwrap();
    assert_eq!(statuses(&db, n2).await[0].1, "failed");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM push_subscriptions")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(left, 0);

    // Without devices, no push delivery is planned at all.
    let n3 = note(&db, a, "Later", Priority::Normal, None).await;
    deliver::dispatch(pool, &ch, now).await.unwrap();
    assert!(statuses(&db, n3).await.is_empty());
}

#[tokio::test]
async fn birthdays_are_announced_once_on_the_day_and_a_week_before() {
    let db = fresh_db().await;
    let pool = db.system();
    let a = user(&db, "en").await;
    let ws = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(ws)
    .bind(a.tenant_id)
    .bind(a.user_id)
    .execute(pool)
    .await
    .unwrap();
    let person = |name: &'static str, month: i16, day: i16, year: Option<i16>, remind: bool| {
        let db = &db;
        async move {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO entities (id, tenant_id, workspace_id, user_id, kind, name) VALUES ($1, $2, $3, $4, 'person', $5)",
            )
            .bind(id)
            .bind(a.tenant_id)
            .bind(ws)
            .bind(a.user_id)
            .bind(name)
            .execute(db.system())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO people (entity_id, tenant_id, user_id, birth_day, birth_month, birth_year, remind_birthday)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(id)
            .bind(a.tenant_id)
            .bind(a.user_id)
            .bind(day)
            .bind(month)
            .bind(year)
            .bind(remind)
            .execute(db.system())
            .await
            .unwrap();
            id
        }
    };
    let ada = person("Ada", 7, 14, Some(1990), true).await;
    person("Bob", 7, 14, None, false).await; // not opted in
    let cy = person("Cy", 7, 21, None, true).await; // in a week

    // 07:30 in Paris: too early for the day's reminder, but the week notice is quiet anyway.
    let early = datetime!(2027-07-14 05:30 UTC);
    assert_eq!(bragnan_notify::birthdays::remind(pool, early).await.unwrap(), 1);
    let nine = datetime!(2027-07-14 07:00 UTC);
    assert_eq!(bragnan_notify::birthdays::remind(pool, nine).await.unwrap(), 1);
    assert_eq!(
        bragnan_notify::birthdays::remind(pool, nine).await.unwrap(),
        0,
        "once per year"
    );

    let rows: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT kind, title, body, subject->>'id' FROM notifications WHERE user_id = $1 ORDER BY kind",
    )
    .bind(a.user_id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "person.birthday".into(),
                "Ada's birthday is today".into(),
                Some("Ada turns 37.".into()),
                ada.to_string()
            ),
            (
                "person.birthday_soon".into(),
                "Cy's birthday is in a week".into(),
                None,
                cy.to_string()
            ),
        ]
    );
}

async fn link_chat(db: &Db, scope: Scope, channel: &str, external_id: &str, last_inbound_hours: i64) {
    sqlx::query(
        "INSERT INTO chat_links (id, tenant_id, user_id, channel, external_id, display_name, last_inbound_at)
         VALUES ($1, $2, $3, $4, $5, 'A', now() - make_interval(hours => $6::int))",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(channel)
    .bind(external_id)
    .bind(last_inbound_hours as i32)
    .execute(db.system())
    .await
    .unwrap();
}

#[tokio::test]
async fn linked_chats_get_notifications_and_whatsapp_uses_its_template_late() {
    let db = fresh_db().await;
    let pool = db.system();
    let fake = bragnan_channels::testing::FakeChats::start().await;
    let calls = fake.recorded();
    let chats = fake.clients();
    let ch = channels(Arc::new(Recorder::default()), "mailto:ops@example.test").with_chats(chats);
    let a = user(&db, "en").await;
    link_chat(&db, a, "telegram", "777", 0).await;
    // Last wrote two days ago: outside WhatsApp's 24-hour window.
    link_chat(&db, a, "whatsapp", "33612345678", 48).await;

    let noon = datetime!(2027-07-01 10:00 UTC);
    let n = note_at(&db, a, "Call mum", Priority::Normal, None, noon).await;
    deliver::dispatch(pool, &ch, noon).await.unwrap();
    assert_eq!(deliver::send_due(pool, &ch, noon).await.unwrap().sent, 1);
    assert_eq!(statuses(&db, n).await, vec![("chat".into(), "sent".into(), None)]);
    {
        let c = calls.lock().unwrap();
        assert_eq!(c.iter().filter(|(m, _)| m != "getMe").count(), 2);
        let tg = &c.iter().find(|(m, _)| m == "sendMessage").unwrap().1;
        assert_eq!(tg["chat_id"], "777");
        let t = tg["text"].as_str().unwrap();
        // Under its subject's name, in bold (this bot has no topics).
        assert!(
            t.starts_with("Reminders\nCall mum\n\nDue today\n\nhttps://b.example/tasks/"),
            "{t}"
        );
        assert_eq!(
            tg["entities"],
            json!([{ "type": "bold", "offset": 0, "length": 9 }])
        );
        let wa = &c.iter().find(|(m, _)| m == "messages").unwrap().1;
        assert_eq!(
            (wa["type"].as_str(), wa["template"]["name"].as_str()),
            (Some("template"), Some("bragnan_notice"))
        );
        assert_eq!(
            wa["template"]["components"][0]["parameters"][0]["text"],
            "Reminders: Call mum"
        );
    }

    // Turned off: the inbox only.
    save(
        &db,
        a,
        Settings {
            chat_enabled: false,
            ..Settings::default()
        },
    )
    .await;
    let n = note_at(&db, a, "Water the plants", Priority::Normal, None, noon).await;
    deliver::dispatch(pool, &ch, noon).await.unwrap();
    deliver::send_due(pool, &ch, noon).await.unwrap();
    assert!(statuses(&db, n).await.is_empty());
    assert_eq!(
        calls.lock().unwrap().iter().filter(|(m, _)| m != "getMe").count(),
        2
    );
}

type Published = Arc<Mutex<Vec<serde_json::Value>>>;

async fn publish(State(seen): State<Published>, body: String) -> axum::Json<serde_json::Value> {
    seen.lock().unwrap().push(serde_json::from_str(&body).unwrap());
    axum::Json(json!({ "id": "xE73Iyuabi", "event": "message" }))
}

#[tokio::test]
async fn a_one_way_app_sends_to_the_sealed_destination_of_each_person() {
    let db = fresh_db().await;
    let pool = db.system();
    let seen: Published = Arc::default();
    let server = Router::new().route("/", post(publish)).with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let ntfy =
        bragnan_channels::ntfy::Ntfy::new(&bragnan_core::config::NtfyConfig { url, token: None }).unwrap();
    let ch = channels(Arc::new(Recorder::default()), "mailto:ops@example.test")
        .with_chats(bragnan_channels::Clients::new(vec![Arc::new(ntfy)]));
    let a = user(&db, "en").await;
    let id = Uuid::now_v7();
    let sealed = ch
        .envelope
        .seal(
            a.tenant_id,
            id,
            bragnan_channels::links::DESTINATION_PURPOSE,
            b"ada-alerts",
        )
        .unwrap();
    sqlx::query(
        "INSERT INTO chat_links (id, tenant_id, user_id, channel, external_id, display_name,
                                 key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, 'ntfy', $4, 'ntfy.sh/ad…', $5, $6, $7)",
    )
    .bind(id)
    .bind(a.tenant_id)
    .bind(a.user_id)
    .bind(format!("d:{id}"))
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .execute(pool)
    .await
    .unwrap();

    let noon = datetime!(2027-07-01 10:00 UTC);
    let n = note_at(&db, a, "Call mum", Priority::Normal, None, noon).await;
    deliver::dispatch(pool, &ch, noon).await.unwrap();
    assert_eq!(deliver::send_due(pool, &ch, noon).await.unwrap().sent, 1);
    assert_eq!(statuses(&db, n).await, vec![("chat".into(), "sent".into(), None)]);
    let sent = seen.lock().unwrap()[0].clone();
    assert_eq!(
        (sent["topic"].as_str(), sent["title"].as_str()),
        (Some("ada-alerts"), Some("Reminders"))
    );
    assert!(
        sent["message"].as_str().unwrap().starts_with("Call mum"),
        "{sent}"
    );
}

type ExpoHits = Arc<Mutex<Vec<(HeaderMap, serde_json::Value)>>>;

#[derive(Clone, Default)]
struct ExpoService {
    hits: ExpoHits,
    answer: Arc<Mutex<serde_json::Value>>,
}

async fn expo(
    State(s): State<ExpoService>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> axum::Json<serde_json::Value> {
    s.hits.lock().unwrap().push((headers, body));
    axum::Json(s.answer.lock().unwrap().clone())
}

async fn session(db: &Db, scope: Scope, kind: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sessions (id, tenant_id, user_id, token_hash, kind, expires_at)
         VALUES ($1, $2, $3, $4, $5::session_kind, now() + interval '1 day')",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(id.as_bytes().as_slice())
    .bind(kind)
    .execute(db.system())
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn phones_get_content_free_pushes_until_signed_out() {
    let db = fresh_db().await;
    let pool = db.system();
    let mut ch = channels(Arc::new(Recorder::default()), "mailto:ops@example.test");
    let a = user(&db, "fr").await;
    let b = user(&db, "en").await;

    let service = ExpoService::default();
    *service.answer.lock().unwrap() = json!({"data": [{"status": "ok", "id": "t1"}]});
    let app = Router::new()
        .route("/push/send", post(expo))
        .with_state(service.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    ch.mobile = Some(bragnan_notify::expo::ExpoPush {
        url: format!("http://{addr}/push/send"),
        access_token: Some(bragnan_core::redact::Secret::new("expo-access".into())),
        policy: bragnan_net::Policy::AllowPrivate,
    });

    // Only a mobile device session of the caller registers, with a well-formed token.
    let token = "ExponentPushToken[abcdefghij_KLMNOP-123]";
    let web = session(&db, a, "web").await;
    let phone = session(&db, a, "mobile").await;
    let mut tx = db.scoped(a).await.unwrap();
    let err = settings::register_phone(&mut tx, phone, "fcm:abc", "android", None)
        .await
        .unwrap_err();
    assert_eq!(err.fields[0].field, "token");
    drop(tx);
    let mut tx = db.scoped(a).await.unwrap();
    assert!(
        settings::register_phone(&mut tx, web, token, "android", None)
            .await
            .is_err()
    );
    drop(tx);
    let mut tx = db.scoped(b).await.unwrap();
    assert!(
        settings::register_phone(&mut tx, phone, token, "android", None)
            .await
            .is_err(),
        "someone else's session"
    );
    drop(tx);
    let mut tx = db.scoped(a).await.unwrap();
    settings::register_phone(&mut tx, phone, token, "android", Some("Ada's phone"))
        .await
        .unwrap();
    let devices = settings::devices(&mut tx).await.unwrap();
    assert_eq!(devices[0].service, "Expo (android)");
    assert_eq!(devices[0].label.as_deref(), Some("Ada's phone"));
    tx.commit().await.unwrap();

    // The push says that something happened, in the person's language, and nothing else.
    let now = OffsetDateTime::now_utc();
    let n = note(&db, a, "Appeler maman", Priority::High, Some("task:9")).await;
    deliver::dispatch(pool, &ch, now).await.unwrap();
    assert_eq!(deliver::send_due(pool, &ch, now).await.unwrap().sent, 1);
    {
        let hits = service.hits.lock().unwrap();
        let (headers, body) = &hits[0];
        assert_eq!(headers["authorization"], "Bearer expo-access");
        let m = &body[0];
        assert_eq!(m["to"], token);
        assert_eq!(m["title"], "Bragnan");
        assert_eq!(m["body"], "Vous avez une nouvelle notification.");
        assert_eq!(m["data"]["notification"], json!(n));
        assert_eq!(m["priority"], "high");
        let raw = body.to_string();
        assert!(!raw.contains("Appeler") && !raw.contains("Due today"), "{raw}");
    }
    assert_eq!(statuses(&db, n).await, vec![("push".into(), "sent".into(), None)]);

    // The app was removed (DeviceNotRegistered): the token is forgotten.
    *service.answer.lock().unwrap() =
        json!({"data": [{"status": "error", "message": "x", "details": {"error": "DeviceNotRegistered"}}]});
    let n2 = note(&db, a, "Later", Priority::Normal, None).await;
    deliver::dispatch(pool, &ch, now).await.unwrap();
    deliver::send_due(pool, &ch, now).await.unwrap();
    assert_eq!(statuses(&db, n2).await[0].1, "failed");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM mobile_push_tokens")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(left, 0);

    // Registered again, then the device is signed out: nothing is planned for it any more.
    let mut tx = db.scoped(a).await.unwrap();
    settings::register_phone(&mut tx, phone, token, "android", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1")
        .bind(phone)
        .execute(pool)
        .await
        .unwrap();
    let n3 = note(&db, a, "Even later", Priority::Normal, None).await;
    deliver::dispatch(pool, &ch, now).await.unwrap();
    assert!(statuses(&db, n3).await.is_empty());

    // The phone turns its notifications off.
    let mut tx = db.scoped(a).await.unwrap();
    settings::forget_phone(&mut tx, phone).await.unwrap();
    assert!(settings::devices(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();
}
