// Sample text in other languages, on purpose. cspell:ignore Météo
//! Apps (PL-001..PL-003): administrators add signed packages, people install them after accepting
//! their permissions, updates that add permissions are confirmed again, rollback, emergency blocks,
//! secrets that never come back, and the package files the interface may load.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Scope, sqlx};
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

fn upload(who: &(String, String), bytes: Vec<u8>) -> Request<Body> {
    Request::post("/api/v1/admin/apps/packages")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(Body::from(bytes))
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

const MODULE: &str = r#"(module
  (memory (export "memory") 1)
  (data (i32.const 0) "{\"content\":\"sunny\",\"summary\":\"forecast\"}")
  (global $bump (mut i32) (i32.const 4096))
  (func (export "bragnan_alloc") (param $len i32) (result i32)
    (local $p i32) (local.set $p (global.get $bump))
    (global.set $bump (i32.add (global.get $bump) (local.get $len))) (local.get $p))
  (func (export "bragnan_call") (param i32 i32) (result i64) (i64.const 40)))"#;

/// Writes a weather app folder; `hosts` are its network permissions.
fn app_dir(version: &str, hosts: &[&str]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bragnan-apps-api-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("migrations")).unwrap();
    std::fs::create_dir_all(dir.join("screenshots")).unwrap();
    std::fs::create_dir_all(dir.join("ui")).unwrap();
    let manifest = json!({
        "schema": 1, "id": "org.example.weather", "version": version, "api": "^1",
        "name": {"en": "Weather", "fr": "Météo"},
        "description": {"en": "Forecasts for your places."},
        "author": {"name": "Example", "url": "https://example.org"},
        "license": "Apache-2.0", "icon": "icon.svg",
        "permissions": {
            "network": hosts, "storage": {"max_mb": 2},
            "secrets": [{"name": "token", "label": {"en": "API token"}}]
        },
        "module": "app.wasm",
        "tools": [{"name": "forecast", "title": {"en": "Forecast"}, "description": "Weather for a place.",
                   "parameters": {"type": "object", "properties": {"place": {"type": "string"}}}, "effect": "read"}],
        "ui": {"entry": "ui/index.html"},
        "migrations": ["migrations/0001_places.sql"],
        "screenshots": ["screenshots/forecast.png"]
    });
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("app.wasm"), wat::parse_str(MODULE).unwrap()).unwrap();
    std::fs::write(dir.join("icon.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    std::fs::write(dir.join("ui/index.html"), "<p>Weather</p>").unwrap();
    std::fs::write(dir.join("ui/app.js"), "bragnan.ready();").unwrap();
    std::fs::write(dir.join("README.md"), "private notes").unwrap();
    std::fs::write(
        dir.join("migrations/0001_places.sql"),
        "CREATE TABLE places(name TEXT);",
    )
    .unwrap();
    std::fs::write(dir.join("screenshots/forecast.png"), b"\x89PNG").unwrap();
    dir
}

fn package(version: &str, hosts: &[&str], key: Option<&str>) -> (Vec<u8>, String) {
    let dir = app_dir(version, hosts);
    let (bytes, pkg) = bragnan_apps::package::build(&dir, key).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    (bytes, pkg.checksum)
}

struct Instance {
    db: bragnan_db::Db,
    app: Router,
    ada: (String, String),
    bob: (String, String),
    data: PathBuf,
}

async fn instance(publisher: &str) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-apps-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let publisher = publisher.to_string();
    let storage_s = storage.to_string_lossy().into_owned();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
        "BRAGNAN_APP_PUBLISHER_KEYS" => Some(publisher.clone()),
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
    Instance {
        db,
        app,
        ada,
        bob,
        data: storage.join("apps"),
    }
}

