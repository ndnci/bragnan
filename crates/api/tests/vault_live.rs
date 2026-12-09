//! Live vault import (V-004b): a 1Password Connect server and Bitwarden's `bw serve`, both played
//! by local test servers. Covers the administrator's private-network allowance, tokens, a locked
//! vault, the preview (no secrets, duplicates), the import and a source that changed in between.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::Path;
use axum::http::HeaderMap as AxHeaders;
use axum::routing::get as route_get;
use axum::{Json, Router, body::Body};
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
const CONNECT_TOKEN: &str = "connect-token-for-tests";
const LOGIN_PASSWORD: &str = "pw-from-1password-1234";
const BW_PASSWORD: &str = "pw-from-bitwarden-5678";
const OTP: &str = "otpauth://totp/Example:ada?secret=JBSWY3DPEHPK3PXP&issuer=Example";

type Who = (String, String);

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, bytes.to_vec())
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

async fn instance(private: String) -> (bragnan_db::Db, Router, Who) {
    let db = fresh_db().await;
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_VAULT_IMPORT_PRIVATE" => Some(private.clone()),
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
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada", "agent_name": "Nova", "locale": "en", "timezone": "UTC" })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    (db, app, cookies(&h))
}

async fn serve(app: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

/// A 1Password Connect server with one vault: a login (with a one-time code), a secure note, an
/// API credential and a credit card (not imported).
fn connect_server() -> Router {
    fn authorized(h: &AxHeaders) -> bool {
        h.get("authorization").and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {CONNECT_TOKEN}"))
    }
    Router::new()
        .route(
            "/v1/vaults",
            route_get(|h: AxHeaders| async move {
                if !authorized(&h) {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                Ok(Json(json!([{ "id": "vlt1", "name": "Personal" }])))
            }),
        )
        .route(
            "/v1/vaults/vlt1/items",
            route_get(|h: AxHeaders| async move {
                if !authorized(&h) {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                Ok(Json(json!([{ "id": "i1" }, { "id": "i2" }, { "id": "i3" }, { "id": "i4" }])))
            }),
        )
        .route(
            "/v1/vaults/vlt1/items/{id}",
            route_get(|h: AxHeaders, Path(id): Path<String>| async move {
                if !authorized(&h) {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                Ok(Json(match id.as_str() {
                    "i1" => json!({
                        "id": "i1", "title": "Example", "category": "LOGIN",
                        "urls": [{ "primary": true, "href": "https://example.org/login" }],
                        "fields": [
                            { "id": "username", "type": "STRING", "purpose": "USERNAME", "value": "ada" },
                            { "id": "password", "type": "CONCEALED", "purpose": "PASSWORD", "value": LOGIN_PASSWORD },
                            { "id": "notesPlain", "type": "STRING", "purpose": "NOTES", "value": "main account" },
                            { "id": "otp1", "type": "OTP", "label": "one-time password", "value": OTP }
                        ]
                    }),
                    "i2" => json!({
                        "id": "i2", "title": "Wi-Fi codes", "category": "SECURE_NOTE",
                        "fields": [{ "id": "notesPlain", "type": "STRING", "purpose": "NOTES", "value": "guest: hello" }]
                    }),
                    "i3" => json!({
                        "id": "i3", "title": "Weather API", "category": "API_CREDENTIAL",
                        "fields": [{ "id": "credential", "type": "CONCEALED", "value": "wk-0123456789" }]
                    }),
                    _ => json!({ "id": id, "title": "Card", "category": "CREDIT_CARD", "fields": [] }),
                }))
            }),
        )
}

struct Bitwarden {
    locked: AtomicBool,
    items: Mutex<Vec<Value>>,
}

fn bitwarden_server(state: Arc<Bitwarden>) -> Router {
    let s1 = state.clone();
    let s2 = state.clone();
    Router::new()
        .route(
            "/status",
            route_get(move || {
                let locked = s1.locked.load(Ordering::SeqCst);
                async move {
                    Json(
                        json!({ "success": true, "data": { "object": "template", "template": {
                        "status": if locked { "locked" } else { "unlocked" } } } }),
                    )
                }
            }),
        )
        .route(
            "/list/object/items",
            route_get(move || {
                let items = s2.items.lock().unwrap().clone();
                async move { Json(json!({ "success": true, "data": { "object": "list", "data": items } })) }
            }),
        )
        .route(
            "/list/object/folders",
            route_get(|| async {
                Json(json!({ "success": true, "data": { "object": "list",
                    "data": [{ "object": "folder", "id": "f1", "name": "Work" }] } }))
            }),
        )
}

fn bw_login(name: &str, uri: &str) -> Value {
    json!({ "object": "item", "id": name, "type": 1, "name": name, "folderId": "f1", "notes": null,
            "login": { "username": "ada", "password": BW_PASSWORD, "totp": null, "uris": [{ "uri": uri }] } })
}

fn problem_code(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

#[tokio::test]
async fn live_imports_read_1password_connect_and_bitwarden_serve() {
    let connect = serve(connect_server()).await;
    let bw_state = Arc::new(Bitwarden {
        locked: AtomicBool::new(true),
        items: Mutex::new(vec![
            bw_login("Forum", "https://forum.example.net"),
            json!({ "object": "item", "id": "n1", "type": 2, "name": "Door code", "folderId": null,
                    "notes": "4321", "secureNote": { "type": 0 } }),
        ]),
    });
    let bw = serve(bitwarden_server(bw_state.clone())).await;
    let connect_url = format!("http://{connect}");
    let bw_url = format!("http://{bw}");

    // Without the administrator's allowance, private addresses are refused.
    let (_, app, ada) = instance(String::new()).await;
    let (s, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/vault/import/live/preview",
            &ada,
            json!({ "source": "bitwarden_serve", "url": bw_url }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        problem_code(&body).contains("not_allowed"),
        "{}",
        problem_code(&body)
    );

    let (db, app, ada) = instance(format!("{connect_url},{bw_url}")).await;
    let (s, _, body) = call(&app, req("GET", "/api/v1/vault/import/live", &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    let sources: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sources["private_origins"], json!([connect_url, bw_url]));

    // 1Password Connect: the token is required and checked by the server.
    let preview = |token: Option<&str>| {
        req(
            "POST",
            "/api/v1/vault/import/live/preview",
            &ada,
            json!({ "source": "1password_connect", "url": connect_url, "token": token }),
        )
    };
    let (s, _, body) = call(&app, preview(None)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(problem_code(&body).contains("required"));
    let (s, _, body) = call(&app, preview(Some("wrong"))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(problem_code(&body).contains("unauthorized"));

    let (s, _, body) = call(&app, preview(Some(CONNECT_TOKEN))).await;
    assert_eq!(s, StatusCode::OK, "{}", problem_code(&body));
    let text = String::from_utf8_lossy(&body);
    assert!(!text.contains(LOGIN_PASSWORD) && !text.contains("wk-0123456789") && !text.contains("JBSWY3DP"));
    let p: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(p["format"], "1password_connect");
    assert_eq!(p["skipped"], 1);
    let items = p["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    let login = items.iter().find(|i| i["name"] == "Example").unwrap();
    assert_eq!(login["username"], "ada");
    assert_eq!(login["has_password"], true);
    assert_eq!(login["has_totp"], true);
    assert_eq!(login["tags"], json!(["personal"]));
    assert!(items.iter().all(|i| i["duplicate_of"].is_null()));
    let snapshot = p["snapshot"].as_str().unwrap().to_owned();

    let (s, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/vault/import/live",
            &ada,
            json!({ "source": "1password_connect", "url": connect_url, "token": CONNECT_TOKEN,
                    "indices": [0, 1, 2], "snapshot": snapshot }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", problem_code(&body));
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["created"], 3);
    let (s, _, body) = call(&app, preview(Some(CONNECT_TOKEN))).await;
    assert_eq!(s, StatusCode::OK);
    let again: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        again["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| !i["duplicate_of"].is_null())
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'vault.import' AND metadata->>'format' = '1password_connect'",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // bw serve: a locked vault is reported; once unlocked, items are read.
    let bw_preview = req(
        "POST",
        "/api/v1/vault/import/live/preview",
        &ada,
        json!({ "source": "bitwarden_serve", "url": bw_url }),
    );
    let (s, _, body) = call(&app, bw_preview).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(problem_code(&body).contains("locked"));
    bw_state.locked.store(false, Ordering::SeqCst);
    let (s, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/vault/import/live/preview",
            &ada,
            json!({ "source": "bitwarden_serve", "url": bw_url }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", problem_code(&body));
    assert!(!String::from_utf8_lossy(&body).contains(BW_PASSWORD));
    let p: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(p["format"], "bitwarden_serve");
    assert_eq!(p["items"].as_array().unwrap().len(), 2);
    let snapshot = p["snapshot"].as_str().unwrap().to_owned();

    // The source changed between the preview and the import: nothing is imported.
    bw_state
        .items
        .lock()
        .unwrap()
        .push(bw_login("Bank", "https://bank.example.com"));
    let import = |snapshot: &str| {
        req(
            "POST",
            "/api/v1/vault/import/live",
            &ada,
            json!({ "source": "bitwarden_serve", "url": bw_url, "indices": [0, 1], "snapshot": snapshot }),
        )
    };
    let (s, _, _) = call(&app, import(&snapshot)).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/vault/import/live/preview",
            &ada,
            json!({ "source": "bitwarden_serve", "url": bw_url }),
        ),
    )
    .await;
    let p: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(p["items"].as_array().unwrap().len(), 3);
    let (s, _, body) = call(&app, import(p["snapshot"].as_str().unwrap())).await;
    assert_eq!(s, StatusCode::OK, "{}", problem_code(&body));
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["created"], 2);
}
