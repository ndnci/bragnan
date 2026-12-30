//! The server page (ADR-0063): administrators only; the manager is asked for a job only after a
//! recent sign-in or the password, and only for a version of the signed list; backups are read from
//! what the scripts recorded; the antivirus address is kept only when a ClamAV daemon answers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{Json, Router, body::Body, routing::get as get_route, routing::post as post_route};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const MANAGER_TOKEN: &str = "a-manager-token-of-at-least-thirty-two-characters";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

fn cookies(headers: &HeaderMap) -> (String, String) {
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

fn req(method: &str, uri: &str, who: &(String, String), body: Value) -> Request<Body> {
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

fn public(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(uri: &str, who: &(String, String)) -> Request<Body> {
    req("GET", uri, who, Value::Null)
}

/// A manager that answers like the real one and remembers the jobs it was asked for.
async fn stand_in_manager() -> (String, Arc<Mutex<Vec<Value>>>) {
    let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = asked.clone();
    let app = Router::new()
        .route(
            "/v1/status",
            get_route(|| async {
                Json(json!({
                    "components": [
                        { "component": "antivirus", "installed": false, "running": false },
                        { "component": "voice", "installed": true, "running": true },
                        { "component": "sandbox", "installed": false, "running": false }
                    ],
                    "memory_bytes": 8u64 << 30, "memory_available_bytes": 4u64 << 30,
                    "disk_free_bytes": 100u64 << 30, "gvisor": false, "backups_encrypted": true,
                    "backups": [
                        { "file": "bragnan-20270112T031500Z.tar", "made_at": "2027-01-12T03:15:00Z", "bytes": 10 },
                        { "file": "bragnan-20270111T031500Z.tar.age", "made_at": "2027-01-11T03:15:00Z",
                          "bytes": 10, "blocked": "encrypted" },
                        { "file": "bragnan-20270110T031500Z.tar", "made_at": "2027-01-10T03:15:00Z", "bytes": 10,
                          "version": "0.27.0" }
                    ],
                    "job": null
                }))
            }),
        )
        .route(
            "/v1/jobs",
            post_route(move |headers: HeaderMap, Json(order): Json<Value>| {
                let seen = seen.clone();
                async move {
                    let action = order["action"].clone();
                    let auth = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
                    assert_eq!(auth, Some(format!("Bearer {MANAGER_TOKEN}").as_str()));
                    seen.lock().unwrap().push(action.clone());
                    (
                        StatusCode::ACCEPTED,
                        Json(json!({
                            "id": uuid::Uuid::now_v7(), "action": action, "state": "running",
                            "step": "preparing", "started_at": "2026-12-18T00:00:00Z",
                            "finished_at": null, "error": null
                        })),
                    )
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), asked)
}

async fn instance(manager: Option<&str>) -> (bragnan_db::Db, Router, (String, String), (String, String)) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-server-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let manager = manager.map(str::to_owned);
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_MANAGER_URL" => manager.clone(),
        "BRAGNAN_MANAGER_TOKEN" if manager.is_some() => Some(MANAGER_TOKEN.into()),
        // Without them, no version is offered.
        "BRAGNAN_UPDATE_MANIFEST_URL" => Some("https://releases.example.test/bragnan.json".into()),
        "BRAGNAN_UPDATE_PUBLIC_KEY" => Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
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
        public(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let ada = cookies(&h);
    let (_, _, inv) = call(
        &app,
        req(
            "POST",
            "/api/v1/invitations",
            &ada,
            json!({ "email": "bob@example.test" }),
        ),
    )
    .await;
    let inv: Value = serde_json::from_str(&inv).unwrap();
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let bob = cookies(&h);
    (db, app, ada, bob)
}

async fn json_of(app: &Router, r: Request<Body>) -> (StatusCode, Value) {
    let (s, _, body) = call(app, r).await;
    (s, serde_json::from_str(&body).unwrap_or(Value::Null))
}

/// Makes Ada's sign-in look an hour old.
async fn age_sign_in(db: &bragnan_db::Db) {
    sqlx::query("UPDATE sessions SET created_at = now() - interval '1 hour'")
        .execute(db.system())
        .await
        .unwrap();
}

#[tokio::test]
async fn only_administrators_see_the_server() {
    let (_, app, _, bob) = instance(None).await;
    for (method, uri, body) in [
        ("GET", "/api/v1/admin/server", Value::Null),
        (
            "POST",
            "/api/v1/admin/server/jobs",
            json!({ "action": { "kind": "backup" } }),
        ),
        (
            "PUT",
            "/api/v1/admin/server/backups",
            json!({ "nightly": false, "by_host": true }),
        ),
        (
            "PUT",
            "/api/v1/admin/server/antivirus",
            json!({ "address": null }),
        ),
        ("PUT", "/api/v1/admin/updates/checks", json!({ "on": false })),
        ("GET", "/api/v1/admin/install-count", Value::Null),
    ] {
        let (s, _, _) = call(&app, req(method, uri, &bob, body)).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

/// ADR-0125: what is shown is what the worker sends; nobody answered yet, and a test is never counted.
#[tokio::test]
async fn the_count_of_installations_shows_exactly_what_it_sends() {
    let (db, app, ada, _) = instance(None).await;
    let (s, v) = json_of(&app, get("/api/v1/admin/install-count", &ada)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM install_count")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(
        v["sends"],
        json!({
            "id": id,
            "version": env!("CARGO_PKG_VERSION"),
            "week": bragnan_core::install_proof::week(time::OffsetDateTime::now_utc()),
            "proof": null,
        })
    );
    assert!(
        v["on"].is_null() && v["address"].is_null() && v["sent_at"].is_null(),
        "{v}"
    );
}

#[tokio::test]
async fn without_a_manager_the_page_says_so_and_nothing_starts() {
    let (_, app, ada, _) = instance(None).await;
    let (s, v) = json_of(&app, get("/api/v1/admin/server", &ada)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["manager"], false);
    assert!(v["status"].is_null());
    assert_eq!(v["needs_password"], false, "Ada just signed in");
    assert!(v["backups"]["last_at"].is_null());

    let (s, _) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/server/jobs",
            &ada,
            json!({ "action": { "kind": "backup" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // A nightly backup needs the manager.
    let (s, v) = json_of(
        &app,
        req(
            "PUT",
            "/api/v1/admin/server/backups",
            &ada,
            json!({ "nightly": true, "by_host": false }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
}

#[tokio::test]
async fn backups_are_read_from_what_the_scripts_recorded() {
    let (db, app, ada, _) = instance(None).await;
    sqlx::query(
        "INSERT INTO backup_runs (at, ok, bytes, encrypted) VALUES
           (now() - interval '2 days', true, 1048576, true),
           (now() - interval '1 day', false, 0, false)",
    )
    .execute(db.system())
    .await
    .unwrap();
    let (_, v) = json_of(&app, get("/api/v1/admin/server", &ada)).await;
    assert_eq!(v["backups"]["last_bytes"], 1_048_576);
    assert_eq!(v["backups"]["last_encrypted"], true);
    assert!(
        v["backups"]["failed_at"].is_string(),
        "the failure came after the good one"
    );

    let (_, health) = json_of(&app, get("/api/v1/health", &ada)).await;
    let check = health["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "backups")
        .unwrap()
        .clone();
    assert_eq!(check["status"], "warning", "{check}");
    assert_eq!(check["facts"]["failed"], true);

    // The host makes the backups: Health stops asking, and the choice is audited.
    let (s, v) = json_of(
        &app,
        req(
            "PUT",
            "/api/v1/admin/server/backups",
            &ada,
            json!({ "nightly": false, "by_host": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["backups"]["by_host"], true);
    let (_, health) = json_of(&app, get("/api/v1/health", &ada)).await;
    let check = health["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "backups")
        .unwrap()
        .clone();
    assert_eq!(check["status"], "ok");
    assert_eq!(check["facts"]["by_host"], true);
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.server.backups'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn an_antivirus_address_is_kept_only_when_clamav_answers_there() {
    let (_, app, ada, _) = instance(None).await;
    // Nothing listens on this port.
    let free = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (s, v) = json_of(
        &app,
        req(
            "PUT",
            "/api/v1/admin/server/antivirus",
            &ada,
            json!({ "address": free.to_string() }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["field"], "address");
    let (s, v) = json_of(
        &app,
        req(
            "PUT",
            "/api/v1/admin/server/antivirus",
            &ada,
            json!({ "address": "not an address" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // Turned off: no address, and the choice is remembered.
    let (s, v) = json_of(
        &app,
        req(
            "PUT",
            "/api/v1/admin/server/antivirus",
            &ada,
            json!({ "address": null }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["antivirus"]["address"].is_null());
    assert_eq!(v["antivirus"]["chosen"], true);
}

#[tokio::test]
async fn the_manager_is_asked_only_after_the_password_and_for_a_listed_version() {
    let (url, asked) = stand_in_manager().await;
    let (db, app, ada, _) = instance(Some(&url)).await;
    let (_, v) = json_of(&app, get("/api/v1/admin/server", &ada)).await;
    assert_eq!(v["manager"], true);
    assert_eq!(v["status"]["components"][1]["running"], true, "{v}");

    // A recent sign-in: no password needed.
    let install = json!({ "action": { "kind": "install", "component": "antivirus" } });
    let (s, v) = json_of(
        &app,
        req("POST", "/api/v1/admin/server/jobs", &ada, install.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");

    // An hour later, the password is asked again, and checked.
    age_sign_in(&db).await;
    let (_, v) = json_of(&app, get("/api/v1/admin/server", &ada)).await;
    assert_eq!(v["needs_password"], true);
    let (s, v) = json_of(
        &app,
        req("POST", "/api/v1/admin/server/jobs", &ada, install.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["code"], "required");
    let mut wrong = install.clone();
    wrong["password"] = json!("not the password");
    let (s, v) = json_of(&app, req("POST", "/api/v1/admin/server/jobs", &ada, wrong)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["code"], "incorrect");
    // A backup changes nothing that runs: no password for it.
    let (s, _) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/server/jobs",
            &ada,
            json!({ "action": { "kind": "backup" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);

    // A version that is not offered with its files is refused before the manager hears of it.
    let update = json!({ "action": { "kind": "update", "version": "9.0.0" }, "password": PASSWORD });
    let (s, v) = json_of(
        &app,
        req("POST", "/api/v1/admin/server/jobs", &ada, update.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["field"], "version");
    sqlx::query(
        r#"UPDATE update_status SET checked_at = now(), releases = '[{"version":"9.0.0","channel":"stable",
           "date":"2030-01-01","notes":{},"images":{},"url":null,"rollback":"restore","breaking":false,
           "bundle":{"url":"https://example.test/b.tar.gz","sha256":"00"}}]'"#,
    )
    .execute(db.system())
    .await
    .unwrap();
    let (s, v) = json_of(&app, req("POST", "/api/v1/admin/server/jobs", &ada, update)).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");

    // The memory of a service: what it cannot start with and what the machine lacks go no further.
    for (mb, code) in [(64, "out_of_range"), (16_384, "memory_low")] {
        let much =
            json!({ "action": { "kind": "memory", "service": "worker", "mb": mb }, "password": PASSWORD });
        let (s, v) = json_of(&app, req("POST", "/api/v1/admin/server/jobs", &ada, much)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert_eq!(
            (&v["fields"][0]["field"], &v["fields"][0]["code"]),
            (&json!("mb"), &json!(code))
        );
    }
    let more =
        json!({ "action": { "kind": "memory", "service": "worker", "mb": 4096 }, "password": PASSWORD });
    let (s, v) = json_of(&app, req("POST", "/api/v1/admin/server/jobs", &ada, more)).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");

    let asked = asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        vec![
            json!({ "kind": "install", "component": "antivirus" }),
            json!({ "kind": "backup" }),
            json!({ "kind": "update", "version": "9.0.0" }),
            json!({ "kind": "memory", "service": "worker", "mb": 4096 }),
        ]
    );
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.server.job'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(audited, 4);
}

/// ADR-0136: a restore replaces what everyone has. The password is asked however recent the sign-in,
/// and only a backup of the manager's list, that nothing blocks, reaches it.
#[tokio::test]
async fn a_backup_of_the_instance_is_restored_with_the_password_and_from_the_list_alone() {
    let (url, asked) = stand_in_manager().await;
    let (_, app, ada, bob) = instance(Some(&url)).await;
    let job = |file: &str, password: Value| json!({ "action": { "kind": "restore", "file": file }, "password": password });
    let uri = "/api/v1/admin/server/jobs";
    let plain = "bragnan-20270112T031500Z.tar";

    let (s, _) = json_of(&app, req("POST", uri, &bob, job(plain, json!(PASSWORD)))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = json_of(&app, req("POST", uri, &ada, job(plain, Value::Null))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "Ada just signed in: {v}");
    for (file, code) in [
        ("bragnan-20270111T031500Z.tar.age", "backup_encrypted"),
        ("bragnan-20270101T031500Z.tar", "backup_gone"),
        ("../.env", "backup_gone"),
    ] {
        let (s, v) = json_of(&app, req("POST", uri, &ada, job(file, json!(PASSWORD)))).await;
        assert_eq!(s, StatusCode::CONFLICT, "{v}");
        assert!(v.to_string().contains(code), "{file}: {v}");
    }
    assert!(asked.lock().unwrap().is_empty());

    let (s, v) = json_of(&app, req("POST", uri, &ada, job(plain, json!(PASSWORD)))).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert_eq!(asked.lock().unwrap()[0]["file"], plain);
    assert_eq!(asked.lock().unwrap()[0]["with_version"], false);

    // With the version that made it (ADR-0267): only when the backup says which one.
    let back = |file: &str| json!({ "action": { "kind": "restore", "file": file, "with_version": true }, "password": PASSWORD });
    let (s, v) = json_of(&app, req("POST", uri, &ada, back(plain))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["field"], "with_version");
    let (s, v) = json_of(&app, req("POST", uri, &ada, back("bragnan-20270110T031500Z.tar"))).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert_eq!(asked.lock().unwrap()[1]["with_version"], true);
    let (_, v) = json_of(&app, get("/api/v1/admin/server", &ada)).await;
    assert_eq!(v["status"]["backups"][1]["blocked"], "encrypted", "{v}");
}
