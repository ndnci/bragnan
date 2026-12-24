#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a computer shows as notifications (ADR-0143): what is new, as the person's push settings say.

use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify::desktop::{News, news};
use bragnan_notify::settings::{self, KindChannels, Settings};
use bragnan_notify::{self as notify, New, Priority};
use serde_json::json;
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Noon in Paris.
const NOON: OffsetDateTime = datetime!(2027-07-02 10:00 UTC);

async fn user(db: &Db) -> Scope {
    let (tenant, id) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone)
         VALUES ($1, $2, $3, 'A', 'en', 'Europe/Paris')",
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

async fn note(db: &Db, scope: Scope, kind: &str, priority: Priority, at: OffsetDateTime) -> Uuid {
    let mut tx = db.scoped(scope).await.unwrap();
    let id = notify::notify(
        &mut tx,
        New {
            user_id: scope.user_id,
            kind,
            title: kind.to_owned(),
            body: Some("text".to_owned()),
            subject: json!({ "kind": "task", "id": "0195a5a0-0000-7000-8000-000000000001" }),
            priority,
            group_key: None,
            dedup_key: None,
        },
    )
    .await
    .unwrap()
    .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE notifications SET created_at = $2 WHERE id = $1")
        .bind(id)
        .bind(at)
        .execute(db.system())
        .await
        .unwrap();
    id
}

async fn asked(db: &Db, scope: Scope, after: OffsetDateTime, now: OffsetDateTime) -> News {
    let mut tx = db.scoped(scope).await.unwrap();
    news(&mut tx, after, now).await.unwrap()
}

async fn save(db: &Db, scope: Scope, s: Settings) {
    let mut tx = db.scoped(scope).await.unwrap();
    settings::put(&mut tx, &s).await.unwrap();
    tx.commit().await.unwrap();
}

fn ids(news: &News) -> Vec<Uuid> {
    news.items.iter().map(|i| i.id).collect()
}

#[tokio::test]
async fn a_computer_shows_what_is_new_once_and_only_to_its_person() {
    let db = fresh_db().await;
    let (ada, bob) = (user(&db).await, user(&db).await);
    let minute = Duration::minutes(1);
    let old = note(&db, ada, "task.assigned", Priority::Normal, NOON - minute).await;
    let new = note(&db, ada, "task.assigned", Priority::Normal, NOON + minute).await;
    note(&db, ada, "automation.result", Priority::Low, NOON + minute).await;
    note(&db, bob, "task.assigned", Priority::Normal, NOON + minute).await;

    let got = asked(&db, ada, NOON, NOON + 2 * minute).await;
    assert_eq!(ids(&got), [new]);
    assert_eq!(got.items[0].path, "/tasks/0195a5a0-0000-7000-8000-000000000001");
    assert_eq!((got.unread, got.next), (3, NOON + 2 * minute));
    assert!(
        asked(&db, ada, got.next, NOON + 3 * minute)
            .await
            .items
            .is_empty()
    );

    // Read meanwhile, on another device: not shown.
    let mut tx = db.scoped(ada).await.unwrap();
    notify::mark_read(&mut tx, Some(&[new])).await.unwrap();
    tx.commit().await.unwrap();
    assert!(asked(&db, ada, NOON, NOON + 2 * minute).await.items.is_empty());

    // A computer that was off for days does not show them all.
    let got = asked(&db, ada, NOON - Duration::days(30), NOON + Duration::days(1)).await;
    assert!(got.items.is_empty());
    let got = asked(&db, ada, NOON - Duration::days(30), NOON).await;
    assert_eq!(ids(&got), [old]);
}

#[tokio::test]
async fn the_persons_push_settings_decide() {
    let db = fresh_db().await;
    let ada = user(&db).await;
    let minute = Duration::minutes(1);
    let due = note(&db, ada, "task.assigned", Priority::Normal, NOON + minute).await;
    let other = note(&db, ada, "task.reminder", Priority::Normal, NOON + minute).await;

    let only_due = Settings {
        kinds: [(
            "task.reminder".to_owned(),
            KindChannels {
                push: Some(false),
                ..KindChannels::default()
            },
        )]
        .into(),
        ..Settings::default()
    };
    save(&db, ada, only_due).await;
    assert_eq!(ids(&asked(&db, ada, NOON, NOON + 2 * minute).await), [due]);

    save(
        &db,
        ada,
        Settings {
            push_enabled: false,
            ..Settings::default()
        },
    )
    .await;
    assert!(asked(&db, ada, NOON, NOON + 2 * minute).await.items.is_empty());

    // From noon to 13:00 in Paris, only what is urgent; the others at the end, though asked meanwhile.
    save(
        &db,
        ada,
        Settings {
            quiet_start: Some(12 * 60),
            quiet_end: Some(13 * 60),
            ..Settings::default()
        },
    )
    .await;
    let urgent = note(&db, ada, "automation.approval", Priority::High, NOON + 2 * minute).await;
    let quiet = asked(&db, ada, NOON, NOON + 3 * minute).await;
    assert_eq!(ids(&quiet), [urgent]);
    assert!(quiet.next < NOON + minute);
    let after = asked(&db, ada, quiet.next, NOON + 61 * minute).await;
    let shown = ids(&after);
    assert!(shown.contains(&due) && shown.contains(&other), "{shown:?}");
    assert_eq!(after.next, NOON + 61 * minute);
}
