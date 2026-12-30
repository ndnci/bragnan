#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What waits for a decision is said again, against a real database, with the clock run by hand (ADR-0224): how
//! many times, that it ends, and everything that stops it.

use std::sync::{Arc, Mutex};

use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify::deliver::{self, Channels};
use bragnan_notify::email::{Email, Mailer, SendError, SendFuture};
use bragnan_notify::settings::{self, Settings};
use bragnan_notify::subjects::{self, Delivery};
use bragnan_notify::{self as notify, New, Priority, follow, reminders};
use bragnan_vault::{Envelope, Keyring};
use serde_json::json;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[derive(Default)]
struct Recorder {
    sent: Mutex<Vec<Email>>,
    /// Refuses everything, and still counts what was tried.
    broken: bool,
}

impl Mailer for Recorder {
    fn send<'a>(&'a self, email: &'a Email) -> SendFuture<'a> {
        Box::pin(async move {
            self.sent.lock().unwrap().push(email.clone());
            if self.broken {
                return Err(SendError::Retry("unreachable"));
            }
            Ok(())
        })
    }
}

const NOON: OffsetDateTime = datetime!(2027-07-01 10:00 UTC);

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

fn by_email() -> Settings {
    Settings {
        email_enabled: true,
        ..Settings::default()
    }
}

async fn save(db: &Db, scope: Scope, s: Settings) {
    let mut tx = db.scoped(scope).await.unwrap();
    settings::put(&mut tx, &s).await.unwrap();
    tx.commit().await.unwrap();
}

/// Someone told at `at` about something, with the key that settles it.
async fn tell(db: &Db, scope: Scope, kind: &str, title: &str, key: &str, at: OffsetDateTime) -> Uuid {
    let id = notify::notify_system(
        db.system(),
        New {
            user_id: scope.user_id,
            kind,
            title: title.into(),
            body: Some("It would send an email.".into()),
            subject: json!({}),
            priority: Priority::High,
            group_key: None,
            dedup_key: Some(key.into()),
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

fn channels(mailer: &Arc<Recorder>) -> Channels {
    let env = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    Channels::new(
        Some(mailer.clone()),
        env,
        "https://b.example".into(),
        "mailto:a@b.example".into(),
    )
}

/// Every reminder of the ten days after `from`, as the worker would send them, in hours after it.
async fn ten_days(db: &Db, ch: &Channels, mailer: &Recorder, from: OffsetDateTime) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    for step in 0..(10 * 24 * 4) {
        let now = from + Duration::minutes(15 * step);
        let before = mailer.sent.lock().unwrap().len();
        deliver::remind(db.system(), ch, now).await.unwrap();
        for e in &mailer.sent.lock().unwrap()[before..] {
            out.push(((now - from).whole_hours(), e.subject.clone()));
        }
    }
    out
}

fn hours(said: &[(i64, String)]) -> Vec<i64> {
    said.iter().map(|(h, _)| *h).collect()
}

#[tokio::test]
async fn it_is_said_again_four_times_then_never() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    save(&db, ada, by_email()).await;
    let mailer = Arc::new(Recorder::default());
    let ch = channels(&mailer);
    let id = tell(
        &db,
        ada,
        "approval.requested",
        "Your approval is needed",
        "approval:1",
        NOON,
    )
    .await;
    // A result waits for nobody.
    tell(&db, ada, "automation.result", "The report", "result:1", NOON).await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();

    let said = ten_days(&db, &ch, &mailer, NOON).await;
    assert_eq!(hours(&said), [1, 4, 24, 72]);
    assert!(
        said.iter()
            .all(|(_, t)| t == "Still waiting: Your approval is needed")
    );
    {
        let sent = mailer.sent.lock().unwrap();
        assert!(sent[0].text.starts_with("It would send an email.\n\n"));
        assert!(!sent[2].text.contains("last reminder"));
        assert!(sent[3].text.contains("This is the last reminder about it."));
    }

    let mut tx = db.scoped(ada).await.unwrap();
    let items = notify::list(
        &mut tx,
        &notify::InboxFilter {
            limit: 10,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(items.len(), 2, "nothing is added to the inbox");
    let asked = items.iter().find(|n| n.id == id).unwrap();
    assert_eq!((asked.reminders, asked.next_reminder_at), (4, None));
}

/// A mail server that never answers: the tries are those of the reminders, and they end.
#[tokio::test]
async fn a_channel_that_always_fails_is_not_tried_more() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    save(&db, ada, by_email()).await;
    let mailer = Arc::new(Recorder {
        broken: true,
        ..Recorder::default()
    });
    let ch = channels(&mailer);
    tell(
        &db,
        ada,
        "run.limit",
        "A request reached its limit",
        "limit:1",
        NOON,
    )
    .await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    assert_eq!(hours(&ten_days(&db, &ch, &mailer, NOON).await), [1, 4, 24, 72]);
}

#[tokio::test]
async fn only_an_answer_ends_it() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    // They read their notifications themselves: an answer ends the reminders all the same.
    save(
        &db,
        ada,
        Settings {
            follow: false,
            ..by_email()
        },
    )
    .await;
    let mailer = Arc::new(Recorder::default());
    let ch = channels(&mailer);
    let id = tell(&db, ada, "approval.requested", "One", "approval:1", NOON).await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    notify::mark_read(&mut tx, Some(&[id])).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        deliver::remind(db.system(), &ch, NOON + Duration::hours(1))
            .await
            .unwrap(),
        1
    );

    let mut tx = db.scoped(ada).await.unwrap();
    follow::settled(&mut tx, "approval:1").await.unwrap();
    tx.commit().await.unwrap();
    assert!(
        ten_days(&db, &ch, &mailer, NOON + Duration::hours(2))
            .await
            .is_empty()
    );
    // Decided, it cannot be asked for again.
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(reminders::set(&mut tx, id, true).await.is_err());
    drop(tx);

    // Answered before the worker told them: nothing is planned.
    tell(&db, ada, "approval.requested", "Two", "approval:2", NOON).await;
    let mut tx = db.scoped(ada).await.unwrap();
    follow::settled(&mut tx, "approval:2").await.unwrap();
    tx.commit().await.unwrap();
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    assert!(ten_days(&db, &ch, &mailer, NOON).await.is_empty());
}

