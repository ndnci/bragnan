//! Updates that install themselves (ADR-0121), against a local release list and a manager that only
//! remembers what it was asked.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use aws_lc_rs::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use axum::{Json, Router, extract::State, http::StatusCode, routing::get, routing::post};
use base64::Engine as _;
use bragnan_core::config::{AutoMode, AutoUpdates, UpdateConfig};
use bragnan_core::redact::Secret;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_manager::{Keep, ManagerClient};
use bragnan_worker::auto_updates::{Auto, Through};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// `None`: the manager is busy with something else.
#[derive(Clone, Default)]
struct Asked {
    orders: Arc<Mutex<Vec<Value>>>,
    job: Arc<Mutex<Option<Value>>>,
    busy: Arc<Mutex<bool>>,
}

fn job(action: &Value, state: &str) -> Value {
    json!({ "id": Uuid::now_v7(), "action": action, "state": state, "step": "preparing",
            "started_at": "2027-03-10T03:00:00Z", "finished_at": null, "error": null })
}

async fn listen(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{at}")
}

async fn manager(asked: Asked) -> ManagerClient {
    let app = Router::new()
        .route(
            "/v1/jobs",
            post(|State(a): State<Asked>, Json(order): Json<Value>| async move {
                if *a.busy.lock().unwrap() {
                    return (StatusCode::CONFLICT, Json(json!({})));
                }
                let made = job(&order["action"], "running");
                a.orders.lock().unwrap().push(order);
                *a.job.lock().unwrap() = Some(made.clone());
                (StatusCode::ACCEPTED, Json(made))
            }),
        )
        .route(
            "/v1/status",
            get(|State(a): State<Asked>| async move {
                Json(
                    json!({ "components": [], "memory_bytes": 0, "memory_available_bytes": 0,
                             "disk_free_bytes": 0, "gvisor": false, "backups_encrypted": false,
                             "job": a.job.lock().unwrap().clone() }),
                )
            }),
        )
        .with_state(asked);
    ManagerClient::new(&listen(app).await, Secret::new("m".repeat(32))).unwrap()
}

/// A signed list of these versions; the ones that end with `!` need attention.
async fn list(versions: &[String]) -> UpdateConfig {
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
    let releases: Vec<Value> = versions
        .iter()
        .map(|v| {
            json!({ "version": v.trim_end_matches('!'), "date": "2027-03-09", "breaking": v.ends_with('!'),
                    "bundle": { "url": "https://example.test/b.tar.gz", "sha256": "a".repeat(64) } })
        })
        .collect();
    let body = json!({ "schema": 1, "releases": releases }).to_string();
    let signature = base64::engine::general_purpose::STANDARD.encode(key.sign(body.as_bytes()).as_ref());
    let app = Router::new()
        .route("/releases.json", get(move || async move { body }))
        .route("/releases.json.sig", get(move || async move { signature }));
    UpdateConfig {
        manifest_url: format!("{}/releases.json", listen(app).await),
        public_key: key.public_key().as_ref().try_into().unwrap(),
        channel: "stable".into(),
    }
}

/// The version of this build, moved by that much.
fn version(major: u64, minor: u64, patch: u64) -> String {
    let v: Vec<u64> = env!("CARGO_PKG_VERSION")
        .split(['.', '-', '+'])
        .take(3)
        .map(|n| n.parse().unwrap())
        .collect();
    match (major, minor) {
        (0, 0) => format!("{}.{}.{}", v[0], v[1], v[2] + patch),
        (0, _) => format!("{}.{}.{patch}", v[0], v[1] + minor),
        _ => format!("{}.{minor}.{patch}", v[0] + major),
    }
}

async fn admin(db: &Db) -> Uuid {
    let (tenant, id) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone, role_id)
         VALUES ($1, $2, 'ada@example.test', 'Ada', 'en', 'Europe/Paris', provided_role($2, 'owner'))",
    )
    .bind(id)
    .bind(tenant)
    .execute(db.system())
    .await
    .unwrap();
    id
}

async fn titles(db: &Db, user: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT title FROM notifications WHERE user_id = $1 ORDER BY created_at, id")
        .bind(user)
        .fetch_all(db.system())
        .await
        .unwrap()
}

/// An instance that existed before updates installed themselves.
async fn never_told(db: &Db) {
    sqlx::query("UPDATE update_status SET auto_told_at = NULL")
        .execute(db.system())
        .await
        .unwrap();
}

/// 3:00 in Paris, in winter.
fn three_in_paris() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_804_557_600).unwrap()
}

