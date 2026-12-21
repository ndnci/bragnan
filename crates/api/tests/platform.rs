//! The self-hosting platform (ADR-0064): administrators only, a token that is sealed and never
//! returned, updates to signed releases only, and everything in the audit log.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_core::platform::Platform;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Scope, sqlx};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_platforms::store;
use bragnan_platforms::testing::{APP_NAME, Fake, RESOURCE, TOKEN};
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

struct Instance {
    db: bragnan_db::Db,
    app: Router,
    ada: (String, String),
    bob: (String, String),
}

/// An instance whose containers have these variables, with release checks set up.
async fn instance(env: &[(&str, &str)]) -> Instance {
    let env: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-platform-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_UPDATE_MANIFEST_URL" => Some("https://releases.example.test/bragnan.json".into()),
        "BRAGNAN_UPDATE_PUBLIC_KEY" => Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
        _ => env.get(k).cloned(),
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

const URL: &str = "/api/v1/admin/platform";

const COOLIFY: &[(&str, &str)] = &[
    ("BRAGNAN_PLATFORM", "coolify"),
    ("COOLIFY_RESOURCE_UUID", RESOURCE),
    ("BRAGNAN_VERSION", "0.2.0"),
    ("BRAGNAN_PLATFORM_SERVICES", ""),
];
const DOKPLOY: &[(&str, &str)] = &[
    ("BRAGNAN_PLATFORM", "dokploy"),
    ("BRAGNAN_PLATFORM_APP", APP_NAME),
    ("BRAGNAN_VERSION", "0.2.0"),
    ("BRAGNAN_PLATFORM_SERVICES", ""),
];

impl Instance {
    async fn send(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let (s, _, text) = call(&self.app, req(method, &format!("{URL}{path}"), &self.ada, body)).await;
        assert!(!text.contains(TOKEN), "the token is never returned");
        (s, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn connect(&self, fake: &Fake) -> Value {
        let body =
            json!({ "address": format!("{}/project/1", fake.address), "token": TOKEN, "password": PASSWORD });
        let (s, v) = self.send("PUT", "", body).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    async fn offer(&self, version: &str) {
        sqlx::query("UPDATE update_status SET checked_at = now(), releases = $1")
            .bind(
                json!([{ "version": version, "channel": "stable", "date": "2030-01-01", "notes": {},
                           "images": {}, "url": null, "rollback": "safe", "breaking": false }]),
            )
            .execute(self.db.system())
            .await
            .unwrap();
    }

    async fn audited(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'admin.platform.%' ORDER BY id")
            .fetch_all(self.db.system())
            .await
            .unwrap()
    }
}

fn field(v: &Value) -> (&str, &str) {
    let f = &v["fields"][0];
    (f["field"].as_str().unwrap(), f["code"].as_str().unwrap())
}

#[tokio::test]
async fn nothing_is_offered_outside_a_platform() {
    let i = instance(&[]).await;
    let (s, v) = i.send("GET", "", Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["platform"], Value::Null);
    assert_eq!(v["connection"], Value::Null);
    let connect = json!({ "address": "https://x.example.org", "token": TOKEN, "password": PASSWORD });
    for (method, path, body) in [
        ("PUT", "", connect),
        ("DELETE", "", Value::Null),
        ("POST", "/test", Value::Null),
        ("POST", "/update", json!({ "version": "9.0.0" })),
        ("PUT", "/services", json!({ "antivirus": true, "voice": false })),
        ("GET", "/change", Value::Null),
    ] {
        let (s, v) = i.send(method, path, body).await;
        assert_eq!(s, StatusCode::CONFLICT, "{method} {path}");
        assert_eq!(field(&v), ("platform", "not_on_platform"), "{method} {path}");
    }
}

#[tokio::test]
async fn members_reach_none_of_it() {
    let i = instance(COOLIFY).await;
    let connect =
        json!({ "address": "https://x.example.org", "token": TOKEN, "password": "another long passphrase" });
    for (method, path, body) in [
        ("GET", "", Value::Null),
        ("PUT", "", connect),
        ("DELETE", "", Value::Null),
        ("POST", "/test", Value::Null),
        ("POST", "/update", json!({ "version": "9.0.0" })),
        ("PUT", "/services", json!({ "antivirus": true, "voice": false })),
        ("GET", "/change", Value::Null),
    ] {
        let (s, _, text) = call(&i.app, req(method, &format!("{URL}{path}"), &i.bob, body)).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {path}: {text}");
    }
}

#[tokio::test]
async fn a_connection_is_tested_sealed_and_forgotten() {
    let i = instance(COOLIFY).await;
    let fake = Fake::start(Platform::Coolify).await;
    let (_, v) = i.send("GET", "", Value::Null).await;
    assert_eq!(v["platform"], "coolify");
    assert_eq!(v["known_resource_id"], RESOURCE);
    assert_eq!(v["update_blocked"], Value::Null);
    assert_eq!(v["connection"], Value::Null);

    // The account password, then a token that works: nothing is saved otherwise.
    let body = |address: &str, token: Option<&str>, password: &str| json!({ "address": address, "token": token, "password": password });
    let (s, v) = i
        .send("PUT", "", body(&fake.address, Some(TOKEN), "not my password"))
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("password", "incorrect"))
    );
    assert!(fake.shared().received.is_empty(), "nothing is sent before");
    let (_, v) = i
        .send("PUT", "", body(&fake.address, Some("7|not-the-token"), PASSWORD))
        .await;
    assert_eq!(field(&v), ("token", "platform_unauthorized"));
    fake.shared().api_disabled = true;
    let (_, v) = i
        .send("PUT", "", body(&fake.address, Some(TOKEN), PASSWORD))
        .await;
    assert_eq!(field(&v), ("address", "platform_api_disabled"));
    fake.shared().api_disabled = false;
    let (_, v) = i
        .send("PUT", "", body("not an address", Some(TOKEN), PASSWORD))
        .await;
    assert_eq!(field(&v), ("address", "invalid"));
    let (_, v) = i.send("GET", "", Value::Null).await;
    assert_eq!(v["connection"], Value::Null);

    let v = i.connect(&fake).await;
    assert_eq!(v["connection"]["address"], fake.address, "the origin only");
    assert_eq!(v["connection"]["resource_id"], RESOURCE);
    assert_eq!(v["connection"]["resource_name"], "bragnan");
    assert_eq!(v["connection"]["token_hint"], &TOKEN[TOKEN.len() - 4..]);
    assert_eq!(v["connection"]["last_test_error"], Value::Null);

    // Sealed: the database holds neither the token nor a part that opens it.
    let row: String = sqlx::query_scalar("SELECT row_to_json(p)::text FROM platform_connections p")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    let hex: String = TOKEN.bytes().map(|b| format!("{b:02x}")).collect();
    assert!(!row.contains(TOKEN) && !row.contains(&hex));
    let audit: String =
        sqlx::query_scalar("SELECT coalesce(string_agg(metadata::text, ' '), '') FROM audit_log")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert!(!audit.contains(TOKEN));

    // The database itself gives a member no row.
    let (tenant_id, user_id): (uuid::Uuid, uuid::Uuid) =
        sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = 'bob@example.test'")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    let mut tx = i.db.scoped(Scope { tenant_id, user_id }).await.unwrap();
    assert!(store::read(&mut tx).await.unwrap().is_none());
    drop(tx);

    // The saved token stays for the same address, and never goes to another one.
    let (s, _) = i.send("PUT", "", body(&fake.address, None, PASSWORD)).await;
    assert_eq!(s, StatusCode::OK);
    let other = Fake::start(Platform::Coolify).await;
    let (_, v) = i.send("PUT", "", body(&other.address, None, PASSWORD)).await;
    assert_eq!(field(&v), ("token", "required"));
    assert!(other.shared().received.is_empty());

    // A later test says what changed.
    fake.shared().no_deploy = true;
    let (s, v) = i.send("POST", "/test", Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["connection"]["last_test_error"], "forbidden");

    let (s, _) = i.send("DELETE", "", Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM platform_connections")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(
        i.audited().await,
        [
            "admin.platform.connect",
            "admin.platform.connect",
            "admin.platform.disconnect"
        ]
    );
}

#[tokio::test]
async fn an_update_goes_to_a_signed_newer_release_only() {
    let i = instance(COOLIFY).await;
    let fake = Fake::start(Platform::Coolify).await;
    i.offer("9.0.0").await;
    let (s, v) = i.send("POST", "/update", json!({ "version": "9.0.0" })).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::CONFLICT, ("platform", "platform_not_connected"))
    );
    i.connect(&fake).await;
    for (version, code) in [
        ("9.0.1", "unknown_release"),
        ("0.0.1", "unknown_release"),
        ("latest", "invalid"),
        ("9.0.0\nDATABASE_URL=x", "invalid"),
    ] {
        let (s, v) = i.send("POST", "/update", json!({ "version": version })).await;
        assert_eq!(
            (s, field(&v)),
            (StatusCode::UNPROCESSABLE_ENTITY, ("version", code)),
            "{version}"
        );
    }
    assert!(fake.changes().is_empty());

    let (s, v) = i.send("POST", "/update", json!({ "version": "9.0.0" })).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["change"]["kind"], "update");
    assert_eq!(v["change"]["target"], "9.0.0");
    assert_eq!(v["change"]["state"], "running");
    assert!(fake.shared().env.contains("BRAGNAN_VERSION=9.0.0\n"));
    assert_eq!(fake.shared().deployments, 1);
    // One at a time.
    let (s, v) = i.send("POST", "/update", json!({ "version": "9.0.0" })).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::CONFLICT, ("platform", "platform_change_running"))
    );
    assert_eq!(fake.shared().deployments, 1);

    let (_, v) = i.send("GET", "/change", Value::Null).await;
    assert_eq!(v["state"], "running", "this server is still the old one");
    // The platform cannot be asked for a moment: the change goes on, and the reason is told.
    fake.shared().api_disabled = true;
    let (_, v) = i.send("GET", "/change", Value::Null).await;
    assert_eq!(
        (v["state"].as_str(), v["error"].as_str()),
        (Some("running"), Some("api_disabled"))
    );
    fake.shared().api_disabled = false;
    // Minutes later, the containers are down.
    fake.shared().status = "exited".into();
    sqlx::query("UPDATE platform_connections SET change_requested_at = now() - interval '5 minutes'")
        .execute(i.db.system())
        .await
        .unwrap();
    let (_, v) = i.send("GET", "/change", Value::Null).await;
    assert_eq!(
        (v["state"].as_str(), v["error"].as_str()),
        (Some("failed"), Some("deployment_failed"))
    );
    assert!(v["finished_at"].is_string());

    // The new server sees that it is the one asked for.
    sqlx::query("UPDATE platform_connections SET change_state = 'running', change_target = $1")
        .bind(env!("CARGO_PKG_VERSION"))
        .execute(i.db.system())
        .await
        .unwrap();
    let (_, v) = i.send("GET", "", Value::Null).await;
    assert_eq!(v["change"]["state"], "succeeded");
    assert_eq!(
        i.audited().await,
        ["admin.platform.connect", "admin.platform.update"]
    );
}

