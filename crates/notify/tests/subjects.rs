#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Subjects (ADR-0068) against a real database: every notification is filed under its subject,
//! each person sees only their own, silent subjects stay in the inbox, digest subjects send one
//! message a day (once, after quiet hours), Telegram gets one topic per subject or the subject's
//! name in bold, and WhatsApp gets one message for several of the same subject.

use std::sync::Arc;

use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify::deliver::{self, Channels};
use bragnan_notify::settings::{self, Settings};
use bragnan_notify::subjects::{self, Delivery};
use bragnan_notify::{self as notify, New, Priority};
use bragnan_vault::{Envelope, Keyring};
use serde_json::{Value, json};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

async fn user(db: &Db) -> Scope {
    let (tenant, id) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone) VALUES ($1, $2, $3, 'A', 'en', 'Europe/Paris')",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("{id}@example.test"))
    .execute(db.system())
    .await
    .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: id,
    }
}

/// An automation of `scope`, by name.
async fn automation(db: &Db, scope: Scope, name: &str, purpose: &str) -> Uuid {
    let ws = Uuid::now_v7();
    sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name) VALUES ($1, $2, 'personal', 'Me')")
        .bind(ws)
        .bind(scope.tenant_id)
        .execute(db.system())
        .await
        .unwrap();
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO automations (id, tenant_id, workspace_id, user_id, name, trigger, action, purpose)
         VALUES ($1, $2, $3, $4, $5, 'manual', 'notify', $6)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(ws)
    .bind(scope.user_id)
    .bind(name)
    .bind(purpose)
    .execute(db.system())
    .await
    .unwrap();
    id
}

