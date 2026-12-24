//! Apps written by the assistant (PL-007, ADR-0032): drafts are private to their author, install
//! for them alone as draft versions once built, and reach the registry only when the author
//! confirms it, signed with their own key, never while a line looks like a secret. The sandbox
//! build itself is covered by the sandbox tests; here the module is the habits example's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_apps::drafts::{self, BuildReport, Draft};
use bragnan_apps::review::{self, Review, State};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const WASM: &[u8] = include_bytes!("../../../examples/apps/habits/app/app.wasm");
const PNG: &[u8] = include_bytes!("../../../examples/apps/habits/app/screenshots/habits.png");

type Who = (String, String);

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, bytes.to_vec())
}

async fn json_call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let (s, _, body) = call(app, req).await;
    let v = serde_json::from_slice(&body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into()));
    (s, v)
}

fn cookies(headers: &HeaderMap) -> Who {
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

fn req(method: &str, uri: &str, who: &Who, body: Value) -> Request<Body> {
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

fn get(uri: &str, who: &Who) -> Request<Body> {
    req("GET", uri, who, Value::Null)
}

fn public(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn scope_of(db: &Db, email: &str) -> Scope {
    let (tenant_id, user_id) = sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(db.system())
        .await
        .unwrap();
    Scope { tenant_id, user_id }
}

struct Instance {
    db: Db,
    app: Router,
    ada: Who,
    bob: Who,
}

async fn instance() -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-drafts-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let (registry_key, _) = bragnan_apps::package::generate_key().unwrap();
    let registry_key = registry_key.to_string();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
        "BRAGNAN_REGISTRY_KEY" => Some(registry_key.clone()),
        "BRAGNAN_REGISTRY_NAME" => Some("Club apps".into()),
        _ => None,
    })
    .expect("config");
    let r = cfg.apps.registry.as_ref().unwrap();
    let signer = bragnan_apps::publish::Signer {
        name: r.name.clone(),
        key: r.signing_key.expose().clone(),
    };
    bragnan_apps::publish::prepare(&db, &signer).await.unwrap();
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
    let (_, inv) = json_call(
        &app,
        req(
            "POST",
            "/api/v1/invitations",
            &ada,
            json!({ "email": "bob@example.test" }),
        ),
    )
    .await;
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
                    "locale": "fr", "timezone": "UTC" }),
        ),
    )
    .await;
    Instance {
        db,
        app,
        ada,
        bob: cookies(&h),
    }
}

/// The habits example as a draft: what the assistant would write.
fn habits() -> BTreeMap<String, Option<String>> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/apps/habits");
    let read = |p: &str| std::fs::read_to_string(format!("{root}/{p}")).unwrap();
    let mut manifest: Value = serde_json::from_str(&read("app/manifest.json")).unwrap();
    manifest["homepage"] = json!("https://example.org/habits");
    let mut files = BTreeMap::new();
    files.insert(
        "manifest.json".to_string(),
        Some(serde_json::to_string_pretty(&manifest).unwrap()),
    );
    files.insert("src/lib.rs".into(), Some(read("src/lib.rs")));
    files.insert("ui/index.html".into(), Some(read("app/ui/index.html")));
    files.insert(
        "migrations/0001_habits.sql".into(),
        Some(read("app/migrations/0001_habits.sql")),
    );
    files.insert("icon.svg".into(), Some(read("app/icon.svg")));
    files.insert("LICENSE".into(), Some(read("app/LICENSE")));
    files.insert("README.md".into(), Some(read("app/README.md")));
    files.insert("CHANGELOG.md".into(), Some(read("app/CHANGELOG.md")));
    files.insert(
        "preview.json".into(),
        Some(r#"{"calls": {"habit_summary": []}}"#.into()),
    );
    files
}