#[tokio::test]
async fn a_refused_deployment_puts_the_version_back() {
    let i = instance(DOKPLOY).await;
    let fake = Fake::start(Platform::Dokploy).await;
    i.offer("9.0.0").await;
    let v = i.connect(&fake).await;
    assert_eq!(v["connection"]["resource_id"], RESOURCE, "found by its name");
    assert_eq!(v["stops_services"], false);
    fake.shared().no_deploy = true;
    let (s, v) = i.send("POST", "/update", json!({ "version": "9.0.0" })).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::CONFLICT, ("platform", "platform_forbidden"))
    );
    let current = format!("BRAGNAN_VERSION={}\n", env!("CARGO_PKG_VERSION"));
    assert!(fake.shared().env.contains(&current), "{}", fake.shared().env);
    let (_, v) = i.send("GET", "", Value::Null).await;
    assert_eq!(
        (v["change"]["state"].as_str(), v["change"]["error"].as_str()),
        (Some("failed"), Some("forbidden"))
    );
    assert_eq!(
        i.audited().await,
        [
            "admin.platform.connect",
            "admin.platform.update",
            "admin.platform.change_refused"
        ]
    );
}

#[tokio::test]
async fn optional_services_are_turned_on_through_the_platform() {
    let i = instance(DOKPLOY).await;
    let fake = Fake::start(Platform::Dokploy).await;
    i.connect(&fake).await;
    let (s, _) = i
        .send("PUT", "/services", json!({ "antivirus": false, "voice": false }))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(fake.shared().deployments, 0, "nothing to change");
    let (s, v) = i
        .send("PUT", "/services", json!({ "antivirus": true, "voice": false }))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["change"]["kind"], "services");
    assert_eq!(v["change"]["target"], "antivirus");
    assert!(fake.shared().env.contains("COMPOSE_PROFILES=antivirus\n"));
    assert_eq!(fake.shared().deployments, 1);
}

