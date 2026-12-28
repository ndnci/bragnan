//! What the server works on (ADR-0124): one list of what waits and runs, whoever it is for, for the
//! people who run the server only; each can be stopped, except what the manager does; the owner of a
//! request is told who stopped it, and can tell the administrators that it is slow, once.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Json, Router, body::Body, routing::get as get_route};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_queue::{NewJob, Queue};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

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

async fn instance(manager: Option<&str>) -> (bragnan_db::Db, Router, (String, String), (String, String)) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-work-{}", uuid::Uuid::now_v7()));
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

/// A manager in the middle of a backup, which also says what the machine uses.
async fn busy_manager() -> String {
    let app = Router::new().route(
        "/v1/status",
        get_route(|| async {
            Json(json!({
                "components": [], "memory_bytes": 8u64 << 30, "memory_available_bytes": 4u64 << 30,
                "disk_free_bytes": 100u64 << 30, "gvisor": false, "backups_encrypted": true,
                "job": {
                    "id": Uuid::now_v7(), "action": { "kind": "backup" }, "state": "running",
                    "step": "backing_up", "started_at": "2026-12-18T00:00:00Z",
                    "finished_at": null, "error": null
                }
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// A request of that person, waiting for a worker.
async fn ask(app: &Router, who: &(String, String)) -> Uuid {
    let (s, v) = json_of(
        app,
        req(
            "POST",
            "/api/v1/runs",
            who,
            json!({ "text": "My secret holidays" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["run"]["id"].as_str().unwrap().parse().unwrap()
}

async fn list(app: &Router, who: &(String, String)) -> Value {
    let (s, v) = json_of(app, get("/api/v1/admin/work", who)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

fn of(list: &Value, id: Uuid) -> Option<&Value> {
    list["work"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == id.to_string())
}

fn stop(source: &str, id: Uuid, who: &(String, String)) -> Request<Body> {
    req(
        "POST",
        &format!("/api/v1/admin/work/{source}/{id}/stop"),
        who,
        Value::Null,
    )
}

async fn told(db: &bragnan_db::Db, kind: &str) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT u.display_name, n.title FROM notifications n JOIN users u ON u.id = n.user_id
          WHERE n.kind = $1 ORDER BY n.created_at",
    )
    .bind(kind)
    .fetch_all(db.system())
    .await
    .unwrap()
}

#[tokio::test]
async fn only_who_runs_the_server_sees_what_it_works_on() {
    let (_, app, _, bob) = instance(None).await;
    let run = ask(&app, &bob).await;
    for r in [
        get("/api/v1/admin/work", &bob),
        get("/api/v1/admin/server/use", &bob),
        stop("request", run, &bob),
    ] {
        let uri = r.uri().clone();
        let (s, _, _) = call(&app, r).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{uri}");
    }
}

#[tokio::test]
async fn everything_is_listed_with_whose_it_is_and_never_what_is_in_it() {
    let (db, app, ada, bob) = instance(None).await;
    let run = ask(&app, &bob).await;
    let queue = Queue::new(db.clone());
    let scan = queue
        .enqueue(NewJob::new(
            "files",
            "files.scan",
            json!({ "path": "/private/diary.txt" }),
        ))
        .await
        .unwrap()
        .id;
    // Three hours of what takes five minutes.
    sqlx::query("UPDATE jobs SET status = 'running', started_at = now() - interval '3 hours' WHERE id = $1")
        .bind(scan)
        .execute(db.system())
        .await
        .unwrap();

    let all = list(&app, &ada).await;
    let asked = of(&all, run).expect("the request is listed");
    assert_eq!(asked["source"], "request");
    assert_eq!(asked["kind"], "agent.run");
    assert_eq!(asked["person"], "Bob");
    assert_eq!(asked["state"], "waiting");
    assert_eq!(asked["late"], false);
    assert_eq!(asked["can_stop"], true);
    let scanned = of(&all, scan).expect("the job is listed");
    assert_eq!(scanned["source"], "job");
    assert_eq!(scanned["state"], "running");
    assert_eq!(scanned["late"], true);
    assert_eq!(scanned["expected_secs"], 300);
    assert_eq!(all["work"][0]["id"], scan.to_string(), "what runs comes first");
    assert_eq!(
        (all["running"].as_i64(), all["late"].as_i64()),
        (Some(1), Some(1))
    );
    let text = all.to_string();
    assert!(!text.contains("holidays") && !text.contains("diary"), "{text}");
}

#[tokio::test]
async fn a_request_stopped_by_an_administrator_says_so_to_its_owner() {
    let (db, app, ada, bob) = instance(None).await;
    let run = ask(&app, &bob).await;
    let (s, v) = json_of(&app, stop("request", run, &ada)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let asked_to_stop: bool =
        sqlx::query_scalar("SELECT cancel_requested OR status = 'cancelled' FROM runs WHERE id = $1")
            .bind(run)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert!(asked_to_stop);
    let said = told(&db, "run.stopped_by_admin").await;
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, "Bob");

    // One's own tells nobody.
    let own = ask(&app, &ada).await;
    let (s, _) = json_of(&app, stop("request", own, &ada)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(told(&db, "run.stopped_by_admin").await.len(), 1);
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.work.stop'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(audited, 2);
}

#[tokio::test]
async fn a_job_stops_once_and_what_does_not_exist_is_not_found() {
    let (db, app, ada, _) = instance(None).await;
    let id = Queue::new(db.clone())
        .enqueue(NewJob::new("files", "files.scan", json!({})))
        .await
        .unwrap()
        .id;
    let (s, v) = json_of(&app, stop("job", id, &ada)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(of(&v, id).is_none(), "it left the list");
    for (source, id) in [
        ("job", id),
        ("request", Uuid::now_v7()),
        ("browser", Uuid::now_v7()),
    ] {
        let (s, _) = json_of(&app, stop(source, id, &ada)).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{source}");
    }
}

#[tokio::test]
async fn what_the_manager_does_is_listed_and_never_cut() {
    let manager = busy_manager().await;
    let (_, app, ada, _) = instance(Some(&manager)).await;
    let all = list(&app, &ada).await;
    let backup = all["work"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["source"] == "manager")
        .expect("the backup is listed")
        .clone();
    assert_eq!(backup["kind"], "manager.backup");
    assert_eq!(backup["can_stop"], false);
    let id = backup["id"].as_str().unwrap().parse().unwrap();
    let (s, _) = json_of(&app, stop("manager", id, &ada)).await;
    assert_eq!(s, StatusCode::CONFLICT);
    // This manager is older than the reading of the machine: the server reads what it can by itself.
    let (s, v) = json_of(&app, get("/api/v1/admin/server/use", &ada)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["by_manager"], false);
    assert!(v["memory_bytes"].as_u64().unwrap() > 0, "{v}");
}

#[tokio::test]
async fn a_slow_request_is_told_to_the_administrators_once() {
    let (db, app, ada, bob) = instance(None).await;
    let run = ask(&app, &bob).await;
    let slow = |who| req("POST", &format!("/api/v1/runs/{run}/slow"), who, Value::Null);
    // Only its owner may.
    let (s, _) = json_of(&app, slow(&ada)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    for _ in 0..2 {
        let (s, v) = json_of(&app, slow(&bob)).await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    }
    let said = told(&db, "instance.slow_request").await;
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].0, "Ada");
    assert!(said[0].1.contains("Bob"), "{said:?}");

    sqlx::query("UPDATE runs SET status = 'succeeded', finished_at = now() WHERE id = $1")
        .bind(run)
        .execute(db.system())
        .await
        .unwrap();
    let (s, _) = json_of(&app, slow(&bob)).await;
    assert_eq!(s, StatusCode::CONFLICT, "it is over");
}

#[tokio::test]
async fn what_fills_the_disk_is_shown_as_it_was_read_and_read_again_when_asked() {
    let (db, app, ada, bob) = instance(None).await;
    let (s, _) = json_of(&app, get("/api/v1/admin/server/disk", &bob)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = json_of(&app, get("/api/v1/admin/server/disk", &ada)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v,
        json!({ "read_at": null, "parts": [], "days": [], "full_in_days": null, "reading": false })
    );

    // Eight days, one more gigabyte each, and one too old to be shown.
    sqlx::query(
        r#"INSERT INTO server_disk_readings (day, used_bytes, total_bytes, parts)
           SELECT current_date - d, (50 - d) * 1000, 60000, '{"files": 5000, "database": 9000}'
             FROM unnest(ARRAY[0, 1, 2, 3, 4, 5, 6, 7, 40]) d"#,
    )
    .execute(db.system())
    .await
    .unwrap();
    let (_, v) = json_of(&app, get("/api/v1/admin/server/disk", &ada)).await;
    assert_eq!(v["days"].as_array().unwrap().len(), 8);
    assert_eq!(v["days"][7]["used_bytes"], 50_000);
    // As the screen reads it: a chart without its dates is seen from the second day on only.
    let today: String = sqlx::query_scalar("SELECT current_date::text")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(v["days"][7]["day"], today);
    assert_eq!(v["full_in_days"], 10);
    assert_eq!(
        v["parts"],
        json!([{ "kind": "database", "bytes": 9000 }, { "kind": "files", "bytes": 5000 },
               { "kind": "rest", "bytes": 36000 }])
    );

    // Pressed three times, it is read once, or twice when the minute changes in between.
    for _ in 0..3 {
        let (s, v) = json_of(&app, req("POST", "/api/v1/admin/server/disk", &ada, json!({}))).await;
        assert_eq!((s, &v["reading"]), (StatusCode::OK, &json!(true)), "{v}");
    }
    let asked: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'server.disk'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert!((1..=2).contains(&asked), "{asked}");
}