async fn list(i: &Instance, who: &(String, String)) -> Value {
    let (s, _, body) = call(&i.app, get("/api/v1/apps", who)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn scope_of(db: &bragnan_db::Db, email: &str) -> Scope {
    let (tenant_id, user_id) = sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(db.system())
        .await
        .unwrap();
    Scope { tenant_id, user_id }
}

#[tokio::test]
async fn only_trusted_packages_from_administrators_enter_the_catalogue() {
    let (private, public_key) = bragnan_apps::package::generate_key().unwrap();
    let i = instance(&public_key).await;
    let (unsigned, _) = package("1.0.0", &["api.example.org"], None);
    let (s, _, body) = call(&i.app, upload(&i.ada, unsigned)).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert!(body.contains("not signed"));

    let (other_key, _) = bragnan_apps::package::generate_key().unwrap();
    let (foreign, _) = package("1.0.0", &["api.example.org"], Some(&other_key));
    let (s, _, body) = call(&i.app, upload(&i.ada, foreign)).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");

    let (signed, checksum) = package("1.0.0", &["api.example.org"], Some(&private));
    let (s, _, _) = call(&i.app, upload(&i.bob, signed.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "people cannot add packages");
    let (s, _, body) = call(&i.app, upload(&i.ada, signed.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["checksum"], checksum);
    assert_eq!(v["trusted"], true);
    assert_eq!(
        v["permissions"],
        json!(["network:api.example.org", "storage:2", "secret:token"])
    );
    let (s, _, _) = call(&i.app, upload(&i.ada, signed)).await;
    assert_eq!(
        s,
        StatusCode::CREATED,
        "adding the same content again is harmless"
    );

    let (s, _, body) = call(&i.app, upload(&i.ada, b"not a package".to_vec())).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn install_update_rollback_and_uninstall() {
    let (key, public_key) = bragnan_apps::package::generate_key().unwrap();
    let i = instance(&public_key).await;
    let (v1, c1) = package("1.0.0", &["api.example.org"], Some(&key));
    assert_eq!(call(&i.app, upload(&i.ada, v1)).await.0, StatusCode::CREATED);

    let catalogue = list(&i, &i.bob).await;
    assert_eq!(catalogue["admin"], false);
    let app = &catalogue["apps"][0];
    assert_eq!(app["app_id"], "org.example.weather");
    assert_eq!(
        app["latest"]["installs"],
        Value::Null,
        "usage is for administrators"
    );
    assert!(app["installed"].is_null());

    // The permissions shown must be the ones accepted.
    let (s, _, _) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/install",
            &i.bob,
            json!({"checksum": c1, "accepted_permissions": ["storage:2"]}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let all = app["latest"]["permissions"].clone();
    let (s, _, body) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/install",
            &i.bob,
            json!({"checksum": c1, "accepted_permissions": all}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    let bob = scope_of(&i.db, "bob@example.test").await;
    let db_file = i
        .data
        .join(bob.tenant_id.to_string())
        .join(bob.user_id.to_string())
        .join("org.example.weather/data.sqlite");
    assert!(db_file.exists(), "migrations ran in the app's own database");

    // Secrets are stored, never returned.
    let (s, _, _) = call(
        &i.app,
        req(
            "PUT",
            "/api/v1/apps/org.example.weather/secrets/token",
            &i.bob,
            json!({"value": "tok-123456"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(
        &i.app,
        req(
            "PUT",
            "/api/v1/apps/org.example.weather/secrets/other",
            &i.bob,
            json!({"value": "x"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "only declared secrets");
    let (_, _, raw) = call(&i.app, get("/api/v1/apps", &i.bob)).await;
    assert!(!raw.contains("tok-123456"));
    let installed = &serde_json::from_str::<Value>(&raw).unwrap()["apps"][0]["installed"];
    assert_eq!(installed["secrets"][0]["set"], true);
    assert_eq!(installed["version"], "1.0.0");
    let opened = bragnan_apps::catalog::open_secret(
        &i.db,
        &bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32]))),
        bob,
        "org.example.weather",
        "token",
    )
    .await
    .unwrap();
    assert_eq!(opened.as_deref().map(String::as_str), Some("tok-123456"));

    // Ada does not see Bob's install.
    assert!(list(&i, &i.ada).await["apps"][0]["installed"].is_null());
    assert_eq!(list(&i, &i.ada).await["apps"][0]["latest"]["installs"], 1);

    // A new version asking for another host must be confirmed.
    let (v2, c2) = package("1.1.0", &["api.example.org", "geo.example.org"], Some(&key));
    assert_eq!(call(&i.app, upload(&i.ada, v2)).await.0, StatusCode::CREATED);
    let installed = list(&i, &i.bob).await["apps"][0]["installed"].clone();
    assert_eq!(installed["update"]["version"], "1.1.0");
    assert_eq!(
        installed["update"]["new_permissions"],
        json!(["network:geo.example.org"])
    );
    let switch = |accepted: Value| {
        req(
            "POST",
            "/api/v1/apps/org.example.weather/version",
            &i.bob,
            json!({"checksum": c2, "accepted_permissions": accepted}),
        )
    };
    assert_eq!(call(&i.app, switch(json!([]))).await.0, StatusCode::CONFLICT);
    assert_eq!(
        call(&i.app, switch(json!(["network:geo.example.org"]))).await.0,
        StatusCode::NO_CONTENT
    );
    let installed = list(&i, &i.bob).await["apps"][0]["installed"].clone();
    assert_eq!(installed["version"], "1.1.0");
    assert!(installed["update"].is_null());
    assert_eq!(installed["rollback"]["version"], "1.0.0");
    assert_eq!(installed["rollback"]["new_permissions"], json!([]));

    // Back to 1.0.0, then pin it: no update offered.
    let (s, _, _) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/org.example.weather/rollback",
            &i.bob,
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(
        &i.app,
        req(
            "PATCH",
            "/api/v1/apps/org.example.weather",
            &i.bob,
            json!({"pinned": true}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let installed = list(&i, &i.bob).await["apps"][0]["installed"].clone();
    assert_eq!(installed["version"], "1.0.0");
    assert_eq!(installed["pinned"], true);
    assert!(installed["update"].is_null());

    // A version in use cannot be removed.
    let (s, _, _) = call(
        &i.app,
        req(
            "DELETE",
            &format!("/api/v1/admin/apps/packages/{c1}"),
            &i.ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Export, then uninstall and erase the data.
    let (s, h, body) = call(&i.app, get("/api/v1/apps/org.example.weather/data", &i.bob)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "application/vnd.sqlite3");
    assert!(body.starts_with("SQLite format 3"));
    let (s, _, _) = call(
        &i.app,
        req(
            "DELETE",
            "/api/v1/apps/org.example.weather?erase_data=true",
            &i.bob,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(!db_file.exists());
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM app_secrets")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(left, 0, "secrets go with the app");
    let (s, _, _) = call(
        &i.app,
        req(
            "DELETE",
            &format!("/api/v1/admin/apps/packages/{c1}"),
            &i.ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn blocking_an_app_stops_it_for_everyone() {
    let (key, public_key) = bragnan_apps::package::generate_key().unwrap();
    let i = instance(&public_key).await;
    let (v1, c1) = package("1.0.0", &["api.example.org"], Some(&key));
    assert_eq!(call(&i.app, upload(&i.ada, v1)).await.0, StatusCode::CREATED);
    let all = list(&i, &i.bob).await["apps"][0]["latest"]["permissions"].clone();
    let (s, _, _) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/install",
            &i.bob,
            json!({"checksum": c1, "accepted_permissions": all}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let bob = scope_of(&i.db, "bob@example.test").await;
    assert_eq!(
        bragnan_apps::catalog::runnable(&i.db, bob).await.unwrap().len(),
        1
    );

    let block = json!({"app_id": "org.example.weather", "reason": "Sends data it should not"});
    assert_eq!(
        call(
            &i.app,
            req("POST", "/api/v1/admin/apps/blocks", &i.bob, block.clone())
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (s, _, body) = call(&i.app, req("POST", "/api/v1/admin/apps/blocks", &i.ada, block)).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let block_id = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    assert!(
        bragnan_apps::catalog::runnable(&i.db, bob)
            .await
            .unwrap()
            .is_empty()
    );
    let installed = list(&i, &i.bob).await["apps"][0]["installed"].clone();
    assert_eq!(installed["blocked"], "Sends data it should not");
    let admin = list(&i, &i.ada).await;
    assert_eq!(admin["blocks"][0]["reason"], "Sends data it should not");
    // Nobody can install it while blocked.
    let (s, _, _) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/install",
            &i.ada,
            json!({"checksum": c1, "accepted_permissions": all}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, _, _) = call(
        &i.app,
        req(
            "DELETE",
            &format!("/api/v1/admin/apps/blocks/{block_id}"),
            &i.ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(
        bragnan_apps::catalog::runnable(&i.db, bob).await.unwrap().len(),
        1
    );

    let (s, _, _) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/admin/apps/blocks",
            &i.ada,
            json!({"app_id": "x.y", "checksum": c1, "reason": "r"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "one target at a time");
}

#[tokio::test]
async fn package_files_are_served_only_when_the_manifest_exposes_them() {
    let (key, public_key) = bragnan_apps::package::generate_key().unwrap();
    let i = instance(&public_key).await;
    let (v1, c1) = package("1.0.0", &["api.example.org"], Some(&key));
    assert_eq!(call(&i.app, upload(&i.ada, v1)).await.0, StatusCode::CREATED);
    let file = |p: &str| get(&format!("/api/v1/apps/files/{c1}/{p}"), &i.bob);

    let (s, h, body) = call(&i.app, file("icon.svg")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "image/svg+xml");
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(
        h[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert!(body.contains("<svg"));

    let (s, h, _) = call(&i.app, file("ui/index.html")).await;
    assert_eq!(s, StatusCode::OK);
    let csp = h[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(
        csp.contains("sandbox allow-scripts") && csp.contains("connect-src 'none'"),
        "{csp}"
    );
    assert!(!csp.contains("allow-same-origin"));

    // The interface's own files load without a session (its origin is opaque, so the browser
    // sends no cookie); the entry page, the icon and the rest still need one.
    let anonymous = |p: &str| {
        Request::get(format!("/api/v1/apps/files/{c1}/{p}"))
            .body(Body::empty())
            .unwrap()
    };
    let (s, h, body) = call(&i.app, anonymous("ui/app.js")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, "bragnan.ready();");
    assert_eq!(h["cross-origin-resource-policy"], "cross-origin");
    for private in ["ui/index.html", "icon.svg", "screenshots/forecast.png"] {
        assert_eq!(
            call(&i.app, anonymous(private)).await.0,
            StatusCode::UNAUTHORIZED,
            "{private}"
        );
    }
    let (_, h, _) = call(&i.app, file("icon.svg")).await;
    assert_eq!(h["cross-origin-resource-policy"], "same-origin");

    for hidden in [
        "manifest.json",
        "README.md",
        "app.wasm",
        "migrations/0001_places.sql",
        "../x",
    ] {
        assert_eq!(
            call(&i.app, file(hidden)).await.0,
            StatusCode::NOT_FOUND,
            "{hidden}"
        );
    }
}

#[tokio::test]
async fn interfaces_call_their_own_tools_under_the_users_rules() {
    let (key, public_key) = bragnan_apps::package::generate_key().unwrap();
    let i = instance(&public_key).await;
    let (v1, c1) = package("1.0.0", &["api.example.org"], Some(&key));
    assert_eq!(call(&i.app, upload(&i.ada, v1)).await.0, StatusCode::CREATED);
    let all = list(&i, &i.bob).await["apps"][0]["latest"]["permissions"].clone();
    let install = json!({"checksum": c1, "accepted_permissions": all});
    let (s, _, _) = call(&i.app, req("POST", "/api/v1/apps/install", &i.bob, install)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    let forecast =
        |confirmed: bool| json!({"tool": "forecast", "args": {"place": "Lyon"}, "confirmed": confirmed});
    let uri = "/api/v1/apps/org.example.weather/call";
    let (s, _, body) = call(&i.app, req("POST", uri, &i.bob, forecast(false))).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["content"].as_str()),
        (Some("done"), Some("sunny"))
    );

    // Only installed apps, only declared tools, only valid arguments.
    let (s, _, _) = call(&i.app, req("POST", uri, &i.ada, forecast(false))).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "Ada did not install it");
    let other = json!({"tool": "delete_everything", "args": {}});
    assert_eq!(
        call(&i.app, req("POST", uri, &i.bob, other)).await.0,
        StatusCode::NOT_FOUND
    );
    let bad = json!({"tool": "forecast", "args": {"place": 3}});
    assert_eq!(
        call(&i.app, req("POST", uri, &i.bob, bad)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // App tools appear in Settings → Permissions, and their rules apply to the interface too.
    let (_, _, tools) = call(&i.app, get("/api/v1/tools", &i.bob)).await;
    assert!(tools.contains("app_weather_forecast"), "{tools}");
    let policy = "/api/v1/tools/app_weather_forecast/policy";
    let (s, _, body) = call(&i.app, req("PUT", policy, &i.bob, json!({"decision": "ask"}))).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let (_, _, body) = call(&i.app, req("POST", uri, &i.bob, forecast(false))).await;
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["status"], "confirm");
    assert_eq!(v["title"], "Weather: Forecast");
    assert!(v.get("content").is_none(), "nothing ran before the confirmation");
    let (_, _, body) = call(&i.app, req("POST", uri, &i.bob, forecast(true))).await;
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["status"], "done");
    call(&i.app, req("PUT", policy, &i.bob, json!({"decision": "deny"}))).await;
    let (s, _, _) = call(&i.app, req("POST", uri, &i.bob, forecast(true))).await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "a denied tool stays denied, confirmed or not"
    );

    // Calls are audited without their arguments.
    let audited: Vec<(String, Value)> = sqlx::query_as(
        "SELECT outcome, metadata FROM audit_log WHERE action = 'app.tool_called' ORDER BY created_at",
    )
    .fetch_all(i.db.system())
    .await
    .unwrap();
    assert_eq!(audited.len(), 2);
    assert_eq!(audited[0].1["summary"], "forecast");
    assert!(!audited[0].1.to_string().contains("Lyon"));

    // A disabled app has no callable tools.
    let (s, _, _) = call(&i.app, req("DELETE", policy, &i.bob, Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    let flags = json!({"enabled": false});
    let (s, _, body) = call(
        &i.app,
        req("PATCH", "/api/v1/apps/org.example.weather", &i.bob, flags),
    )
    .await;
    assert!(s.is_success(), "{body}");
    let (s, _, _) = call(&i.app, req("POST", uri, &i.bob, forecast(true))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

/// The real example app, when it was built (`make apps-examples`): its tools work end to end.
#[tokio::test]
async fn the_habits_example_runs_through_the_api() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/apps/dist/habits.bragnan");
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("skipped: {} not built", path.display());
        return;
    };
    // Re-sign the example with a key this instance trusts.
    let pkg = bragnan_apps::package::read(&bytes).unwrap();
    let dir = std::env::temp_dir().join(format!("bragnan-habits-{}", uuid::Uuid::now_v7()));
    for (name, data) in &pkg.files {
        if name.starts_with("META/") {
            continue;
        }
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
    let (key, public_key) = bragnan_apps::package::generate_key().unwrap();
    let (signed, checksum) = {
        let (b, p) = bragnan_apps::package::build(&dir, Some(&key)).unwrap();
        (b, p.checksum)
    };
    std::fs::remove_dir_all(&dir).unwrap();
    let i = instance(&public_key).await;
    assert_eq!(call(&i.app, upload(&i.ada, signed)).await.0, StatusCode::CREATED);
    let all = list(&i, &i.bob).await["apps"][0]["latest"]["permissions"].clone();
    let install = json!({"checksum": checksum, "accepted_permissions": all});
    let (s, _, body) = call(&i.app, req("POST", "/api/v1/apps/install", &i.bob, install)).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");

    let uri = "/api/v1/apps/org.bragnan.examples.habits/call";
    let log = json!({"tool": "log_habit", "args": {"habit": "Read"}});
    let (s, _, body) = call(&i.app, req("POST", uri, &i.bob, log)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(body.contains("Read done on"), "{body}");
    let summary = json!({"tool": "habit_summary", "args": {}});
    let (s, _, body) = call(&i.app, req("POST", uri, &i.bob, summary)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    let content: Value = serde_json::from_str(v["content"].as_str().unwrap()).unwrap();
    assert_eq!(content["habits"][0]["streak"], 1, "{content}");
}