#[tokio::test]
async fn the_sandbox_stays_as_the_platform_set_it() {
    let token = ("BRAGNAN_SANDBOX_TOKEN", "0123456789abcdef0123456789abcdef");
    let on = ("BRAGNAN_PLATFORM_SERVICES", "sandbox");
    let i = instance(&[DOKPLOY, &[on, token]].concat()).await;
    let fake = Fake::start(Platform::Dokploy).await;
    i.connect(&fake).await;
    let (s, v) = i
        .send("PUT", "/services", json!({ "antivirus": true, "voice": false }))
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert!(fake.shared().env.contains("COMPOSE_PROFILES=antivirus,sandbox\n"));

    // Off on the platform: changing the others from Bragnan never turns it on.
    let i = instance(DOKPLOY).await;
    let fake = Fake::start(Platform::Dokploy).await;
    i.connect(&fake).await;
    let (s, v) = i
        .send(
            "PUT",
            "/services",
            json!({ "antivirus": true, "voice": false, "sandbox": true }),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert!(fake.shared().env.contains("COMPOSE_PROFILES=antivirus\n"));
}

#[tokio::test]
async fn models_run_only_where_the_template_has_their_service() {
    let all = json!({ "antivirus": false, "voice": false, "models": true });
    let i = instance(DOKPLOY).await;
    let fake = Fake::start(Platform::Dokploy).await;
    i.connect(&fake).await;
    let (_, v) = i.send("GET", "", Value::Null).await;
    assert_eq!(v["offers_models"], false);
    let (s, v) = i.send("PUT", "/services", all.clone()).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::CONFLICT, ("platform", "platform_old_template"))
    );
    assert_eq!(fake.shared().deployments, 0);

    let token = ("BRAGNAN_LOCAL_MODELS_TOKEN", "0123456789abcdef0123456789abcdef");
    let i = instance(&[DOKPLOY, &[token]].concat()).await;
    let fake = Fake::start(Platform::Dokploy).await;
    i.connect(&fake).await;
    let (s, v) = i.send("PUT", "/services", all).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert_eq!(
        (&v["offers_models"], &v["change"]["target"]),
        (&json!(true), &json!("models"))
    );
    assert!(fake.shared().env.contains("COMPOSE_PROFILES=models\n"));
}

#[tokio::test]
async fn what_a_deployment_cannot_do_is_said() {
    // Coolify without the template: the all-in-one image, or a template without the variable.
    let i = instance(&[("COOLIFY_RESOURCE_UUID", RESOURCE)]).await;
    let (_, v) = i.send("GET", "", Value::Null).await;
    assert_eq!(v["platform"], "coolify");
    assert_eq!(v["update_blocked"], "old_template");
    assert_eq!(v["services_blocked"], "old_template");
    let (s, v) = i.send("POST", "/update", json!({ "version": "9.0.0" })).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::CONFLICT, ("platform", "platform_old_template"))
    );
    let i = instance(&[("BRAGNAN_PLATFORM", "openship")]).await;
    let (_, v) = i.send("GET", "", Value::Null).await;
    assert_eq!(v["update_blocked"], Value::Null);
    assert_eq!(v["services_blocked"], "not_supported");
    let (_, v) = i
        .send("PUT", "/services", json!({ "antivirus": true, "voice": false }))
        .await;
    assert_eq!(field(&v), ("platform", "platform_no_services"));
}