async fn send(db: &Db, scope: Scope, kind: &str, about: Value, title: &str, at: OffsetDateTime) -> Uuid {
    let id = notify::notify_system(
        db.system(),
        New {
            user_id: scope.user_id,
            kind,
            title: title.into(),
            body: Some("Details".into()),
            subject: about,
            priority: Priority::Normal,
            group_key: None,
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

async fn subject_of(db: &Db, n: Uuid) -> (Uuid, String) {
    sqlx::query_as(
        "SELECT s.id, s.key FROM notifications n JOIN subjects s ON s.id = n.subject_id WHERE n.id = $1",
    )
    .bind(n)
    .fetch_one(db.system())
    .await
    .unwrap()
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

type Calls = bragnan_channels::testing::Calls;

/// The stand-in for the chat apps' APIs, its bot with topics or not.
async fn chats(topics: bool) -> (bragnan_channels::Clients, Calls) {
    let fake = bragnan_channels::testing::FakeChats::start()
        .await
        .with_topics(topics);
    (fake.clients(), fake.recorded())
}

fn channels(chats: bragnan_channels::Clients) -> Channels {
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [9u8; 32])));
    Channels::new(
        None,
        env,
        "https://b.example".into(),
        "mailto:ops@example.test".into(),
    )
    .with_chats(chats)
}

async fn link_chat(db: &Db, scope: Scope, channel: &str, external_id: &str) {
    sqlx::query(
        "INSERT INTO chat_links (id, tenant_id, user_id, channel, external_id, display_name, last_inbound_at)
         VALUES ($1, $2, $3, $4, $5, 'A', now())",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(channel)
    .bind(external_id)
    .execute(db.system())
    .await
    .unwrap();
}

async fn set(db: &Db, scope: Scope, subject: Uuid, delivery: Delivery, hour: Option<i16>) {
    let mut tx = db.scoped(scope).await.unwrap();
    subjects::set_delivery(&mut tx, subject, delivery, hour)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn notifications_are_filed_by_subject_and_each_person_sees_their_own() {
    let db = fresh_db().await;
    let (ada, bob) = (user(&db).await, user(&db).await);
    let jobs = automation(&db, ada, "Job applications", "automation").await;
    let bank = automation(&db, ada, "Call the bank", "reminder").await;
    let now = OffsetDateTime::now_utc();
    let about = |id: Uuid| json!({"kind": "automation", "id": id});
    let a1 = send(&db, ada, "automation.notice", about(jobs), "Applied at Acme", now).await;
    let a2 = send(
        &db,
        ada,
        "automation.result",
        about(jobs),
        "Applied at Orchard",
        now,
    )
    .await;
    let r = send(&db, ada, "reminder.due", about(bank), "Call the bank", now).await;
    let f = send(&db, ada, "automation.failed", about(bank), "Call the bank", now).await;
    let p = send(
        &db,
        ada,
        "automation.approval",
        about(jobs),
        "A program waits",
        now,
    )
    .await;
    let t = send(
        &db,
        ada,
        "task.assigned",
        json!({"kind": "task"}),
        "Pay rent",
        now,
    )
    .await;
    let b = send(
        &db,
        bob,
        "task.assigned",
        json!({"kind": "task"}),
        "Bob's task",
        now,
    )
    .await;

    let (jobs_subject, key) = subject_of(&db, a1).await;
    assert_eq!(key, format!("automation:{jobs}"));
    assert_eq!(subject_of(&db, a2).await.0, jobs_subject);
    // A reminder's messages, its failures included, are filed under Reminders.
    assert_eq!(subject_of(&db, r).await.1, "reminders");
    assert_eq!(subject_of(&db, f).await.1, "reminders");
    assert_eq!(subject_of(&db, p).await.1, "approvals");
    assert_eq!(subject_of(&db, t).await.1, "tasks");
    let (bob_tasks, _) = subject_of(&db, b).await;
    assert_ne!(bob_tasks, subject_of(&db, t).await.0);

    let mut tx = db.scoped(ada).await.unwrap();
    let list = subjects::list(&mut tx).await.unwrap();
    let jobs_row = list.iter().find(|s| s.id == jobs_subject).unwrap();
    assert_eq!(jobs_row.name.as_deref(), Some("Job applications"));
    assert_eq!(jobs_row.automation_id, Some(jobs));
    assert_eq!((jobs_row.unread, jobs_row.total), (2, 2));
    assert_eq!(list.len(), 4);
    assert!(list.iter().all(|s| s.id != bob_tasks));
    // Filtering the inbox by subject.
    let inbox = notify::list(
        &mut tx,
        &notify::InboxFilter {
            subject_id: Some(jobs_subject),
            limit: 50,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(inbox.len(), 2);
    assert!(inbox.iter().all(|n| n.subject_id == Some(jobs_subject)));
    assert_eq!(subjects::mark_read(&mut tx, jobs_subject).await.unwrap(), 2);
    assert_eq!(subjects::get(&mut tx, jobs_subject).await.unwrap().unread, 0);
    // Someone else's subject is not found, to read, change or mark.
    let err = subjects::get(&mut tx, bob_tasks).await.unwrap_err();
    assert_eq!(err.kind, bragnan_core::error::ErrorKind::NotFound);
    assert!(
        subjects::set_delivery(&mut tx, bob_tasks, Delivery::Silent, None)
            .await
            .is_err()
    );
    assert!(subjects::mark_read(&mut tx, bob_tasks).await.is_err());
    let invalid = subjects::set_delivery(&mut tx, jobs_subject, Delivery::Digest, Some(24))
        .await
        .unwrap_err();
    assert_eq!(invalid.fields[0].code, "invalid");
    tx.commit().await.unwrap();
    let bob_unread: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT read_at FROM notifications WHERE id = $1")
            .bind(b)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(bob_unread, None);
}

#[tokio::test]
async fn silent_subjects_stay_in_the_inbox_and_digests_go_once_a_day() {
    let db = fresh_db().await;
    let pool = db.system();
    let (clients, calls) = chats(false).await;
    let ch = channels(clients);
    let a = user(&db).await;
    link_chat(&db, a, "whatsapp", "33612345678").await;
    let stock = automation(&db, a, "PS5 in stock", "alert").await;
    let jobs = automation(&db, a, "Job applications", "automation").await;
    let about = |id: Uuid| json!({"kind": "automation", "id": id});
    // Friday 2027-07-02, 10:00 in Paris.
    let morning = datetime!(2027-07-02 08:00 UTC);

    // Silent: kept in the inbox, nothing sent.
    let first = send(&db, a, "automation.notice", about(stock), "Not yet", morning).await;
    let (stock_subject, _) = subject_of(&db, first).await;
    deliver::dispatch(pool, &ch, morning).await.unwrap();
    deliver::send_due(pool, &ch, morning).await.unwrap();
    assert_eq!(calls.lock().unwrap().len(), 1, "the first message goes at once");
    set(&db, a, stock_subject, Delivery::Silent, None).await;
    let quiet = send(&db, a, "automation.notice", about(stock), "Still not", morning).await;
    deliver::dispatch(pool, &ch, morning).await.unwrap();
    deliver::send_due(pool, &ch, morning).await.unwrap();
    assert!(statuses(&db, quiet).await.is_empty());
    assert_eq!(calls.lock().unwrap().len(), 1);

    // Digest at 18:00: set aside (what was not sent yet too), then one message for all of them.
    let j1 = send(
        &db,
        a,
        "automation.result",
        about(jobs),
        "Applied at Acme",
        morning,
    )
    .await;
    let (jobs_subject, _) = subject_of(&db, j1).await;
    set(&db, a, jobs_subject, Delivery::Digest, Some(18)).await;
    let j2 = send(
        &db,
        a,
        "automation.result",
        about(jobs),
        "Applied at Orchard",
        morning + Duration::seconds(1),
    )
    .await;
    let j3 = send(
        &db,
        a,
        "automation.result",
        about(jobs),
        "Applied at Harbor",
        morning + Duration::seconds(2),
    )
    .await;
    deliver::dispatch(pool, &ch, morning).await.unwrap();
    deliver::send_due(pool, &ch, morning).await.unwrap();
    assert_eq!(
        statuses(&db, j2).await,
        vec![("chat".into(), "digest".into(), None)]
    );
    // Read in the app before the digest: left out of it.
    sqlx::query("UPDATE notifications SET read_at = now() WHERE id = $1")
        .bind(j3)
        .execute(pool)
        .await
        .unwrap();
    // Before the hour nothing goes.
    assert_eq!(
        deliver::send_subject_digests(pool, &ch, morning).await.unwrap(),
        0
    );
    // Quiet hours from 17:00 to 19:00: the 18:00 digest waits for 19:00.
    let mut tx = db.scoped(a).await.unwrap();
    settings::put(
        &mut tx,
        &Settings {
            quiet_start: Some(17 * 60),
            quiet_end: Some(19 * 60),
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let six = datetime!(2027-07-02 16:05 UTC);
    assert_eq!(deliver::send_subject_digests(pool, &ch, six).await.unwrap(), 0);
    let seven = datetime!(2027-07-02 17:05 UTC);
    assert_eq!(deliver::send_subject_digests(pool, &ch, seven).await.unwrap(), 1);
    {
        let c = calls.lock().unwrap();
        assert_eq!(c.len(), 2);
        let body = c[1].1["text"]["body"].as_str().unwrap();
        assert_eq!(
            body,
            format!(
                "*Job applications*\n• Applied at Acme — Details\n• Applied at Orchard — Details\n\nhttps://b.example/inbox/{jobs_subject}"
            )
        );
    }
    assert_eq!(
        statuses(&db, j2).await,
        vec![("chat".into(), "sent".into(), None)]
    );
    assert_eq!(
        statuses(&db, j3).await,
        vec![("chat".into(), "skipped".into(), Some("read".into()))]
    );
    // A second pass (another worker, a retried job) sends nothing more.
    assert_eq!(deliver::send_subject_digests(pool, &ch, seven).await.unwrap(), 0);
    // A message after the hour waits for tomorrow's digest.
    let late = send(
        &db,
        a,
        "automation.result",
        about(jobs),
        "Applied at Meadow",
        seven,
    )
    .await;
    deliver::dispatch(pool, &ch, seven).await.unwrap();
    assert_eq!(deliver::send_subject_digests(pool, &ch, seven).await.unwrap(), 0);
    assert_eq!(
        statuses(&db, late).await,
        vec![("chat".into(), "digest".into(), None)]
    );
    // Back to "at once": what waited goes now.
    set(&db, a, jobs_subject, Delivery::Immediate, None).await;
    deliver::send_subject_digests(pool, &ch, seven).await.unwrap();
    assert_eq!(deliver::send_due(pool, &ch, seven).await.unwrap().sent, 1);
    assert_eq!(calls.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn telegram_gets_a_topic_per_subject_and_whatsapp_one_message_per_subject() {
    let db = fresh_db().await;
    let pool = db.system();
    let (clients, calls) = chats(true).await;
    let ch = channels(clients);
    let a = user(&db).await;
    link_chat(&db, a, "telegram", "777").await;
    link_chat(&db, a, "whatsapp", "33612345678").await;
    let jobs = automation(&db, a, "Job applications", "automation").await;
    let about = json!({"kind": "automation", "id": jobs});
    let now = datetime!(2027-07-02 08:00 UTC);
    send(&db, a, "automation.result", about.clone(), "Applied at Acme", now).await;
    send(
        &db,
        a,
        "automation.result",
        about.clone(),
        "Applied at Orchard",
        now + Duration::seconds(1),
    )
    .await;
    deliver::dispatch(pool, &ch, now).await.unwrap();
    assert_eq!(deliver::send_due(pool, &ch, now).await.unwrap().sent, 2);
    {
        let c = calls.lock().unwrap();
        let topics: Vec<&Value> = c
            .iter()
            .filter(|(m, _)| m == "createForumTopic")
            .map(|(_, b)| b)
            .collect();
        assert_eq!(topics.len(), 1, "one topic for the subject");
        assert_eq!(topics[0]["name"], "Job applications");
        assert_eq!(topics[0]["chat_id"], "777");
        let tg: Vec<&Value> = c
            .iter()
            .filter(|(m, _)| m == "sendMessage")
            .map(|(_, b)| b)
            .collect();
        assert_eq!(tg.len(), 2, "one Telegram message each");
        assert!(tg.iter().all(|b| b["message_thread_id"] == 55));
        assert!(tg.iter().all(|b| b.get("entities").is_none()));
        let wa: Vec<&Value> = c
            .iter()
            .filter(|(m, _)| m == "messages")
            .map(|(_, b)| b)
            .collect();
        assert_eq!(wa.len(), 1, "one WhatsApp message for both");
        let body = wa[0]["text"]["body"].as_str().unwrap();
        assert!(
            body.starts_with(
                "*Job applications*\n• Applied at Acme — Details\n• Applied at Orchard — Details\n"
            ),
            "{body}"
        );
    }
    // The next message reuses the topic.
    send(&db, a, "automation.result", about, "Applied at Harbor", now).await;
    deliver::dispatch(pool, &ch, now).await.unwrap();
    deliver::send_due(pool, &ch, now).await.unwrap();
    let c = calls.lock().unwrap();
    assert_eq!(c.iter().filter(|(m, _)| m == "createForumTopic").count(), 1);
    assert_eq!(c.iter().filter(|(m, _)| m == "sendMessage").count(), 3);
}

#[tokio::test]
async fn what_the_assistant_wrote_keeps_its_marks_in_a_chat_and_has_none_elsewhere() {
    let db = fresh_db().await;
    let pool = db.system();
    let (clients, calls) = chats(true).await;
    let ch = channels(clients);
    let a = user(&db).await;
    link_chat(&db, a, "telegram", "777").await;
    let watch = automation(&db, a, "Morning watch", "automation").await;
    let about = json!({"kind": "automation", "id": watch});
    let now = datetime!(2027-07-02 08:00 UTC);
    let result = send(&db, a, "automation.result", about.clone(), "Morning watch", now).await;
    let failed = send(&db, a, "app.notification", json!({"kind": "app"}), "An app", now).await;
    for n in [result, failed] {
        sqlx::query("UPDATE notifications SET body = $2 WHERE id = $1")
            .bind(n)
            .bind("## Today\n\n- **Two** posts")
            .execute(pool)
            .await
            .unwrap();
    }
    deliver::dispatch(pool, &ch, now).await.unwrap();
    deliver::send_due(pool, &ch, now).await.unwrap();
    {
        let c = calls.lock().unwrap();
        let sent: Vec<&Value> = c
            .iter()
            .filter(|(m, _)| m == "sendMessage")
            .map(|(_, b)| b)
            .collect();
        assert_eq!(sent.len(), 2);
        let of = |start: &str| {
            sent.iter()
                .find(|b| b["text"].as_str().unwrap().starts_with(start))
                .unwrap_or_else(|| panic!("{start}: {sent:?}"))
        };
        // Not its name again: the topic has it.
        let watch = of("Today\n");
        let text = watch["text"].as_str().unwrap();
        assert!(text.contains("• Two posts") && !text.contains("**"), "{text}");
        assert!(watch["entities"].as_array().is_some_and(|e| !e.is_empty()));
        // The words of an app stay as they are.
        assert!(of("An app\n").get("entities").is_none());
        assert!(
            of("An app\n")["text"]
                .as_str()
                .unwrap()
                .contains("- **Two** posts")
        );
    }
    // The inbox: which texts are Markdown, and a preview without marks.
    let mut tx = db.scoped(a).await.unwrap();
    let all = notify::list(
        &mut tx,
        &notify::InboxFilter {
            limit: 10,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(all.iter().all(|n| n.markdown == (n.kind == "automation.result")));
    let (subject, _) = subject_of(&db, result).await;
    let seen = notify::subjects::get(&mut tx, subject).await.unwrap();
    assert_eq!(seen.last_body.as_deref(), Some("Today\n\n• Two posts"));
}