#[tokio::test]
async fn a_correction_installs_itself_at_night_a_day_after_the_message() {
    let db = fresh_db().await;
    let ada = admin(&db).await;
    never_told(&db).await;
    let asked = Asked::default();
    let (fix, breaking, feature) = (
        version(0, 0, 1),
        format!("{}!", version(0, 0, 2)),
        version(0, 1, 0),
    );
    let mut auto = Auto {
        updates: Some(list(&[fix.clone(), breaking, feature.clone()]).await),
        production: false,
        choice: AutoUpdates {
            mode: AutoMode::Patch,
            hour: 3,
        },
        through: Some(Through::Manager(
            manager(asked.clone()).await,
            Some(Keep {
                count: 5,
                days: 30,
                gb: 0,
            }),
        )),
    };
    let night = three_in_paris();

    // Told first, and nothing in the day that follows.
    assert_eq!(auto.tick(&db, night).await.unwrap(), None);
    assert_eq!(titles(&db, ada).await, ["Updates install themselves from now on"]);
    let soon = night + Duration::minutes(10);
    assert_eq!(auto.tick(&db, soon).await.unwrap(), None);
    // Not at another hour, nor while the manager does something else.
    let next = night + Duration::days(1) + Duration::minutes(10);
    assert_eq!(auto.tick(&db, next + Duration::hours(2)).await.unwrap(), None);
    *asked.busy.lock().unwrap() = true;
    assert_eq!(auto.tick(&db, next).await.unwrap(), None);
    *asked.busy.lock().unwrap() = false;
    assert!(asked.orders.lock().unwrap().is_empty());

    // Then the correction: not the one that needs attention, nor the one with new features.
    let again = next + Duration::minutes(10);
    assert_eq!(auto.tick(&db, again).await.unwrap(), Some(fix.clone()));
    assert_eq!(
        *asked.orders.lock().unwrap(),
        [json!({ "action": { "kind": "update", "version": fix },
                 "keep": { "count": 5, "days": 30, "gb": 0 } })]
    );
    // It works on it: nothing is said yet.
    assert_eq!(auto.tick(&db, again + Duration::minutes(10)).await.unwrap(), None);
    assert_eq!(titles(&db, ada).await.len(), 1);

    // It went back: said once, and that version is left alone from then on.
    let action = json!({ "kind": "update", "version": fix });
    *asked.job.lock().unwrap() = Some(job(&action, "failed"));
    assert_eq!(auto.tick(&db, again + Duration::minutes(20)).await.unwrap(), None);
    assert_eq!(
        titles(&db, ada).await[1],
        format!("Bragnan {fix} did not install itself")
    );
    assert_eq!(auto.tick(&db, next + Duration::days(1)).await.unwrap(), None);
    assert_eq!(asked.orders.lock().unwrap().len(), 1);
    assert_eq!(titles(&db, ada).await.len(), 2);

    // New features too, when an administrator wants them; nothing at all when nobody does. Not past a version
    // that needs attention: what comes after it waits with it.
    auto.choice.mode = AutoMode::Minor;
    assert_eq!(auto.tick(&db, next + Duration::days(2)).await.unwrap(), None);
    auto.updates = Some(list(&[fix, feature.clone()]).await);
    auto.choice.mode = AutoMode::None;
    assert_eq!(auto.tick(&db, next + Duration::days(2)).await.unwrap(), None);
    auto.choice.mode = AutoMode::Minor;
    assert_eq!(
        auto.tick(&db, next + Duration::days(2)).await.unwrap(),
        Some(feature)
    );
}

#[tokio::test]
async fn the_version_that_starts_says_that_it_installed_itself() {
    let db = fresh_db().await;
    let ada = admin(&db).await;
    let auto = Auto {
        updates: Some(list(&[]).await),
        production: false,
        choice: AutoUpdates {
            mode: AutoMode::Patch,
            hour: 3,
        },
        through: Some(Through::Manager(manager(Asked::default()).await, None)),
    };
    let night = three_in_paris();
    sqlx::query("UPDATE update_status SET auto_version = $1, auto_at = $2")
        .bind(env!("CARGO_PKG_VERSION"))
        .bind(night)
        .execute(db.system())
        .await
        .unwrap();
    for _ in 0..2 {
        auto.tick(&db, night + Duration::minutes(10)).await.unwrap();
    }
    assert_eq!(
        titles(&db, ada).await,
        [format!("Bragnan is now on version {}", env!("CARGO_PKG_VERSION"))]
    );
}

#[tokio::test]
async fn a_new_instance_needs_no_message() {
    let db = fresh_db().await;
    let told: Option<OffsetDateTime> = sqlx::query_scalar("SELECT auto_told_at FROM update_status")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert!(told.is_some());
}