#[tokio::test]
async fn several_that_wait_make_one_message_after_quiet_hours() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    save(
        &db,
        ada,
        Settings {
            quiet_start: Some(22 * 60),
            quiet_end: Some(7 * 60),
            ..by_email()
        },
    )
    .await;
    let mailer = Arc::new(Recorder::default());
    let ch = channels(&mailer);
    // 21:30 and 21:50 in Paris: the first reminder of both falls in quiet hours.
    let evening = datetime!(2027-07-01 19:30 UTC);
    tell(&db, ada, "approval.requested", "One", "approval:1", evening).await;
    tell(
        &db,
        ada,
        "run.limit",
        "Two",
        "limit:1",
        evening + Duration::minutes(20),
    )
    .await;
    deliver::dispatch(db.system(), &ch, evening + Duration::minutes(20))
        .await
        .unwrap();
    let night = datetime!(2027-07-02 01:00 UTC);
    assert_eq!(deliver::remind(db.system(), &ch, night).await.unwrap(), 0);
    let morning = datetime!(2027-07-02 05:00 UTC);
    assert_eq!(deliver::remind(db.system(), &ch, morning).await.unwrap(), 1);
    {
        let sent = mailer.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].subject, "2 things wait for you");
        assert!(sent[0].text.contains("• One") && sent[0].text.contains("• Two"));
        assert!(sent[0].text.contains("https://b.example/inbox"));
    }
    // The second one was due during the night too: it does not follow the first at once.
    assert_eq!(
        deliver::remind(db.system(), &ch, morning + Duration::minutes(45))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        deliver::remind(db.system(), &ch, morning + Duration::hours(1))
            .await
            .unwrap(),
        1
    );
}

/// Two automations that ask at seven and at eight every morning made six messages by noon (ADR-0268).
#[tokio::test]
async fn what_waits_since_an_hour_apart_is_said_again_together() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    save(&db, ada, by_email()).await;
    let mailer = Arc::new(Recorder::default());
    let ch = channels(&mailer);
    let hour = Duration::hours(1);
    tell(&db, ada, "approval.requested", "One", "approval:1", NOON).await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    // Told of the second one when the first is due: nothing more is said then.
    tell(&db, ada, "approval.requested", "Two", "approval:2", NOON + hour).await;
    deliver::dispatch(db.system(), &ch, NOON + hour).await.unwrap();
    let said = ten_days(&db, &ch, &mailer, NOON).await;
    assert_eq!(hours(&said), [2, 4, 24, 72]);
    assert!(said.iter().all(|(_, t)| t == "2 things wait for you"), "{said:?}");
}

