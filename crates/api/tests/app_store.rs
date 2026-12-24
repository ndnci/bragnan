// The test answers of the model, in French. cspell:ignore Envoie liste ailleurs manquant
// cspell:ignore Fevil
//! The Apps screen (ADR-0065) against a local catalog: one list with the right action per card,
//! who may bring apps onto the instance, members' requests, updates from the catalog, Bragnan
//! version ranges, publishing a draft, and proof that what one person installs never reaches
//! another (data, secrets, permissions, tools).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_apps::fake_registry::FakeRegistry;
use bragnan_apps::review::{self, Finding, Review, Severity, State, Topic};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Scope, sqlx};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";

type Who = (String, String);

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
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

const MODULE: &str = r#"(module
  (memory (export "memory") 1)
  (data (i32.const 0) "{\"content\":\"done\",\"summary\":\"done\"}")
  (global $bump (mut i32) (i32.const 4096))
  (func (export "bragnan_alloc") (param $len i32) (result i32)
    (local $p i32) (local.set $p (global.get $bump))
    (global.set $bump (i32.add (global.get $bump) (local.get $len))) (local.get $p))
  (func (export "bragnan_call") (param i32 i32) (result i64) (i64.const 36)))"#;

/// A signed schema 2 package: a small app with its own data, a secret and one tool.
fn package(id: &str, version: &str, bragnan: &str, key: &str) -> Vec<u8> {
    package_with(id, version, bragnan, key, |_| ())
}

fn package_with(id: &str, version: &str, bragnan: &str, key: &str, edit: impl Fn(&mut Value)) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("bragnan-store-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("migrations")).unwrap();
    std::fs::create_dir_all(dir.join("screenshots")).unwrap();
    let short = id.rsplit('.').next().unwrap();
    let mut manifest = json!({
        "schema": 2, "kind": "app", "id": id, "version": version, "api": "^1", "bragnan": bragnan,
        "categories": ["productivity"],
        "name": {"en": format!("{short} app")},
        "description": {"en": "Keeps a list of things."},
        "author": {"name": "Example", "url": "https://example.org"},
        "license": "MIT", "icon": "icon.svg", "changelog": "CHANGELOG.md",
        "permissions": {
            "network": ["api.example.org"], "storage": {"max_mb": 2},
            "secrets": [{"name": "token", "label": {"en": "API token"}}]
        },
        "module": "app.wasm",
        "tools": [{"name": "add", "title": {"en": "Add"}, "description": "Adds a thing.",
                   "parameters": {"type": "object", "properties": {}}, "effect": "write"}],
        "migrations": ["migrations/0001_items.sql"],
        "screenshots": ["screenshots/list.png"]
    });
    edit(&mut manifest);
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
    std::fs::write(dir.join("app.wasm"), wat::parse_str(MODULE).unwrap()).unwrap();
    std::fs::write(dir.join("icon.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    std::fs::write(dir.join("screenshots/list.png"), b"\x89PNG\r\n\x1a\nshot").unwrap();
    std::fs::write(
        dir.join("README.md"),
        format!("# {short}\n\nKeeps a list of things.\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("CHANGELOG.md"),
        format!("## {version}\n\n- Notes of {version}\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("migrations/0001_items.sql"),
        "CREATE TABLE items(name TEXT);",
    )
    .unwrap();
    let (bytes, _) = bragnan_apps::package::build(&dir, Some(key)).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    bytes
}

struct Instance {
    db: bragnan_db::Db,
    app: Router,
    ada: Who,
    bob: Who,
    data: PathBuf,
}

async fn instance(fake: &FakeRegistry) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-store-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let (url, key) = (fake.url.clone(), fake.public_key.clone());
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
        "BRAGNAN_APP_REGISTRY_URL" => Some(url.clone()),
        "BRAGNAN_APP_REGISTRY_PUBLIC_KEY" => Some(key.clone()),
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
    let res = app
        .clone()
        .oneshot(public(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "UTC" }),
        ))
        .await
        .unwrap();
    let ada = cookies(res.headers());
    let (_, inv) = call(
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
    let res = app
        .clone()
        .oneshot(public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "fr", "timezone": "UTC" }),
        ))
        .await
        .unwrap();
    let bob = cookies(res.headers());
    Instance {
        db,
        app,
        ada,
        bob,
        data: storage.join("apps"),
    }
}

async fn store(i: &Instance, who: &Who, query: &str) -> Value {
    let (s, v) = call(&i.app, get(&format!("/api/v1/apps/store{query}"), who)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

fn card<'a>(list: &'a Value, app_id: &str) -> &'a Value {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["app_id"] == app_id)
        .unwrap_or_else(|| panic!("{app_id} in {list}"))
}

