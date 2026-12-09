#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Skills (PL-006): written by the person (active), imported from a SKILL.md file (waiting for
//! review, with provenance), approved, turned off, exported, and private to each person.

use std::sync::Arc;

use axum::{Router, body::Body};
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

struct Instance {
    db: bragnan_db::Db,
    app: Router,
    ada: (String, String),
    bob: (String, String),
}

async fn instance() -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-apps-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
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
                    "display_name": "Ada", "agent_name": "Nova", "locale": "en", "timezone": "UTC" }),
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
                    "agent_name": "Max", "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let bob = cookies(&h);
    Instance { db, app, ada, bob }
}

fn import(who: &(String, String), file: &str) -> Request<Body> {
    Request::post("/api/v1/skills/import?file_name=weekly.md")
        .header(header::CONTENT_TYPE, "text/markdown")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(Body::from(file.to_string()))
        .unwrap()
}

const FILE: &str = "---\nname: weekly-review\ndescription: Friday review of the week\n\
                    tools: [list_tasks, launch_rockets]\nauthor: Ada\nlicense: CC-BY-4.0\n---\n\n\
                    1. List open tasks.\n2. Ask what to carry over.\n";

#[tokio::test]
async fn skills_are_reviewed_exported_and_private() {
    let i = instance().await;
    let mine = json!({"name": "morning-brief", "description": "What to tell me each morning",
                      "instructions": "Weather, then today's tasks.", "tools": ["list_tasks"]});
    let (s, _, body) = call(&i.app, req("POST", "/api/v1/skills", &i.ada, mine.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["source"].as_str()),
        (Some("active"), Some("user"))
    );
    let (s, _, body) = call(&i.app, req("POST", "/api/v1/skills", &i.ada, mine)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body.contains("taken"));
    let secret = json!({"name": "deploy", "description": "Deploy",
                        "instructions": "token ghp_abcdefghijklmnopqrstuvwxyz0123456789AB"});
    assert_eq!(
        call(&i.app, req("POST", "/api/v1/skills", &i.ada, secret))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // Imported: waits for review, keeps where it came from, flags tools this instance lacks.
    let (s, _, body) = call(&i.app, import(&i.ada, FILE)).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["status"], "review");
    assert_eq!(v["source"], "import");
    assert_eq!(v["origin"]["file"], "weekly.md");
    assert_eq!(v["origin"]["author"], "Ada");
    assert_eq!(v["origin"]["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(v["unknown_tools"], json!(["launch_rockets"]));
    let id = v["id"].as_str().unwrap().to_string();
    assert_eq!(call(&i.app, import(&i.ada, FILE)).await.0, StatusCode::CONFLICT);
    assert_eq!(
        call(&i.app, import(&i.ada, "no front matter")).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let status = format!("/api/v1/skills/{id}/status");
    let (s, _, body) = call(&i.app, req("PUT", &status, &i.ada, json!({"status": "active"}))).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["status"], "active");
    let approved: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'skill.approved' AND target_id = $1",
    )
    .bind(&id)
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(approved, 1);
    assert_eq!(
        call(&i.app, req("PUT", &status, &i.ada, json!({"status": "review"})))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "only the agent and imports put skills in review"
    );

    // Export gives back a SKILL.md with the provenance.
    let (s, h, body) = call(&i.app, get(&format!("/api/v1/skills/{id}/export"), &i.ada)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("weekly-review.md")
    );
    assert!(body.starts_with("---\nname: weekly-review\n"), "{body}");
    assert!(body.contains("author: \"Ada\""));
    assert!(body.contains("2. Ask what to carry over."));

    // Bob sees none of it.
    let (_, _, list) = call(&i.app, get("/api/v1/skills", &i.bob)).await;
    assert_eq!(list, "[]");
    assert_eq!(
        call(&i.app, get(&format!("/api/v1/skills/{id}/export"), &i.bob))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &i.app,
            req("DELETE", &format!("/api/v1/skills/{id}"), &i.bob, Value::Null)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &i.app,
            req("DELETE", &format!("/api/v1/skills/{id}"), &i.ada, Value::Null)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
}