/// Something new every half hour does not keep what waits from being said again.
#[tokio::test]
async fn what_waits_is_put_off_once_at_most() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    save(&db, ada, by_email()).await;
    let mailer = Arc::new(Recorder::default());
    let ch = channels(&mailer);
    tell(&db, ada, "approval.requested", "One", "approval:0", NOON).await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    let mut first = None;
    for step in 1..=8 {
        let now = NOON + Duration::minutes(30 * step);
        let before = mailer.sent.lock().unwrap().len();
        deliver::remind(db.system(), &ch, now).await.unwrap();
        if mailer.sent.lock().unwrap().len() > before {
            first.get_or_insert(now - NOON);
        }
        let key = format!("approval:{step}");
        tell(&db, ada, "approval.requested", "Another", &key, now).await;
        deliver::dispatch(db.system(), &ch, now).await.unwrap();
    }
    assert!(first.expect("said again") <= Duration::hours(2), "{first:?}");
}

#[tokio::test]
async fn the_person_stops_one_or_all_of_them() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    save(&db, ada, by_email()).await;
    let mailer = Arc::new(Recorder::default());
    let ch = channels(&mailer);
    let one = tell(&db, ada, "approval.requested", "One", "approval:1", NOON).await;
    tell(&db, ada, "approval.requested", "Two", "approval:2", NOON).await;
    let result = tell(&db, ada, "automation.result", "A result", "result:1", NOON).await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();

    let set = async |scope: Scope, id: Uuid, on: bool| {
        let mut tx = db.scoped(scope).await.unwrap();
        let done = reminders::set(&mut tx, id, on).await;
        tx.commit().await.unwrap();
        done
    };
    set(ada, one, false).await.unwrap();
    let bob = user(&db).await;
    assert!(set(bob, one, true).await.is_err(), "somebody else's");
    assert!(set(ada, result, true).await.is_err(), "it waits for nothing");
    deliver::remind(db.system(), &ch, NOON + Duration::hours(1))
        .await
        .unwrap();
    assert_eq!(
        mailer.sent.lock().unwrap().last().unwrap().subject,
        "Still waiting: Two"
    );

    // Again, from now: the date is the database's.
    set(ada, one, true).await.unwrap();
    let planned = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE next_reminder_at IS NOT NULL")
            .fetch_one(db.system())
            .await
            .unwrap()
    };
    assert_eq!(planned().await, 2);
    // They turn them off: what was planned is forgotten.
    save(
        &db,
        ada,
        Settings {
            reminders: false,
            ..by_email()
        },
    )
    .await;
    assert_eq!(planned().await, 0);
    tell(&db, ada, "approval.requested", "Three", "approval:3", NOON).await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    assert_eq!(planned().await, 0);

    // "All read" says that they know.
    save(&db, ada, by_email()).await;
    tell(&db, ada, "approval.requested", "Four", "approval:4", NOON).await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    assert_eq!(planned().await, 1);
    let mut tx = db.scoped(ada).await.unwrap();
    notify::mark_read(&mut tx, None).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(planned().await, 0);
}

#[tokio::test]
async fn a_silent_subject_and_an_old_one_have_none() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    save(&db, ada, by_email()).await;
    let mailer = Arc::new(Recorder::default());
    let ch = channels(&mailer);
    // Told while the worker was down.
    tell(
        &db,
        ada,
        "approval.requested",
        "Old",
        "approval:0",
        NOON - Duration::days(2),
    )
    .await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let subject = subjects::list(&mut tx).await.unwrap()[0].id;
    subjects::set_delivery(&mut tx, subject, Delivery::Silent, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    tell(&db, ada, "approval.requested", "Silent", "approval:1", NOON).await;
    deliver::dispatch(db.system(), &ch, NOON).await.unwrap();
    assert!(ten_days(&db, &ch, &mailer, NOON).await.is_empty());
}
