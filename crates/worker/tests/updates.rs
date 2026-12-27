// Sample text in other languages, on purpose. cspell:ignore disponible
//! Update checks (H-003) against a local manifest server: verified releases are recorded,
//! administrators are told once per version, and a bad signature changes nothing but the error.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use aws_lc_rs::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use axum::{Router, extract::State, http::StatusCode, routing::get};
use base64::Engine as _;
use bragnan_core::config::UpdateConfig;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_worker::updates;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Default)]
struct Files {
    manifest: Arc<Mutex<(String, String)>>,
}

async fn serve(files: Files) -> String {
    let app = Router::new()
        .route(
            "/releases.json",
            get(|State(f): State<Files>| async move {
                let list = f.manifest.lock().unwrap().0.clone();
                // An empty list stands for a release whose list is not there yet.
                if list.is_empty() {
                    Err(StatusCode::NOT_FOUND)
                } else {
                    Ok(list)
                }
            }),
        )
        .route(
            "/releases.json.sig",
            get(|State(f): State<Files>| async move { f.manifest.lock().unwrap().1.clone() }),
        )
        .with_state(files);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/releases.json")
}

async fn admin(db: &Db, locale: &str) -> Uuid {
    let (tenant, id) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone, role_id)
         VALUES ($1, $2, $3, 'A', $4, 'UTC', provided_role($2, 'owner'))",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("{id}@example.test"))
    .bind(locale)
    .execute(db.system())
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn verified_releases_are_recorded_and_announced_once() {
    let db = fresh_db().await;
    let ada = admin(&db, "fr").await;
    let key = Ed25519KeyPair::from_pkcs8(
        Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .unwrap()
            .as_ref(),
    )
    .unwrap();
    let sign =
        |body: &str| base64::engine::general_purpose::STANDARD.encode(key.sign(body.as_bytes()).as_ref());
    let files = Files::default();
    let manifest = r#"{"schema":1,"releases":[{"version":"99.0.0","date":"2030-01-01","notes":{"en":"Big one."}},
        {"version":"0.0.1","date":"2020-01-01","notes":{"en":"The first."}}]}"#;
    *files.manifest.lock().unwrap() = (manifest.into(), sign(manifest));
    let cfg = UpdateConfig {
        manifest_url: serve(files.clone()).await,
        public_key: key.public_key().as_ref().try_into().unwrap(),
        channel: "stable".into(),
    };

    let latest = updates::check(&db, &cfg, false).await.unwrap();
    assert_eq!(latest.as_deref(), Some("99.0.0"));
    let (error, releases): (Option<String>, Value) =
        sqlx::query_as("SELECT error, releases FROM update_status")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert!(error.is_none());
    assert_eq!(releases[0]["notes"]["en"], "Big one.");
    // The older ones are kept too, to read what they changed.
    let published: Value = sqlx::query_scalar("SELECT published FROM update_status")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(published[1]["version"], "0.0.1");
    // Checking again does not notify twice.
    updates::check(&db, &cfg, false).await.unwrap();
    let titles: Vec<String> = sqlx::query_scalar("SELECT title FROM notifications WHERE user_id = $1")
        .bind(ada)
        .fetch_all(db.system())
        .await
        .unwrap();
    assert_eq!(titles, ["Bragnan 99.0.0 est disponible"]);

    // A tampered manifest is refused: the error is recorded, the last good releases stay.
    *files.manifest.lock().unwrap() = (manifest.replace("99.0.0", "100.0.0"), sign(manifest));
    assert_eq!(updates::check(&db, &cfg, false).await.unwrap(), None);
    let (error, releases): (Option<String>, Value) =
        sqlx::query_as("SELECT error, releases FROM update_status")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(error.as_deref(), Some("bad_signature"));
    assert_eq!(releases[0]["version"], "99.0.0");

    // While a version is being published there is no list: the last good one stays, and the list is
    // looked at again soon.
    files.manifest.lock().unwrap().0.clear();
    assert_eq!(updates::check(&db, &cfg, false).await.unwrap(), None);
    let (error, again): (Option<String>, i64) = sqlx::query_as(
        "SELECT error, (SELECT count(*) FROM jobs WHERE kind = 'updates.check' AND run_at < now() + interval '20 minutes')
         FROM update_status",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!((error.as_deref(), again), (Some("not_published"), 1));

    // Production refuses plain HTTP and local addresses.
    assert_eq!(updates::check(&db, &cfg, true).await.unwrap(), None);
    let error: Option<String> = sqlx::query_scalar("SELECT error FROM update_status")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(error.as_deref(), Some("unreachable"));
}

#[tokio::test]
async fn a_version_that_starts_looks_at_the_list_for_itself() {
    let db = fresh_db().await;
    let queue = bragnan_queue::Queue::new(db.clone());
    let stop = tokio_util::sync::CancellationToken::new();
    let schedule = tokio::spawn(bragnan_worker::run_maintenance_schedule(queue, stop.clone()));
    let key = format!("updates.check:version:{}", env!("CARGO_PKG_VERSION"));
    let mut asked = false;
    for _ in 0..100 {
        asked = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM jobs WHERE idempotency_key = $1)")
            .bind(&key)
            .fetch_one(db.system())
            .await
            .unwrap();
        if asked {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    stop.cancel();
    schedule.await.unwrap();
    assert!(asked, "no check was asked for at the start");
    let ran: Vec<String> = sqlx::query_scalar("SELECT version FROM instance_versions")
        .fetch_all(db.system())
        .await
        .unwrap();
    assert_eq!(ran, [env!("CARGO_PKG_VERSION")]);
}
