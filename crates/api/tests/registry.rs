// Sample text in other languages, on purpose. cspell:ignore Météo publiée
//! App registries (PL-006, ADR-0020): one instance serves a registry (submissions, automatic
//! checks, review, a signed index), another reads it over HTTP and adds a reviewed version to its
//! catalogue. Covers rejected and duplicate submissions, publisher continuity, older versions,
//! notifications, public index verification, unpublishing and index replay.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::SocketAddr;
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

fn submit(who: &Who, bytes: Vec<u8>, notes: &str) -> Request<Body> {
    Request::post(format!(
        "/api/v1/registry/submissions?notes={}",
        notes.replace(' ', "%20")
    ))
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

const MODULE: &str = r#"(module
  (memory (export "memory") 1)
  (data (i32.const 0) "{\"content\":\"sunny\",\"summary\":\"forecast\"}")
  (global $bump (mut i32) (i32.const 4096))
  (func (export "bragnan_alloc") (param $len i32) (result i32)
    (local $p i32) (local.set $p (global.get $bump))
    (global.set $bump (i32.add (global.get $bump) (local.get $len))) (local.get $p))
  (func (export "bragnan_call") (param i32 i32) (result i64) (i64.const 40)))"#;

fn package(version: &str, key: Option<&str>) -> (Vec<u8>, String) {
    let dir = std::env::temp_dir().join(format!("bragnan-registry-api-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("screenshots")).unwrap();
    let manifest = json!({
        "schema": 1, "id": "org.example.weather", "version": version, "api": "^1",
        "name": {"en": "Weather", "fr": "Météo"},
        "description": {"en": "Forecasts for your places."},
        "author": {"name": "Example", "url": "https://example.org"},
        "license": "Apache-2.0", "icon": "icon.svg", "homepage": "https://example.org/weather",
        "permissions": {"network": ["api.example.org"]},
        "module": "app.wasm",
        "tools": [{"name": "forecast", "title": {"en": "Forecast"}, "description": "Weather for a place.",
                   "parameters": {"type": "object", "properties": {"place": {"type": "string"}}}, "effect": "read"}],
        "screenshots": ["screenshots/forecast.png"]
    });
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("app.wasm"), wat::parse_str(MODULE).unwrap()).unwrap();
    std::fs::write(dir.join("icon.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    std::fs::write(dir.join("README.md"), "How to use the weather app.").unwrap();
    std::fs::write(dir.join("LICENSE"), "Apache License 2.0").unwrap();
    std::fs::write(dir.join("screenshots/forecast.png"), b"\x89PNG").unwrap();
    let (bytes, pkg) = bragnan_apps::package::build(&dir, key).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    (bytes, pkg.checksum)
}

struct Instance {
    db: bragnan_db::Db,
    app: Router,
    admin: Who,
    user: Option<Who>,
}

async fn instance(env: Vec<(&'static str, String)>, with_user: bool) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-registry-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
        other => env.iter().find(|(k, _)| *k == other).map(|(_, v)| v.clone()),
    })
    .expect("config");
    if let Some(r) = &cfg.apps.registry {
        let signer = bragnan_apps::publish::Signer {
            name: r.name.clone(),
            key: r.signing_key.expose().clone(),
        };
        bragnan_apps::publish::prepare(&db, &signer).await.unwrap();
    }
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
    let admin = cookies(&h);
    let user = if with_user {
        let (_, inv) = json_call(
            &app,
            req(
                "POST",
                "/api/v1/invitations",
                &admin,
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
        Some(cookies(&h))
    } else {
        None
    };
    Instance { db, app, admin, user }
}

async fn serve(app: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .unwrap();
    });
    addr
}

async fn notifications(db: &bragnan_db::Db, email: &str, kind: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT n.title FROM notifications n JOIN users u ON u.id = n.user_id
         WHERE u.email = $1 AND n.kind = $2 ORDER BY n.created_at",
    )
    .bind(email)
    .bind(kind)
    .fetch_all(db.system())
    .await
    .unwrap()
}

#[tokio::test]
async fn submissions_are_checked_reviewed_and_read_by_other_instances() {
    let (registry_key, _) = bragnan_apps::package::generate_key().unwrap();
    let (publisher, _) = bragnan_apps::package::generate_key().unwrap();
    let (intruder, _) = bragnan_apps::package::generate_key().unwrap();
    let reg = instance(
        vec![
            ("BRAGNAN_REGISTRY_KEY", registry_key.to_string()),
            ("BRAGNAN_REGISTRY_NAME", "Club apps".into()),
        ],
        true,
    )
    .await;
    let bob = reg.user.clone().unwrap();

    let (s, info) = json_call(&reg.app, get("/api/v1/registry", &bob)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(info["serving"], true);
    assert_eq!(info["reviewer"], false);
    assert_eq!(info["serial"], 1, "an empty index is signed at start-up");
    let public_key = info["public_key"].as_str().unwrap().to_owned();

    // An unsigned package is kept as rejected, with the failing check.
    let (unsigned, _) = package("1.0.0", None);
    let (s, sub) = json_call(&reg.app, submit(&bob, unsigned, "first try")).await;
    assert_eq!(s, StatusCode::CREATED, "{sub}");
    assert_eq!(sub["status"], "rejected");
    assert!(sub["reason"].as_str().unwrap().contains("signature"));
    let failed: Vec<&str> = sub["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["status"] == "fail")
        .map(|c| c["code"].as_str().unwrap())
        .collect();
    assert_eq!(failed, ["signature"]);
    let (s, _) = json_call(&reg.app, submit(&bob, b"not a zip".to_vec(), "")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // A signed one waits for review; reviewers are told.
    let (signed, checksum) = package("1.0.0", Some(&publisher));
    let (s, sub) = json_call(&reg.app, submit(&bob, signed.clone(), "first release")).await;
    assert_eq!(s, StatusCode::CREATED, "{sub}");
    assert_eq!(sub["status"], "pending");
    assert_eq!(sub["notes"], "first release");
    assert!(
        sub["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["code"] == "permissions" && c["status"] == "warn"),
        "network access is pointed out to reviewers"
    );
    let id = sub["id"].as_str().unwrap().to_owned();
    assert_eq!(
        notifications(&reg.db, "ada@example.test", "registry.submission").await,
        ["Weather 1.0.0 waits for review"]
    );
    let (s, _) = json_call(&reg.app, submit(&bob, signed.clone(), "again")).await;
    assert_eq!(s, StatusCode::CONFLICT, "one live submission per version");

    // People only review nothing; reviewers see who submitted, the files and the permissions.
    let (s, _) = json_call(
        &reg.app,
        req(
            "POST",
            &format!("/api/v1/registry/submissions/{id}/review"),
            &bob,
            json!({"approve": true}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, mine) = json_call(&reg.app, get("/api/v1/registry/submissions?all=true", &bob)).await;
    assert_eq!(
        mine.as_array().unwrap().len(),
        2,
        "the submitter sees only their own"
    );
    assert!(mine[0]["submitter"].is_null());
    let (_, all) = json_call(&reg.app, get("/api/v1/registry/submissions?all=true", &reg.admin)).await;
    assert_eq!(all[0]["submitter"], "Bob");
    let (s, detail) = json_call(
        &reg.app,
        get(&format!("/api/v1/registry/submissions/{id}"), &reg.admin),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{detail}");
    let files: Vec<&str> = detail["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert!(files.contains(&"app.wasm") && files.contains(&"manifest.json"));
    assert_eq!(detail["new_permissions"], json!(["network:api.example.org"]));
    assert!(detail["previous_version"].is_null());
    let (s, _, shot) = call(
        &reg.app,
        get(
            &format!("/api/v1/registry/submissions/{id}/files/screenshots/forecast.png"),
            &reg.admin,
        ),
    )
    .await;
    assert_eq!((s, shot.as_slice()), (StatusCode::OK, &b"\x89PNG"[..]));
    let (s, _, _) = call(
        &reg.app,
        get(
            &format!("/api/v1/registry/submissions/{id}/files/app.wasm"),
            &reg.admin,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "code is listed, not served");

    // Rejecting needs a reason; the submitter is told in their language.
    let review = |approve: bool, reason: Option<&str>| {
        req(
            "POST",
            &format!("/api/v1/registry/submissions/{id}/review"),
            &reg.admin,
            json!({"approve": approve, "reason": reason}),
        )
    };
    let (s, _) = json_call(&reg.app, review(false, None)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, out) = json_call(&reg.app, review(false, Some("Add a privacy note to the README."))).await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["status"], "rejected");
    assert_eq!(
        notifications(&reg.db, "bob@example.test", "registry.decision").await,
        ["Météo 1.0.0 n’a pas été publiée"]
    );
    let (s, _) = json_call(&reg.app, review(true, None)).await;
    assert_eq!(s, StatusCode::CONFLICT, "decided once");

    // The same version again, approved this time.
    let (_, sub) = json_call(&reg.app, submit(&bob, signed.clone(), "privacy note added")).await;
    assert_eq!(sub["status"], "pending");
    let id = sub["id"].as_str().unwrap().to_owned();
    let (s, out) = json_call(
        &reg.app,
        req(
            "POST",
            &format!("/api/v1/registry/submissions/{id}/review"),
            &reg.admin,
            json!({"approve": true}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["status"], "published");

    // The public index (no session) lists it, signed by the registry key.
    let (s, h, index) = call(
        &reg.app,
        Request::get("/api/v1/registry/index.json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "application/json");
    let (_, _, sig) = call(
        &reg.app,
        Request::get("/api/v1/registry/index.json.sig")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let parsed = bragnan_apps::registry::verify(&index, &sig, &public_key, Some(1)).unwrap();
    assert_eq!((parsed.name.as_str(), parsed.serial), ("Club apps", 2));
    assert_eq!(parsed.apps[0].versions[0].checksum, checksum);
    let (s, _, served) = call(
        &reg.app,
        Request::get(format!("/api/v1/registry/packages/{checksum}.bragnan"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!((s, served.len()), (StatusCode::OK, signed.len()));

    // Another key cannot take the app id over; an older version is refused.
    let (taken, _) = package("1.1.0", Some(&intruder));
    let (_, sub) = json_call(&reg.app, submit(&bob, taken, "")).await;
    assert_eq!(sub["status"], "rejected");
    assert!(sub["reason"].as_str().unwrap().contains("publisher"));
    let (older, _) = package("0.9.0", Some(&publisher));
    let (_, sub) = json_call(&reg.app, submit(&bob, older, "")).await;
    assert!(sub["reason"].as_str().unwrap().contains("version"));
    // A pending submission can be withdrawn by its submitter only.
    let (next, _) = package("1.1.0", Some(&publisher));
    let (_, sub) = json_call(&reg.app, submit(&bob, next, "")).await;
    let next_id = sub["id"].as_str().unwrap().to_owned();
    let (s, _, _) = call(
        &reg.app,
        req(
            "POST",
            &format!("/api/v1/registry/submissions/{next_id}/withdraw"),
            &reg.admin,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _, _) = call(
        &reg.app,
        req(
            "POST",
            &format!("/api/v1/registry/submissions/{next_id}/withdraw"),
            &bob,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    // Three waiting for review per person (ADR-0077); the reviewers' queue stays readable.
    for v in ["1.2.0", "1.3.0", "1.4.0"] {
        let (s, sub) = json_call(&reg.app, submit(&bob, package(v, Some(&publisher)).0, "")).await;
        assert_eq!(
            (s, &sub["status"]),
            (StatusCode::CREATED, &json!("pending")),
            "{sub}"
        );
    }
    let (s, v) = json_call(&reg.app, submit(&bob, package("1.5.0", Some(&publisher)).0, "")).await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::TOO_MANY_REQUESTS, Some("person_pending_limit"))
    );
    sqlx::query("UPDATE registry_submissions SET status = 'withdrawn' WHERE status = 'pending'")
        .execute(reg.db.system())
        .await
        .unwrap();

    // Another instance reads the registry over HTTP.
    let addr = serve(reg.app.clone()).await;
    let url = format!("http://{addr}/api/v1/registry/");
    let reader = instance(
        vec![("BRAGNAN_APP_REGISTRIES", format!("{url}|{public_key}"))],
        false,
    )
    .await;
    let (s, list) = json_call(&reader.app, get("/api/v1/admin/apps/registries", &reader.admin)).await;
    assert_eq!(s, StatusCode::OK, "{list}");
    assert!(list[0]["name"].is_null(), "nothing read yet");
    let (s, src) = json_call(
        &reader.app,
        req(
            "POST",
            "/api/v1/admin/apps/registries/refresh",
            &reader.admin,
            json!({"url": url}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{src}");
    assert_eq!(src["name"], "Club apps");
    assert_eq!(src["apps"][0]["versions"][0]["in_catalogue"], false);
    let (s, v) = json_call(
        &reader.app,
        req(
            "POST",
            "/api/v1/admin/apps/registries/add",
            &reader.admin,
            json!({"url": url, "checksum": checksum}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (v["source"].as_str(), v["registry"].as_str()),
        (Some("registry"), Some(url.as_str()))
    );
    assert_eq!(v["trusted"], true, "vouched for by the configured registry");
    let (_, list) = json_call(&reader.app, get("/api/v1/admin/apps/registries", &reader.admin)).await;
    assert_eq!(list[0]["apps"][0]["versions"][0]["in_catalogue"], true);
    let (s, _) = json_call(
        &reader.app,
        req(
            "POST",
            "/api/v1/admin/apps/registries/add",
            &reader.admin,
            json!({"url": "https://elsewhere.example/", "checksum": checksum}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "only configured registries");

    // Unpublishing removes it from the next index; the reader sees it at its next refresh.
    let (s, out) = json_call(
        &reg.app,
        req(
            "POST",
            &format!("/api/v1/registry/submissions/{id}/unpublish"),
            &reg.admin,
            json!({"reason": "Sends more data than it says."}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["status"], "unpublished");
    let (_, src) = json_call(
        &reader.app,
        req(
            "POST",
            "/api/v1/admin/apps/registries/refresh",
            &reader.admin,
            json!({"url": url}),
        ),
    )
    .await;
    assert_eq!(src["serial"], 3);
    assert_eq!(src["apps"], json!([]));

    // An index older than the last one read is refused, and the last good one kept.
    sqlx::query("UPDATE app_registry_state SET serial = 99")
        .execute(reader.db.system())
        .await
        .unwrap();
    let (_, src) = json_call(
        &reader.app,
        req(
            "POST",
            "/api/v1/admin/apps/registries/refresh",
            &reader.admin,
            json!({"url": url}),
        ),
    )
    .await;
    assert_eq!(src["error"], "stale_index");
    assert_eq!(src["serial"], 3);

    // Audit trail on the registry side.
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_log WHERE action LIKE 'registry.%' ORDER BY created_at, action",
    )
    .fetch_all(reg.db.system())
    .await
    .unwrap();
    for a in [
        "registry.submitted",
        "registry.rejected",
        "registry.published",
        "registry.withdrawn",
        "registry.unpublished",
    ] {
        assert!(actions.iter().any(|x| x == a), "{a} in {actions:?}");
    }
}

#[tokio::test]
async fn instances_without_a_registry_say_so() {
    let i = instance(vec![], false).await;
    let (_, info) = json_call(&i.app, get("/api/v1/registry", &i.admin)).await;
    assert_eq!(info["serving"], false);
    let (s, _, _) = call(
        &i.app,
        Request::get("/api/v1/registry/index.json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = json_call(&i.app, submit(&i.admin, vec![1, 2, 3], "")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, list) = json_call(&i.app, get("/api/v1/admin/apps/registries", &i.admin)).await;
    assert_eq!(list, json!([]));
}
