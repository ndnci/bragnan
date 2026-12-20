#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sharing from the browser extension (EX-001): a paired extension sends a page to Files, with or
//! without starting a run; only the chosen workspace receives it, and addresses are checked.

use std::sync::Arc;

use axum::{Router, body::Body};
use base64::Engine;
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
    let storage = std::env::temp_dir().join(format!("bragnan-clips-{}", uuid::Uuid::now_v7()));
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
    Instance { db, app, ada, bob }
}

/// Pairs an extension for Ada and returns its bearer token.
async fn extension(i: &Instance) -> String {
    let (s, _, created) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/me/pairings",
            &i.ada,
            json!({ "kind": "extension" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    let created: Value = serde_json::from_str(&created).unwrap();
    let (s, _, paired) = call(
        &i.app,
        public(
            "/api/v1/auth/pair",
            json!({ "code": created["code"], "device_name": "Firefox" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{paired}");
    let paired: Value = serde_json::from_str(&paired).unwrap();
    assert_eq!(paired["kind"], "extension");
    paired["token"].as_str().unwrap().to_owned()
}

fn bearer(uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn the_extension_shares_a_page_into_files_and_asks_the_assistant() {
    let i = instance().await;
    let token = extension(&i).await;
    let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nnot really an image");

    // Kept only: a note in "From the browser", with where it came from.
    let (s, _, kept) = call(
        &i.app,
        bearer(
            "/api/v1/clips",
            &token,
            json!({ "url": "https://example.org/recipes/bread", "title": "Bread: a recipe",
                    "selection": "500 g flour\n10 g salt", "text": "Bread. Mix, wait, bake." }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{kept}");
    let kept: Value = serde_json::from_str(&kept).unwrap();
    assert!(kept["run"].is_null());
    let files = kept["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    let note = &files[0];
    let name = note["name"].as_str().unwrap();
    assert!(
        name.starts_with("Bread a recipe (") && name.ends_with(").md"),
        "{name}"
    );
    assert_eq!(note["provenance"]["source"], "browser_extension");
    assert_eq!(note["provenance"]["url"], "https://example.org/recipes/bread");
    let id = note["id"].as_str().unwrap();
    let (s, _, body) = call(&i.app, get(&format!("/api/v1/files/{id}/content"), &i.ada)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("- Source: <https://example.org/recipes/bread>"));
    assert!(body.contains("> 500 g flour\n> 10 g salt"));
    assert!(body.contains("## Page text"));
    let folder: String = sqlx::query_scalar(
        "SELECT f.name FROM files x JOIN folders f ON f.id = x.folder_id WHERE x.id = $1::uuid",
    )
    .bind(id)
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(folder, "From the browser");

    // Asked: the screenshot is kept too, and a run starts with both attached.
    let (s, _, asked) = call(
        &i.app,
        bearer(
            "/api/v1/clips",
            &token,
            json!({ "url": "https://example.org/a", "screenshot": format!("data:image/png;base64,{png}"),
                    "note": "What is this about?", "ask": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{asked}");
    let asked: Value = serde_json::from_str(&asked).unwrap();
    let files = asked["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert!(files[1]["name"].as_str().unwrap().ends_with(".png"));
    assert_eq!(asked["run"]["message"]["content"], "What is this about?");
    let attached: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT file_id FROM message_attachments WHERE message_id = $1::uuid ORDER BY position",
    )
    .bind(asked["run"]["message"]["id"].as_str().unwrap())
    .fetch_all(i.db.system())
    .await
    .unwrap();
    assert_eq!(attached.len(), 2);

    // Only the host is audited.
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT target_id FROM audit_log WHERE action = 'clip.receive' ORDER BY created_at",
    )
    .fetch_all(i.db.system())
    .await
    .unwrap();
    assert_eq!(audited, ["example.org", "example.org"]);

    // Refused: other schemes, credentials in the address, a screenshot that is not an image,
    // and a workspace Ada cannot write to.
    for (body, field) in [
        (json!({ "url": "javascript:alert(1)" }), "url"),
        (json!({ "url": "https://u:p@example.org/" }), "url"),
        (
            json!({ "url": "https://example.org/", "screenshot": "PGh0bWw+" }),
            "screenshot",
        ),
        (
            json!({ "url": "https://example.org/", "workspace_id": uuid::Uuid::now_v7() }),
            "workspace_id",
        ),
    ] {
        let (s, _, err) = call(&i.app, bearer("/api/v1/clips", &token, body)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
        assert!(err.contains(field), "{err}");
    }

    // Bob's Files never see Ada's clips.
    let (_, _, listing) = call(&i.app, get("/api/v1/files?q=Bread", &i.bob)).await;
    assert!(!listing.contains("Bread"), "{listing}");
}

/// Someone whose role keeps things but gives Bragnan no work (ADR-0096): a page is kept, and a
/// page with a question is refused before anything of it is.
#[tokio::test]
async fn a_question_the_role_does_not_allow_leaves_no_file() {
    let i = instance().await;
    let given = sqlx::query(
        "WITH r AS (INSERT INTO roles (tenant_id, name, capabilities)
                    SELECT tenant_id, 'Librarian', ARRAY['write'] FROM users WHERE email = 'bob@example.test'
                    RETURNING id)
         UPDATE users SET role_id = r.id FROM r WHERE email = 'bob@example.test'",
    )
    .execute(i.db.system())
    .await
    .unwrap();
    assert_eq!(given.rows_affected(), 1);
    let clip = |ask: bool| json!({ "url": "https://example.org/a", "note": "What is it?", "ask": ask });
    let (s, _, refused) = call(&i.app, req("POST", "/api/v1/clips", &i.bob, clip(true))).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{refused}");
    let refused: Value = serde_json::from_str(&refused).unwrap();
    assert_eq!(refused["fields"][0]["field"], "role");
    assert_eq!(refused["fields"][0]["code"], "ask");
    let kept = || sqlx::query_scalar::<_, i64>("SELECT count(*) FROM files").fetch_one(i.db.system());
    assert_eq!(kept().await.unwrap(), 0);
    let (s, _, body) = call(&i.app, req("POST", "/api/v1/clips", &i.bob, clip(false))).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    assert_eq!(kept().await.unwrap(), 1);
}