async fn page(i: &Instance, who: &Who, app_id: &str) -> Value {
    let (s, v) = call(&i.app, get(&format!("/api/v1/apps/store/{app_id}"), who)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

async fn install(i: &Instance, who: &Who, app_id: &str) -> (StatusCode, Value) {
    let permissions = page(i, who, app_id).await["permissions"].clone();
    call(
        &i.app,
        req(
            "POST",
            &format!("/api/v1/apps/store/{app_id}/install"),
            who,
            json!({ "accepted_permissions": permissions }),
        ),
    )
    .await
}

fn field_code(v: &Value) -> String {
    v["fields"][0]["code"].as_str().unwrap_or_default().to_owned()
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
async fn members_install_only_when_allowed_and_within_the_limit() {
    let key = bragnan_apps::package::generate_key().unwrap().0;
    let fake = FakeRegistry::start(vec![
        package("org.example.lists", "1.0.0", ">=0.1", &key),
        package("org.example.budget", "1.0.0", ">=0.1", &key),
        package("org.example.notes", "1.0.0", ">=0.1", &key),
    ])
    .await;
    let i = instance(&fake).await;

    // By default only administrators install: a member asks instead.
    let bob = store(&i, &i.bob, "").await;
    assert_eq!(bob["catalog"]["configured"], true);
    assert_eq!(bob["policy"]["may_install"], false);
    assert_eq!(card(&bob, "org.example.lists")["actions"], json!(["request"]));
    let (s, v) = install(&i, &i.bob, "org.example.lists").await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "members_cannot_install")
    );

    let (s, v) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/store/org.example.lists/request",
            &i.bob,
            json!({"note": "For the groceries"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (s, v) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/store/org.example.lists/request",
            &i.bob,
            json!({}),
        ),
    )
    .await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "already_requested")
    );
    assert_eq!(
        card(&store(&i, &i.bob, "").await, "org.example.lists")["actions"],
        json!(["requested"])
    );
    let ada = store(&i, &i.ada, "").await;
    assert_eq!(card(&ada, "org.example.lists")["requests"], 1);
    assert_eq!(card(&ada, "org.example.lists")["actions"], json!(["install"]));
    let admin_page = page(&i, &i.ada, "org.example.lists").await;
    // Permissions name tools by their titles, read from the catalog before the app is here.
    assert_eq!(admin_page["tool_titles"]["add"]["en"], "Add");
    assert_eq!(admin_page["requests"][0]["note"], "For the groceries");
    assert_eq!(admin_page["requests"][0]["user_name"], "Bob");
    assert_eq!(page(&i, &i.bob, "org.example.lists").await["requests"], json!([]));
    let ada_scope = scope_of(&i.db, "ada@example.test").await;
    let asked: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = 'apps.request'")
            .bind(ada_scope.user_id)
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert_eq!(asked, 1, "administrators are told");

    // An administrator installs it: the request is settled and Bob is told; Bob may now install
    // it for himself, since it is on the instance.
    let (s, v) = install(&i, &i.ada, "org.example.lists").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let waits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE kind = 'apps.request' AND read_at IS NULL",
    )
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(waits, 0, "nobody else has to answer");
    let bob_scope = scope_of(&i.db, "bob@example.test").await;
    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = 'apps.request_settled'",
    )
    .bind(bob_scope.user_id)
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(told, 1);
    let bob = store(&i, &i.bob, "").await;
    let lists = card(&bob, "org.example.lists");
    assert_eq!(
        (lists["on_instance"].clone(), lists["actions"].clone()),
        (json!(true), json!(["install"]))
    );
    assert!(lists["installed"].is_null(), "Ada's install is hers");

    // Members may bring apps once allowed, up to the limit.
    let (s, v) = call(
        &i.app,
        req(
            "PUT",
            "/api/v1/admin/apps/policy",
            &i.bob,
            json!({"members_install": true, "member_limit": 1}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    let (s, v) = call(
        &i.app,
        req(
            "PUT",
            "/api/v1/admin/apps/policy",
            &i.ada,
            json!({"members_install": true, "member_limit": 1}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(store(&i, &i.bob, "").await["policy"]["may_install"], true);
    let (s, v) = install(&i, &i.bob, "org.example.budget").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let bob = store(&i, &i.bob, "").await;
    assert_eq!(bob["policy"]["member_apps"], 1);
    assert_eq!(bob["policy"]["may_install"], false);
    assert_eq!(card(&bob, "org.example.notes")["actions"], json!(["request"]));
    let (s, v) = install(&i, &i.bob, "org.example.notes").await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "member_app_limit")
    );
    // An app already on the instance is not one more app.
    let (s, v) = install(&i, &i.bob, "org.example.lists").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");

    // The database itself refuses a member's download past the limit, whoever calls it.
    let mut tx = i.db.scoped(bob_scope).await.unwrap();
    let err = sqlx::query_scalar::<_, bool>(
        "SELECT app_member_add_package(repeat('a', 64), 'org.example.sneaky', '1.0.0', '{}'::jsonb, 'k', 'http://x/', '\\x00'::bytea, 1)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap_err();
    assert!(err.to_string().contains("member_app_limit"), "{err}");
    drop(tx);

    // Filters: installed, then search and category.
    let mine = store(&i, &i.bob, "?filter=installed").await;
    let ids: Vec<&str> = mine["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["app_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&"org.example.budget") && ids.contains(&"org.example.lists"));
    let found = store(&i, &i.bob, "?q=notes").await;
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    let none = store(&i, &i.bob, "?category=finance").await;
    assert_eq!(none["items"], json!([]));
}

#[tokio::test]
async fn an_app_one_person_installs_never_reaches_another() {
    let key = bragnan_apps::package::generate_key().unwrap().0;
    let fake = FakeRegistry::start(vec![package("org.example.lists", "1.0.0", ">=0.1", &key)]).await;
    let i = instance(&fake).await;
    let ada = scope_of(&i.db, "ada@example.test").await;
    let bob = scope_of(&i.db, "bob@example.test").await;
    let data_of = |s: Scope| {
        i.data
            .join(s.tenant_id.to_string())
            .join(s.user_id.to_string())
            .join("org.example.lists/data.sqlite")
    };

    let (s, v) = install(&i, &i.ada, "org.example.lists").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let (s, v) = call(
        &i.app,
        req(
            "PUT",
            "/api/v1/apps/org.example.lists/secrets/token",
            &i.ada,
            json!({"value": "ada-secret-value"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert!(data_of(ada).exists());

    // Bob: no install, no data, no secret, no tool, nothing to change.
    assert!(card(&store(&i, &i.bob, "").await, "org.example.lists")["installed"].is_null());
    assert!(!data_of(bob).exists());
    let runnable = bragnan_apps::catalog::runnable(&i.db, bob).await.unwrap();
    assert!(
        runnable.is_empty(),
        "Bob's assistant gets none of Ada's app tools"
    );
    assert_eq!(
        bragnan_apps::catalog::runnable(&i.db, ada).await.unwrap().len(),
        1
    );
    let (s, _) = call(
        &i.app,
        req(
            "PUT",
            "/api/v1/apps/org.example.lists/secrets/token",
            &i.bob,
            json!({"value": "x"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(
        &i.app,
        req(
            "PATCH",
            "/api/v1/apps/org.example.lists",
            &i.bob,
            json!({"enabled": false}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/org.example.lists/call",
            &i.bob,
            json!({"tool": "add", "args": {}}),
        ),
    )
    .await;
    assert!(s.is_client_error(), "{s}");
    let mut tx = i.db.scoped(bob).await.unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM app_secrets")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let installs: i64 = sqlx::query_scalar("SELECT count(*) FROM app_installs")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        (seen, installs),
        (0, 0),
        "row-level security hides Ada's rows from Bob"
    );
    drop(tx);

    // Bob installs it too: his own data file, his own permissions, no secret.
    let (s, v) = install(&i, &i.bob, "org.example.lists").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert!(data_of(bob).exists());
    assert_ne!(data_of(ada), data_of(bob));
    let (_, apps) = call(&i.app, get("/api/v1/apps", &i.bob)).await;
    let mine = &apps["apps"][0]["installed"];
    assert_eq!(mine["secrets"][0]["set"], false, "Ada's secret is not Bob's");

    // Ada turns it off, then removes it with its data: Bob's install, data and tools stay.
    let (s, _) = call(
        &i.app,
        req(
            "PATCH",
            "/api/v1/apps/org.example.lists",
            &i.ada,
            json!({"enabled": false}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(
        card(&store(&i, &i.bob, "").await, "org.example.lists")["enabled"],
        true
    );
    assert_eq!(
        bragnan_apps::catalog::runnable(&i.db, bob).await.unwrap().len(),
        1
    );
    let (s, _) = call(
        &i.app,
        req(
            "DELETE",
            "/api/v1/apps/org.example.lists?erase_data=true",
            &i.ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(!data_of(ada).exists());
    assert!(data_of(bob).exists());
    assert_eq!(
        card(&store(&i, &i.bob, "").await, "org.example.lists")["installed"],
        "1.0.0"
    );
}

#[tokio::test]
async fn updates_come_from_the_catalog_and_versions_must_fit_this_bragnan() {
    let key = bragnan_apps::package::generate_key().unwrap().0;
    let fake = FakeRegistry::start(vec![
        package("org.example.lists", "1.0.0", ">=0.1", &key),
        package("org.example.future", "1.0.0", ">=99", &key),
    ])
    .await;
    let i = instance(&fake).await;

    // A version made for another Bragnan is shown, never installed.
    let list = store(&i, &i.ada, "").await;
    let future = card(&list, "org.example.future");
    assert_eq!(
        (future["compatible"].clone(), future["actions"].clone()),
        (json!(false), json!([]))
    );
    let (s, v) = install(&i, &i.ada, "org.example.future").await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "incompatible")
    );

    // The page names the version Install brings, and only until it is installed.
    assert_eq!(page(&i, &i.ada, "org.example.lists").await["installs"], "1.0.0");
    let (s, v) = install(&i, &i.ada, "org.example.lists").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert_eq!(
        card(&store(&i, &i.ada, "").await, "org.example.lists")["actions"],
        json!(["disable"])
    );
    assert_eq!(
        page(&i, &i.ada, "org.example.lists").await["installs"],
        Value::Null
    );

    // A newer version in the catalog: the card offers the update, the page says what changed.
    fake.add(package("org.example.lists", "1.1.0", ">=0.1", &key));
    let list = store(&i, &i.ada, "?filter=updates").await;
    let lists = card(&list, "org.example.lists");
    assert_eq!(lists["update"], "1.1.0");
    assert_eq!(lists["actions"], json!(["update", "disable"]));
    let p = page(&i, &i.ada, "org.example.lists").await;
    assert_eq!(p["versions"][0]["version"], "1.1.0");
    assert_eq!(p["versions"][0]["changelog"], "- Notes of 1.1.0");
    assert!(p["readme"].as_str().unwrap().starts_with("# lists"));
    assert_eq!(p["screenshot_urls"].as_array().unwrap().len(), 1);
    let (s, v) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/store/org.example.lists/update",
            &i.ada,
            json!({"accepted_permissions": []}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let lists = card(&store(&i, &i.ada, "").await, "org.example.lists").clone();
    assert_eq!(
        (lists["installed"].clone(), lists["update"].clone()),
        (json!("1.1.0"), Value::Null)
    );

    // A newer version that needs another Bragnan is not offered.
    fake.add(package("org.example.lists", "2.0.0", ">=99", &key));
    assert!(card(&store(&i, &i.ada, "").await, "org.example.lists")["update"].is_null());

    // Pictures come through the instance, from the catalog only.
    let icon = card(&store(&i, &i.ada, "").await, "org.example.future")["icon_url"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = i.app.clone().oneshot(get(&icon, &i.ada)).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "image/svg+xml");
    let res = i
        .app
        .clone()
        .oneshot(get(
            "/api/v1/apps/store/media?path=https%3A%2F%2Fevil.example%2Fx.png",
            &i.ada,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_draft_is_published_to_the_catalog_only_when_confirmed() {
    let fake = FakeRegistry::start(vec![]).await;
    let i = instance(&fake).await;
    let bob = scope_of(&i.db, "bob@example.test").await;
    let manifest = json!({
        "schema": 2, "kind": "app", "id": "org.example.tally", "version": "1.0.0", "api": "^1",
        "bragnan": ">=0.1", "categories": ["utilities"],
        "name": {"en": "Tally"}, "description": {"en": "Counts things."},
        "author": {"name": "Bob", "url": "https://example.org/bob"}, "license": "MIT",
        "ui": {"entry": "ui/index.html"}
    });
    let mut files = std::collections::BTreeMap::new();
    files.insert("manifest.json".to_string(), Some(manifest.to_string()));
    files.insert("ui/index.html".into(), Some("<p>Tally</p>".into()));
    files.insert("README.md".into(), Some("# Tally\n\nCounts things.\n".into()));
    files.insert("LICENSE".into(), Some("MIT".into()));
    let d = bragnan_apps::drafts::write(&i.db, bob, None, files)
        .await
        .unwrap();
    let shots = vec![(
        "screenshots/main.png".to_string(),
        b"\x89PNG\r\n\x1a\nshot".to_vec(),
    )];
    let (bytes, _) = bragnan_apps::drafts::assemble(&d, None, &shots).unwrap();
    let report = bragnan_apps::drafts::BuildReport {
        revision: d.revision,
        status: "passed".into(),
        stage: "done".into(),
        tests: None,
        log: None,
        checks: Vec::new(),
        screenshots: vec!["screenshots/main.png".into()],
        notes: Vec::new(),
        at: time::OffsetDateTime::now_utc(),
    };
    assert!(
        bragnan_apps::drafts::save_build(&i.db, bob, d.id, &report, Some(&bytes))
            .await
            .unwrap()
    );

    // Its security is reviewed first (ADR-0115): not without one, nor while something critical is found.
    let uri = format!("/api/v1/apps/drafts/{}/publish", d.id);
    let review = |severity: Option<Severity>| Review {
        findings: severity
            .map(|severity| Finding {
                severity,
                topic: Topic::Network,
                path: Some("ui/index.html".into()),
                line: Some(1),
                code: None,
                detail: "Envoie le compte ailleurs.".into(),
                english: "Sends the count elsewhere.".into(),
            })
            .into_iter()
            .collect(),
        files: 3,
        ..Review::new(d.revision, State::Done)
    };
    let (s, v) = call(&i.app, req("POST", &uri, &i.bob, json!({"confirm": true}))).await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "review_needed")
    );
    let start = format!("/api/v1/apps/drafts/{}/review", d.id);
    let (s, v) = call(&i.app, req("POST", &start, &i.ada, json!({}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    let (s, v) = call(&i.app, req("POST", &start, &i.bob, json!({}))).await;
    assert_eq!(
        (s, &v["review"]["state"]),
        (StatusCode::ACCEPTED, &json!("running")),
        "{v}"
    );
    let (_, v) = call(&i.app, req("POST", &uri, &i.bob, json!({"confirm": true}))).await;
    assert_eq!(field_code(&v), "review_running");
    review::save(&i.db, bob, d.id, &review(Some(Severity::Critical)))
        .await
        .unwrap();
    let (_, v) = call(&i.app, req("POST", &uri, &i.bob, json!({"confirm": true}))).await;
    assert_eq!(field_code(&v), "review_critical");
    assert!(fake.publications().is_empty());
    review::save(&i.db, bob, d.id, &review(Some(Severity::Medium)))
        .await
        .unwrap();
    let (_, v) = call(&i.app, get(&format!("/api/v1/apps/drafts/{}", d.id), &i.bob)).await;
    assert_eq!(v["review"]["blocks"], false);
    assert_eq!(v["review"]["findings"][0]["detail"], "Envoie le compte ailleurs.");

    // Publishing is for administrators until one opens it to everyone (ADR-0077).
    let list = store(&i, &i.bob, "").await;
    assert_eq!(card(&list, "org.example.tally")["actions"], json!([]));
    assert_eq!(list["policy"]["may_publish"], false);
    let (s, v) = call(&i.app, req("POST", &uri, &i.bob, json!({"confirm": true}))).await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "publishing_admins_only")
    );
    let open = json!({"members_install": false, "member_limit": 10, "publishers": "everyone"});
    let (s, v) = call(
        &i.app,
        req("PUT", "/api/v1/admin/apps/policy", &i.bob, open.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    let (s, v) = call(&i.app, req("PUT", "/api/v1/admin/apps/policy", &i.ada, open)).await;
    assert_eq!((s, &v["publishers"]), (StatusCode::OK, &json!("everyone")), "{v}");
    let list = store(&i, &i.bob, "").await;
    assert_eq!(card(&list, "org.example.tally")["actions"], json!(["publish"]));
    assert!(
        store(&i, &i.ada, "").await["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["app_id"] != "org.example.tally"),
        "a draft is its author's alone"
    );

    let (s, v) = call(&i.app, req("POST", &uri, &i.bob, json!({"confirm": false}))).await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "required")
    );
    assert!(fake.publications().is_empty());
    let (s, v) = call(&i.app, req("POST", &uri, &i.ada, json!({"confirm": true}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    // Only a license that exists; the draft takes the one chosen here and stays built.
    let (s, v) = call(
        &i.app,
        req(
            "POST",
            &uri,
            &i.bob,
            json!({"confirm": true, "license": "whatever"}),
        ),
    )
    .await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "invalid_license")
    );
    assert!(fake.publications().is_empty());
    let (s, v) = call(
        &i.app,
        req(
            "POST",
            &uri,
            &i.bob,
            json!({"confirm": true, "notes": "Try it", "license": "Apache-2.0"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (_, draft) = call(&i.app, get(&format!("/api/v1/apps/drafts/{}", d.id), &i.bob)).await;
    assert_eq!(
        (&draft["license"], &draft["built"], &draft["revision"]),
        (&json!("Apache-2.0"), &json!(true), &json!(2)),
        "{draft}"
    );
    assert_eq!(v["status"], "pending");
    let sent = fake.publications();
    let (remote_id, p) = sent.iter().next().unwrap();
    assert_eq!(
        (p.app_id.as_str(), p.notes.as_str()),
        ("org.example.tally", "Try it")
    );
    // The catalog's reviewers read what was found, in English. Another license changed nothing of it.
    assert_eq!(
        p.review,
        Some(json!({"files": 3, "findings": [{
            "severity": "medium", "topic": "network", "path": "ui/index.html", "line": 1,
            "detail": "Sends the count elsewhere."
        }]}))
    );
    assert_eq!(
        card(&store(&i, &i.bob, "").await, "org.example.tally")["actions"],
        json!(["in_review"])
    );

    // The catalog's reviewers refuse it; the person sees why when they look again.
    fake.decide(remote_id, false, Some("Add a screenshot of the counter."));
    sqlx::query("UPDATE app_publications SET checked_at = now() - interval '5 minutes'")
        .execute(i.db.system())
        .await
        .unwrap();
    let (s, v) = call(&i.app, get("/api/v1/apps/publications", &i.bob)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v[0]["status"], "refused");
    assert_eq!(v[0]["reason"], "Add a screenshot of the counter.");
    assert_eq!(
        card(&store(&i, &i.bob, "").await, "org.example.tally")["actions"],
        json!(["publish"])
    );
    // They are told too, in their language, with the reason.
    let told: Vec<(String, String)> = sqlx::query_as(
        "SELECT title, body FROM notifications WHERE user_id = $1 AND kind = 'apps.publication_settled'",
    )
    .bind(bob.user_id)
    .fetch_all(i.db.system())
    .await
    .unwrap();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].0.contains("Tally 1.0.0 n’a pas été"), "{told:?}");
    assert!(told[0].1.contains("Add a screenshot of the counter."), "{told:?}");
    let (_, ada_sees) = call(&i.app, get("/api/v1/apps/publications", &i.ada)).await;
    assert_eq!(ada_sees, json!([]));

    // Quotas: three a day per person, ten for the instance; the refused one counts.
    let ada = scope_of(&i.db, "ada@example.test").await;
    let past = |who: Scope, n: i64, status: &'static str| {
        let db = i.db.clone();
        async move {
            sqlx::query(
                "INSERT INTO app_publications (id, tenant_id, user_id, app_id, version, registry, remote_id, status)
                 SELECT gen_random_uuid(), $1, $2, 'org.example.other', '1.0.0', 'test', 'r' || g, $3
                 FROM generate_series(1, $4) g",
            )
            .bind(who.tenant_id)
            .bind(who.user_id)
            .bind(status)
            .bind(n)
            .execute(db.system())
            .await
            .unwrap();
        }
    };
    let publish = || call(&i.app, req("POST", &uri, &i.bob, json!({"confirm": true})));
    past(bob, 2, "accepted").await;
    let (s, v) = publish().await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::TOO_MANY_REQUESTS, "person_daily_limit")
    );
    assert!(v["title"].as_str().unwrap().contains("possible after"), "{v}");
    assert_eq!(fake.publications().len(), 1, "nothing more reached the catalog");
    sqlx::query("UPDATE app_publications SET created_at = now() - interval '25 hours'")
        .execute(i.db.system())
        .await
        .unwrap();
    past(ada, 10, "accepted").await;
    let (s, v) = publish().await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::TOO_MANY_REQUESTS, "instance_daily_limit")
    );
    sqlx::query("UPDATE app_publications SET created_at = now() - interval '25 hours'")
        .execute(i.db.system())
        .await
        .unwrap();
    past(bob, 3, "pending").await;
    let (s, v) = publish().await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::TOO_MANY_REQUESTS, "person_pending_limit")
    );

    // Closed to everyone: administrators too.
    let closed = json!({"members_install": false, "member_limit": 10, "publishers": "nobody"});
    let (s, _) = call(&i.app, req("PUT", "/api/v1/admin/apps/policy", &i.ada, closed)).await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = publish().await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "publishing_off")
    );
}

#[tokio::test]
async fn a_catalog_that_does_not_answer_is_not_an_app_that_is_gone() {
    let key = bragnan_apps::package::generate_key().unwrap().0;
    let fake = FakeRegistry::start(vec![package("org.example.lists", "1.0.0", ">=0.1", &key)]).await;
    let i = instance(&fake).await;
    let uri = "/api/v1/apps/store/org.example.lists";

    fake.down_for(2);
    let (s, v) = call(&i.app, get(uri, &i.ada)).await;
    assert_eq!(
        (s, field_code(&v).as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, "catalog_unreachable"),
        "{v}"
    );
    let (s, v) = call(&i.app, get("/api/v1/apps/store/org.example.none", &i.ada)).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");

    let found = page(&i, &i.ada, "org.example.lists").await;
    assert_eq!(found["catalog_error"], Value::Null);
    let shot = "/api/v1/apps/store/media?path=v1/apps/org.example.lists/media/1.0.0/screenshots/list.png";
    fake.down_for(2);
    let (s, v) = call(&i.app, get(shot, &i.ada)).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    let (s, _) = call(&i.app, get(shot, &i.ada)).await;
    assert_eq!(s, StatusCode::OK);

    // Once the instance has it, its page needs no catalog; it says that it could not be read.
    let (s, v) = install(&i, &i.ada, "org.example.lists").await;
    assert!(s.is_success(), "{v}");
    // Two questions, each asked twice: the app, and whether another one took its place.
    fake.down_for(4);
    let mine = page(&i, &i.ada, "org.example.lists").await;
    assert_eq!(mine["catalog_error"], "unreachable");
}

#[tokio::test]
async fn authors_are_told_of_a_decision_and_a_silent_catalog_is_left_alone() {
    use bragnan_apps::{
        market::check_publications,
        remote::{Catalog, InstanceSigner},
    };
    let fake = FakeRegistry::start(vec![]).await;
    let i = instance(&fake).await;
    let bob = scope_of(&i.db, "bob@example.test").await;
    let source = bragnan_core::config::RegistrySource {
        url: fake.url.clone(),
        public_key: fake.public_key.clone(),
    };
    let catalog = || Catalog {
        source: &source,
        production: false,
    };
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let identity = bragnan_identity::pairing::identity(&i.db, &envelope)
        .await
        .unwrap();
    let sign = |m: &[u8]| identity.sign(m);
    let signer = InstanceSigner {
        public_key: identity.public_key(),
        sign: &sign,
    };
    let key = bragnan_apps::package::generate_key().unwrap().0;
    let mut remote = Vec::new();
    for id in ["org.example.first", "org.example.second"] {
        let p = catalog()
            .publish(&signer, &package(id, "1.0.0", ">=0.1", &key), "", None)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO app_publications (id, tenant_id, user_id, app_id, version, registry, remote_id, status)
             VALUES (gen_random_uuid(), $1, $2, $3, '1.0.0', $4, $5, 'pending')",
        )
        .bind(bob.tenant_id)
        .bind(bob.user_id)
        .bind(id)
        .bind(&source.url)
        .bind(&p.id)
        .execute(i.db.system())
        .await
        .unwrap();
        remote.push(p.id);
    }
    let later = || async {
        sqlx::query("UPDATE app_publications SET checked_at = now() - interval '6 minutes'")
            .execute(i.db.system())
            .await
            .unwrap();
    };
    let told = || async {
        sqlx::query_scalar::<_, String>(
            "SELECT title FROM notifications WHERE user_id = $1 AND kind = 'apps.publication_settled'
             ORDER BY created_at",
        )
        .bind(bob.user_id)
        .fetch_all(i.db.system())
        .await
        .unwrap()
    };

    // Just sent: not asked yet. Later, asked, and nothing to say while nobody decided.
    fake.take_seen();
    assert_eq!(check_publications(&i.db, catalog(), &signer).await.unwrap(), 0);
    assert!(fake.take_seen().is_empty());
    later().await;
    assert_eq!(check_publications(&i.db, catalog(), &signer).await.unwrap(), 0);
    assert_eq!(fake.take_seen().len(), 2);
    assert!(told().await.is_empty());

    // Accepted: told once, however often it is looked at.
    fake.decide(&remote[0], true, None);
    later().await;
    assert_eq!(check_publications(&i.db, catalog(), &signer).await.unwrap(), 1);
    later().await;
    assert_eq!(check_publications(&i.db, catalog(), &signer).await.unwrap(), 0);
    let titles = told().await;
    assert_eq!(titles.len(), 1, "{titles:?}");
    assert!(titles[0].contains("org.example.first 1.0.0"), "{titles:?}");

    // A catalog that never answers: a limited number of looks, one publication and two requests each,
    // then none at all, even long after.
    fake.take_seen();
    fake.down_for(usize::MAX);
    let mut looks = 0;
    for _ in 0..30 {
        later().await;
        sqlx::query("UPDATE tries SET next_at = now() - interval '1 second' WHERE next_at IS NOT NULL")
            .execute(i.db.system())
            .await
            .unwrap();
        check_publications(&i.db, catalog(), &signer).await.unwrap();
        looks += usize::from(!fake.take_seen().is_empty());
    }
    assert_eq!(looks, 9);
    let stopped = bragnan_db::tries::stopped(i.db.system()).await.unwrap();
    assert_eq!(
        stopped.iter().map(|t| t.kind.as_str()).collect::<Vec<_>>(),
        ["publications"]
    );

    // An administrator tries again from Health: it goes on where it was.
    fake.down_for(0);
    fake.decide(&remote[1], false, Some("No README."));
    bragnan_db::tries::forget_all(i.db.system()).await.unwrap();
    later().await;
    assert_eq!(check_publications(&i.db, catalog(), &signer).await.unwrap(), 1);
    assert_eq!(told().await.len(), 2);
}

#[tokio::test]
async fn an_app_that_changes_its_name_keeps_its_data_and_its_secrets() {
    let key = bragnan_apps::package::generate_key().unwrap().0;
    let other = bragnan_apps::package::generate_key().unwrap().0;
    let old = "org.example.lists";
    let fake = FakeRegistry::start(vec![package(old, "1.0.0", ">=0.1", &key)]).await;
    let i = instance(&fake).await;
    assert_eq!(install(&i, &i.ada, old).await.0, StatusCode::NO_CONTENT);
    let (s, v) = call(
        &i.app,
        req(
            "PUT",
            &format!("/api/v1/apps/{old}/secrets/token"),
            &i.ada,
            json!({"value": "kept"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let ada = scope_of(&i.db, "ada@example.test").await;
    let folder = |id: &str| {
        i.data
            .join(ada.tenant_id.to_string())
            .join(ada.user_id.to_string())
            .join(id)
    };
    let db = rusqlite_of(&folder(old));
    db.execute("INSERT INTO items VALUES ('bread')", []).unwrap();
    drop(db);

    // Somebody else's app that claims to replace it: neither proposed nor accepted.
    fake.add(package_with("com.thief.lists", "9.0.0", ">=0.1", &other, |m| {
        m["replaces"] = json!(old);
    }));
    let shown = page(&i, &i.ada, old).await;
    assert_eq!(shown["item"]["replaced_by"], Value::Null, "{shown}");

    // Its publisher gives it another name, with one more permission.
    let new = "com.example.lists";
    fake.add(package_with(new, "1.1.0", ">=0.1", &key, |m| {
        m["replaces"] = json!(old);
        m["permissions"]["notifications"] = json!(true);
    }));
    let shown = page(&i, &i.ada, old).await;
    assert_eq!(
        (&shown["item"]["replaced_by"], &shown["item"]["update"]),
        (&json!(new), &json!("1.1.0"))
    );
    assert_eq!(shown["new_permissions"], json!(["notifications"]));
    assert_eq!(shown["versions"][0]["changelog"], "- Notes of 1.1.0");
    let update = |accepted: Value| {
        req(
            "POST",
            &format!("/api/v1/apps/store/{old}/update"),
            &i.ada,
            json!({ "accepted_permissions": accepted }),
        )
    };
    let (s, _) = call(&i.app, update(json!([]))).await;
    assert_eq!(s, StatusCode::CONFLICT, "what it asks for more is accepted first");
    assert!(folder(old).join("data.sqlite").exists(), "nothing moved");
    let (s, v) = call(&i.app, update(json!(["notifications"]))).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");

    // One app, under its new name, with what it had.
    let list = store(&i, &i.ada, "?filter=installed").await;
    let ids: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["app_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [new]);
    assert!(!folder(old).exists());
    let kept: String = rusqlite_of(&folder(new))
        .query_row("SELECT name FROM items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, "bread");
    let secrets: Vec<(String, String)> = sqlx::query_as("SELECT app_id, name FROM app_secrets")
        .fetch_all(i.db.system())
        .await
        .unwrap();
    assert_eq!(secrets, [(new.to_owned(), "token".to_owned())]);
    // The former name is not offered beside it.
    let all = store(&i, &i.bob, "").await;
    assert!(
        all["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["app_id"] != old),
        "{all}"
    );
}

fn rusqlite_of(folder: &std::path::Path) -> rusqlite::Connection {
    rusqlite::Connection::open(folder.join("data.sqlite")).unwrap()
}

#[tokio::test]
async fn people_are_told_once_of_a_new_version_and_a_silent_catalog_is_left_alone() {
    use bragnan_apps::{market::tell_new_versions, remote::Catalog};

    let key = bragnan_apps::package::generate_key().unwrap().0;
    let fake = FakeRegistry::start(vec![
        package("org.example.lists", "1.0.0", ">=0.1", &key),
        package("org.example.notes", "1.0.0", ">=0.1", &key),
    ])
    .await;
    let i = instance(&fake).await;
    for id in ["org.example.lists", "org.example.notes"] {
        assert_eq!(install(&i, &i.ada, id).await.0, StatusCode::NO_CONTENT);
    }
    // Bob uses one too, but only administrators bring apps here: there is nothing he could do.
    assert_eq!(
        install(&i, &i.bob, "org.example.lists").await.0,
        StatusCode::NO_CONTENT
    );
    let source = bragnan_core::config::RegistrySource {
        url: fake.url.clone(),
        public_key: fake.public_key.clone(),
    };
    let look = || {
        tell_new_versions(
            &i.db,
            Some(Catalog {
                source: &source,
                production: false,
            }),
        )
    };
    let told = || async {
        sqlx::query_as::<_, (String, String, Value)>(
            "SELECT u.email, n.title, n.subject FROM notifications n JOIN users u ON u.id = n.user_id
             WHERE n.kind = 'apps.new_version' ORDER BY n.created_at, u.email",
        )
        .fetch_all(i.db.system())
        .await
        .unwrap()
    };
    assert_eq!(look().await.unwrap(), 0, "everything is up to date");

    // A new version of both, and one that needs a later Bragnan. One app is kept at its version.
    let (s, _) = call(
        &i.app,
        req(
            "PATCH",
            "/api/v1/apps/org.example.notes",
            &i.ada,
            json!({"pinned": true}),
        ),
    )
    .await;
    assert!(s.is_success());
    fake.add(package("org.example.notes", "1.1.0", ">=0.1", &key));
    fake.add(package("org.example.lists", "1.1.0", ">=0.1", &key));
    assert_eq!(look().await.unwrap(), 1);
    assert_eq!(look().await.unwrap(), 0, "once for each version");
    let list = told().await;
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].0, "ada@example.test");
    assert!(list[0].1.contains("1.1.0"), "{list:?}");
    assert_eq!(list[0].2, json!({"kind": "app", "id": "org.example.lists"}));

    // Once the instance has it, Bob can take it: he is told, in his language.
    let (s, v) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/apps/store/org.example.lists/update",
            &i.ada,
            json!({"accepted_permissions": []}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let unread: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE kind = 'apps.new_version' AND read_at IS NULL",
    )
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(unread, 0, "Ada has it: nothing is left to say");
    assert_eq!(look().await.unwrap(), 1);
    assert_eq!(told().await[1].0, "bob@example.test");

    // A catalog that never answers is asked a limited number of times, then left alone.
    fake.take_seen();
    fake.down_for(usize::MAX);
    let mut looks = 0;
    for _ in 0..30 {
        sqlx::query("UPDATE tries SET next_at = now() - interval '1 second' WHERE next_at IS NOT NULL")
            .execute(i.db.system())
            .await
            .unwrap();
        look().await.unwrap();
        looks += usize::from(!fake.take_seen().is_empty());
    }
    assert_eq!(looks, 9);
}