/// What a sandbox build produces for this revision: the module and one screenshot.
async fn built(db: &Db, scope: Scope, d: &Draft) {
    let shots = vec![("screenshots/main.png".to_string(), PNG.to_vec())];
    let (bytes, _) = drafts::assemble(d, Some(WASM), &shots).unwrap();
    let report = BuildReport {
        revision: d.revision,
        status: "passed".into(),
        stage: "done".into(),
        tests: Some("test result: ok. 3 passed".into()),
        log: None,
        checks: Vec::new(),
        screenshots: vec!["screenshots/main.png".into()],
        notes: Vec::new(),
        at: time::OffsetDateTime::now_utc(),
    };
    assert!(
        drafts::save_build(db, scope, d.id, &report, Some(&bytes))
            .await
            .unwrap()
    );
}

async fn app_of(i: &Instance, who: &Who, app_id: &str) -> Option<Value> {
    let (s, v) = json_call(&i.app, get("/api/v1/apps", who)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["apps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["app_id"] == app_id)
        .cloned()
}

#[tokio::test]
async fn drafts_are_private_installed_by_their_author_and_published_only_on_request() {
    let i = instance().await;
    let bob_scope = scope_of(&i.db, "bob@example.test").await;
    let d = drafts::write(&i.db, bob_scope, None, habits()).await.unwrap();
    assert_eq!(d.revision, 1);
    assert!(d.manifest().is_ok(), "{:?}", d.manifest());
    let id = d.id;

    // Only Bob sees it.
    let (s, v) = json_call(&i.app, get("/api/v1/apps/drafts", &i.ada)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["drafts"].as_array().unwrap().is_empty());
    assert_eq!(v["registry"], true);
    let (s, _) = json_call(&i.app, get(&format!("/api/v1/apps/drafts/{id}"), &i.ada)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = json_call(&i.app, get(&format!("/api/v1/apps/drafts/{id}"), &i.bob)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["app_id"], "com.bragnan.examples.habits");
    assert_eq!(v["built"], false);
    assert!(
        v["contents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "src/lib.rs")
    );
    let permissions = v["permissions"].clone();
    assert!(permissions.as_array().unwrap().contains(&json!("storage:5")));

    // Nothing is installed before a build of the current revision passed.
    let install = |who: &Who, perms: &Value| {
        req(
            "POST",
            &format!("/api/v1/apps/drafts/{id}/install"),
            who,
            json!({ "accepted_permissions": perms }),
        )
    };
    let (s, _) = json_call(&i.app, install(&i.bob, &permissions)).await;
    assert_eq!(s, StatusCode::CONFLICT);

    built(&i.db, bob_scope, &d).await;
    let (_, v) = json_call(&i.app, get("/api/v1/apps/drafts", &i.bob)).await;
    let listed = &v["drafts"][0];
    assert_eq!(listed["built"], true);
    assert_eq!(listed["build"]["screenshots"], json!(["screenshots/main.png"]));
    assert!(v["publisher_key"].is_null());
    let (s, h, body) = call(
        &i.app,
        get(&format!("/api/v1/apps/drafts/{id}/screenshots/main.png"), &i.bob),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "image/png");
    assert_eq!(body, PNG);
    let (s, _) = json_call(
        &i.app,
        get(&format!("/api/v1/apps/drafts/{id}/screenshots/main.png"), &i.ada),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Installing needs the permissions as they are.
    let (s, _) = json_call(&i.app, install(&i.bob, &json!([]))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, v) = json_call(&i.app, install(&i.bob, &permissions)).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let mine = app_of(&i, &i.bob, "com.bragnan.examples.habits").await.unwrap();
    assert_eq!(mine["installed"]["version"], "1.1.0-draft.1");
    assert_eq!(mine["latest"]["source"], "draft");
    assert!(app_of(&i, &i.ada, "com.bragnan.examples.habits").await.is_none());
    // Its files are Bob's alone too.
    let checksum = mine["installed"]["checksum"].as_str().unwrap().to_owned();
    let page = format!("/api/v1/apps/files/{checksum}/ui/index.html");
    assert_eq!(call(&i.app, get(&page, &i.bob)).await.0, StatusCode::OK);
    assert_eq!(call(&i.app, get(&page, &i.ada)).await.0, StatusCode::NOT_FOUND);

    // A new revision replaces the older build; a build of an older revision is dropped.
    let mut change = BTreeMap::new();
    change.insert("README.md".to_string(), Some("Check habits off.".to_string()));
    let d2 = drafts::write(&i.db, bob_scope, Some(id), change).await.unwrap();
    assert_eq!(d2.revision, 2);
    assert!(!d2.built());
    let stale = BuildReport::failed(1, "tests", "old");
    assert!(
        !drafts::save_build(&i.db, bob_scope, id, &stale, None)
            .await
            .unwrap()
    );
    built(&i.db, bob_scope, &d2).await;
    let (s, _) = json_call(&i.app, install(&i.bob, &permissions)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let mine = app_of(&i, &i.bob, "com.bragnan.examples.habits").await.unwrap();
    assert_eq!(mine["installed"]["version"], "1.1.0-draft.2");
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM app_packages WHERE source = 'draft'")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(kept, 2, "the installed build and the one to roll back to");

    // Publishing: never with something that looks like a secret, always confirmed.
    let mut leak = BTreeMap::new();
    leak.insert(
        "src/config.rs".to_string(),
        Some("pub const KEY: &str = \"sk-proj-abcdefghijklmnop1234\";\n".to_string()),
    );
    let d3 = drafts::write(&i.db, bob_scope, Some(id), leak).await.unwrap();
    built(&i.db, bob_scope, &d3).await;
    let submit = |confirm: bool| {
        req(
            "POST",
            &format!("/api/v1/apps/drafts/{id}/submit"),
            &i.bob,
            json!({ "notes": "Habits, written by my assistant.", "confirm": confirm }),
        )
    };
    let (s, v) = json_call(&i.app, submit(true)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(v.to_string().contains("src/config.rs:1"), "{v}");
    let (s, _, _) = call(&i.app, get(&format!("/api/v1/apps/drafts/{id}/package"), &i.bob)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let mut fix = BTreeMap::new();
    fix.insert("src/config.rs".to_string(), None);
    let d4 = drafts::write(&i.db, bob_scope, Some(id), fix).await.unwrap();
    built(&i.db, bob_scope, &d4).await;
    let (s, _) = json_call(&i.app, submit(false)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Nor before its security was reviewed (ADR-0115).
    let (s, v) = json_call(&i.app, submit(true)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(v.to_string().contains("review_needed"), "{v}");
    let reviewed = Review::new(d4.revision, State::Done);
    assert!(review::save(&i.db, bob_scope, id, &reviewed).await.unwrap());
    let (s, v) = json_call(&i.app, submit(true)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["status"], "pending", "{v}");
    assert_eq!(v["version"], "1.1.0");
    let (_, list) = json_call(&i.app, get("/api/v1/apps/drafts", &i.bob)).await;
    let key = list["publisher_key"].as_str().unwrap().to_owned();
    assert_eq!(v["signer"], key.as_str());
    assert_eq!(list["drafts"][0]["submission_id"], v["id"]);

    // The signed package, to publish elsewhere, carries the same key.
    let (s, h, bytes) = call(&i.app, get(&format!("/api/v1/apps/drafts/{id}/package"), &i.bob)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("com.bragnan.examples.habits-1.1.0.bragnan")
    );
    let pkg = bragnan_apps::package::read(&bytes).unwrap();
    assert_eq!(pkg.signer.as_deref(), Some(key.as_str()));
    assert!(pkg.files.contains_key("app.wasm") && !pkg.files.contains_key("src/lib.rs"));

    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_log WHERE action LIKE 'app.draft%' OR action = 'app.publisher_key_created' ORDER BY action",
    )
    .fetch_all(i.db.system())
    .await
    .unwrap();
    assert!(
        audited.contains(&"app.draft_installed".to_string()),
        "{audited:?}"
    );
    assert!(audited.contains(&"app.draft_submitted".to_string()));
    assert!(audited.contains(&"app.publisher_key_created".to_string()));

    // Deleting the draft leaves the installed app working.
    let (s, _, _) = call(
        &i.app,
        req(
            "DELETE",
            &format!("/api/v1/apps/drafts/{id}"),
            &i.bob,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(app_of(&i, &i.bob, "com.bragnan.examples.habits").await.is_some());
}
