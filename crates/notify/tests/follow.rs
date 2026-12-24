#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Notifications read by themselves, against a real database: what was opened, decided by the person or
//! by another administrator, or installed; never what still waits, never someone else's, and nothing at
//! all for who turned it off.

use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify::settings::{self, Settings};
use bragnan_notify::{self as notify, New, Priority, follow};
use serde_json::{Value, json};
use uuid::Uuid;

async fn user(db: &Db, tenant: Uuid) -> Scope {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale) VALUES ($1, $2, $3, 'A', 'en')",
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

async fn tell(db: &Db, scope: Scope, kind: &str, subject: Value, key: &str) {
    let new = New {
        user_id: scope.user_id,
        kind,
        title: "Something".into(),
        body: None,
        subject,
        priority: Priority::Normal,
        group_key: None,
        dedup_key: Some(key.into()),
    };
    notify::notify_system(db.system(), new).await.unwrap().unwrap();
}

/// The keys of what is still unread, in order.
async fn unread(db: &Db, scope: Scope) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT dedup_key FROM notifications WHERE user_id = $1 AND read_at IS NULL ORDER BY dedup_key",
    )
    .bind(scope.user_id)
    .fetch_all(db.system())
    .await
    .unwrap()
}

async fn open(db: &Db, scope: Scope, kind: &str, id: Option<&str>) -> u64 {
    let mut tx = db.scoped(scope).await.unwrap();
    let n = follow::opened(&mut tx, kind, id).await.unwrap();
    tx.commit().await.unwrap();
    n
}

#[tokio::test]
async fn what_was_opened_is_read_and_what_waits_is_not() {
    let db = fresh_db().await;
    let ada = user(&db, Uuid::now_v7()).await;
    let bob = user(&db, ada.tenant_id).await;
    let id = Uuid::now_v7().to_string();
    let about = json!({ "kind": "automation", "id": id });
    for who in [ada, bob] {
        tell(&db, who, "automation.failed", about.clone(), "failed").await;
        tell(&db, who, "automation.approval", about.clone(), "approval").await;
    }
    let other = json!({ "kind": "automation", "id": Uuid::now_v7() });
    tell(&db, ada, "automation.failed", other, "other").await;
    tell(&db, ada, "instance.strain", json!({ "kind": "health" }), "strain").await;
    let page = "https://github.com/a/b/pull/1";
    let pull = json!({ "kind": "github", "url": page });
    tell(&db, ada, "github.mentioned", pull, "pull").await;

    assert_eq!(open(&db, ada, "automation", Some(&id)).await, 1);
    assert_eq!(unread(&db, ada).await, ["approval", "other", "pull", "strain"]);
    assert_eq!(unread(&db, bob).await, ["approval", "failed"]);
    assert_eq!(open(&db, ada, "health", None).await, 1);
    assert_eq!(open(&db, ada, "github", Some(page)).await, 1);
    assert_eq!(unread(&db, ada).await, ["approval", "other"]);
    // Once is enough.
    assert_eq!(open(&db, ada, "automation", Some(&id)).await, 0);
}

/// Bragnan proposes to stop a kind of message that is never opened: one seen on its own screen is not.
#[tokio::test]
async fn what_is_seen_on_its_screen_is_not_ignored() {
    let db = fresh_db().await;
    let ada = user(&db, Uuid::now_v7()).await;
    for kind in ["automation.failed", "skill.learned"] {
        sqlx::query(
            "INSERT INTO notification_habits (user_id, tenant_id, kind, ignored) VALUES ($1, $2, $3, 4)",
        )
        .bind(ada.user_id)
        .bind(ada.tenant_id)
        .bind(kind)
        .execute(db.system())
        .await
        .unwrap();
    }
    let id = Uuid::now_v7().to_string();
    tell(
        &db,
        ada,
        "automation.failed",
        json!({ "kind": "automation", "id": id }),
        "failed",
    )
    .await;
    assert_eq!(open(&db, ada, "automation", Some(&id)).await, 1);
    let ignored: Vec<i32> =
        sqlx::query_scalar("SELECT ignored FROM notification_habits WHERE user_id = $1 ORDER BY kind")
            .bind(ada.user_id)
            .fetch_all(db.system())
            .await
            .unwrap();
    assert_eq!(ignored, [0, 4]);
}

#[tokio::test]
async fn a_decision_settles_it_for_everyone_who_was_asked() {
    let db = fresh_db().await;
    let ada = user(&db, Uuid::now_v7()).await;
    let bob = user(&db, ada.tenant_id).await;
    let (app, request) = (json!({ "kind": "app", "id": "com.example.a" }), Uuid::now_v7());
    let key = format!("apps.request:{request}");
    for who in [ada, bob] {
        tell(&db, who, "apps.request", app.clone(), &key).await;
        tell(&db, who, "apps.request", app.clone(), "apps.request:another").await;
    }
    follow::settled_for_everyone(db.system(), &[key]).await.unwrap();
    for who in [ada, bob] {
        assert_eq!(unread(&db, who).await, ["apps.request:another"]);
    }
    // By its key or by what comes before its last part, and by what it is about.
    let v = Uuid::now_v7();
    let script = json!({ "kind": "automation", "id": v });
    tell(&db, ada, "automation.approval", script, "automation.approval:1").await;
    tell(
        &db,
        ada,
        "run.limit",
        json!({ "kind": "run", "id": v }),
        "run.limit:x:1",
    )
    .await;
    tell(
        &db,
        ada,
        "run.limit",
        json!({ "kind": "run", "id": v }),
        "run.limit:xy",
    )
    .await;
    let mut tx = db.scoped(ada).await.unwrap();
    follow::settled_about(&mut tx, "automation.approval", v)
        .await
        .unwrap();
    follow::settled(&mut tx, "run.limit:x").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(unread(&db, ada).await, ["apps.request:another", "run.limit:xy"]);
}

#[tokio::test]
async fn an_installed_version_is_no_news() {
    let db = fresh_db().await;
    let ada = user(&db, Uuid::now_v7()).await;
    for v in ["0.9.1", "0.10.0", "0.11.0"] {
        let about = json!({ "kind": "settings", "id": "updates", "version": v });
        tell(&db, ada, "instance.update", about, v).await;
    }
    // Installed by itself: no version in what it is about.
    let updates = json!({ "kind": "settings", "id": "updates" });
    tell(&db, ada, "instance.update", updates, "by itself").await;
    follow::installed(db.system(), "0.10.0").await.unwrap();
    assert_eq!(unread(&db, ada).await, ["0.11.0", "by itself"]);
    follow::installed(db.system(), "0.12.0-dev").await.unwrap();
    assert_eq!(unread(&db, ada).await, ["0.11.0", "by itself"]);
}

#[tokio::test]
async fn who_turned_it_off_reads_them_alone() {
    let db = fresh_db().await;
    let ada = user(&db, Uuid::now_v7()).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let off = Settings {
        follow: false,
        ..Settings::default()
    };
    assert!(!settings::put(&mut tx, &off).await.unwrap().follow);
    tx.commit().await.unwrap();
    let id = Uuid::now_v7();
    tell(
        &db,
        ada,
        "task.reminder",
        json!({ "kind": "task", "id": id }),
        "k:1",
    )
    .await;
    assert_eq!(open(&db, ada, "task", Some(&id.to_string())).await, 0);
    follow::settled_for_everyone(db.system(), &["k:1".into()])
        .await
        .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    follow::settled(&mut tx, "k").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(unread(&db, ada).await, ["k:1"]);
}
