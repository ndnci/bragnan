//! Connected password managers (ADR-0048): a 1Password Connect server played by a local test
//! server. Covers choosing the vaults, the items listed without their values, values read at use
//! (and refused when the server does not answer), read-only items, syncs and disconnecting.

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
const TOKEN: &str = "connect-token-for-bragnan-only";
const FIRST: &str = "first-bank-password-1234";
const SECOND: &str = "second-bank-password-5678";
const OTP: &str = "otpauth://totp/Bank:ada?secret=JBSWY3DPEHPK3PXP&issuer=Bank";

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

/// The password manager: a vault made for Bragnan (a login with a one-time code, a note) and a
/// private one Bragnan is not given.
struct Connect {
    down: AtomicBool,
    password: Mutex<String>,
    items: Mutex<Vec<&'static str>>,
}

fn connect_server(state: Arc<Connect>) -> Router {
    fn ok(state: &Connect, h: &AxHeaders) -> Result<(), StatusCode> {
        if state.down.load(Ordering::SeqCst) {
            return Err(StatusCode::BAD_GATEWAY);
        }
        if h.get("authorization").and_then(|v| v.to_str().ok()) != Some(&format!("Bearer {TOKEN}")) {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(())
    }
    let (s1, s2, s3) = (state.clone(), state.clone(), state.clone());
    Router::new()
        .route(
            "/v1/vaults",
            route_get(move |h: AxHeaders| {
                let s = s1.clone();
                async move {
                    ok(&s, &h)?;
                    Ok::<_, StatusCode>(Json(
                        json!([{ "id": "vault-bragnan", "name": "Bragnan" }, { "id": "vault-private", "name": "Private" }]),
                    ))
                }
            }),
        )
        .route(
            "/v1/vaults/{vault}/items",
            route_get(move |h: AxHeaders, Path(vault): Path<String>| {
                let s = s2.clone();
                async move {
                    ok(&s, &h)?;
                    let ids: Vec<Value> = if vault == "vault-bragnan" {
                        s.items.lock().unwrap().iter().map(|i| json!({ "id": i })).collect()
                    } else {
                        vec![json!({ "id": "secret-diary" })]
                    };
                    Ok::<_, StatusCode>(Json(Value::Array(ids)))
                }
            }),
        )
        .route(
            "/v1/vaults/{vault}/items/{id}",
            route_get(move |h: AxHeaders, Path((vault, id)): Path<(String, String)>| {
                let s = s3.clone();
                async move {
                    ok(&s, &h)?;
                    let password = s.password.lock().unwrap().clone();
                    Ok::<_, StatusCode>(Json(match (vault.as_str(), id.as_str()) {
                        ("vault-bragnan", "bank") => json!({
                            "id": "bank", "title": "Bank", "category": "LOGIN",
                            "urls": [{ "primary": true, "href": "https://bank.test/login" }],
                            "fields": [
                                { "id": "username", "purpose": "USERNAME", "value": "ada" },
                                { "id": "password", "purpose": "PASSWORD", "value": password },
                                { "id": "otp", "type": "OTP", "value": OTP }
                            ]
                        }),
                        ("vault-bragnan", "wifi") => json!({
                            "id": "wifi", "title": "Wi-Fi", "category": "SECURE_NOTE",
                            "fields": [{ "id": "notesPlain", "purpose": "NOTES", "value": "guest: hello" }]
                        }),
                        _ => json!({
                            "id": id, "title": "Diary", "category": "SECURE_NOTE",
                            "fields": [{ "id": "notesPlain", "purpose": "NOTES", "value": "private" }]
                        }),
                    }))
                }
            }),
        )
}

fn parse(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or(Value::Null)
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

#[tokio::test]
async fn a_connected_password_manager_lends_its_items_without_their_values() {
    let state = Arc::new(Connect {
        down: AtomicBool::new(false),
        password: Mutex::new(FIRST.into()),
        items: Mutex::new(vec!["bank", "wifi"]),
    });
    let url = format!("http://{}", serve(connect_server(state.clone())).await);

    // Without the administrator's allowance, a password manager on a private address is refused.
    // (One test: the allowance is the process's, as in the API and the worker.)
    let (_, app, ada) = instance(String::new()).await;
    let (s, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/vault/sources/vaults",
            &ada,
            json!({ "url": url, "token": TOKEN }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(text(&body).contains("not_allowed"), "{}", text(&body));

    let (db, app, ada) = instance(url.clone()).await;

    // The token is checked, then the person chooses the vaults Bragnan reads.
    let (s, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/vault/sources/vaults",
            &ada,
            json!({ "url": url, "token": "wrong" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{}", text(&body));
    assert!(text(&body).contains("unauthorized"), "{}", text(&body));
    let (s, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/vault/sources/vaults",
            &ada,
            json!({ "url": url, "token": TOKEN }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", text(&body));
    assert_eq!(parse(&body).as_array().map(Vec::len), Some(2));

    // A vault the token cannot read is refused.
    let connect = |vaults: Value| {
        req(
            "POST",
            "/api/v1/vault/sources",
            &ada,
            json!({ "url": url, "token": TOKEN, "name": "Family 1Password", "vault_ids": vaults }),
        )
    };
    let (s, _, _) = call(&app, connect(json!(["vault-nope"]))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, body) = call(&app, connect(json!(["vault-bragnan"]))).await;
    assert_eq!(s, StatusCode::CREATED, "{}", text(&body));
    let source = parse(&body);
    assert_eq!(source["items"], 2);
    assert!(source["error"].is_null());
    let source_id = source["id"].as_str().unwrap().to_owned();

    // Listed with the vault's other items: names and sites, never a value or the token.
    let (_, _, body) = call(&app, req("GET", "/api/v1/vault/items", &ada, Value::Null)).await;
    let listed = text(&body);
    for hidden in [FIRST, TOKEN, "JBSWY3DPEHPK3PXP", "guest: hello", "Diary"] {
        assert!(!listed.contains(hidden), "{hidden} in {listed}");
    }
    let items = parse(&body);
    let bank = items
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "Bank")
        .cloned()
        .unwrap();
    assert_eq!(bank["source_id"], source_id.as_str());
    assert_eq!(bank["source_name"], "Family 1Password");
    assert_eq!(bank["url"], "https://bank.test/login");
    assert_eq!(bank["has_totp"], true);
    let bank_id = bank["id"].as_str().unwrap().to_owned();
    let (_, _, body) = call(&app, req("GET", "/api/v1/vault/sources", &ada, Value::Null)).await;
    assert!(!text(&body).contains(TOKEN));

    // Nothing of the values is stored: not in the items, not in the audit log.
    let stored: Vec<String> =
        sqlx::query_scalar("SELECT metadata::text || name || coalesce(source_ref, '') FROM secrets")
            .fetch_all(db.system())
            .await
            .unwrap();
    let audit: Vec<String> = sqlx::query_scalar("SELECT metadata::text FROM audit_log")
        .fetch_all(db.system())
        .await
        .unwrap();
    for row in stored.iter().chain(&audit) {
        assert!(!row.contains(FIRST) && !row.contains(TOKEN), "{row}");
    }

    // A value is read when it is used, so a change in the password manager applies at once.
    let reveal = || {
        req(
            "POST",
            &format!("/api/v1/vault/items/{bank_id}/reveal"),
            &ada,
            json!({ "purpose": "reveal" }),
        )
    };
    let (s, _, body) = call(&app, reveal()).await;
    assert_eq!(s, StatusCode::OK, "{}", text(&body));
    assert_eq!(parse(&body)["fields"]["password"], FIRST);
    *state.password.lock().unwrap() = SECOND.into();
    let (_, _, body) = call(&app, reveal()).await;
    assert_eq!(parse(&body)["fields"]["password"], SECOND);
    let (s, _, body) = call(
        &app,
        req(
            "POST",
            &format!("/api/v1/vault/items/{bank_id}/code"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", text(&body));
    assert_eq!(parse(&body)["code"].as_str().map(str::len), Some(6));

    // When the password manager does not answer, there is no copy to fall back on.
    state.down.store(true, Ordering::SeqCst);
    let (s, _, body) = call(&app, reveal()).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{}", text(&body));
    assert!(!text(&body).contains(FIRST) && !text(&body).contains(SECOND));
    // A sync that fails keeps the items and says why.
    let sync = || {
        req(
            "POST",
            &format!("/api/v1/vault/sources/{source_id}/sync"),
            &ada,
            Value::Null,
        )
    };
    let (s, _, body) = call(&app, sync()).await;
    assert_eq!(s, StatusCode::OK, "{}", text(&body));
    assert_eq!(parse(&body)["error"], "unreachable");
    assert_eq!(parse(&body)["items"], 2);
    state.down.store(false, Ordering::SeqCst);

    // Items change in the password manager, not here.
    let (s, _, _) = call(
        &app,
        req(
            "PATCH",
            &format!("/api/v1/vault/items/{bank_id}"),
            &ada,
            json!({ "name": "My bank" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _, _) = call(
        &app,
        req(
            "DELETE",
            &format!("/api/v1/vault/items/{bank_id}"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // A sync follows the password manager: the note removed there goes away here.
    state.items.lock().unwrap().retain(|i| *i != "wifi");
    let (_, _, body) = call(&app, sync()).await;
    assert_eq!(parse(&body)["items"], 1);
    assert!(parse(&body)["error"].is_null());
    let (_, _, body) = call(&app, req("GET", "/api/v1/vault/items", &ada, Value::Null)).await;
    assert!(!text(&body).contains("Wi-Fi"));
    assert!(text(&body).contains(&bank_id), "the same item keeps its id");

    // Disconnecting removes the token and the items from Bragnan.
    let (s, _, _) = call(
        &app,
        req(
            "DELETE",
            &format!("/api/v1/vault/sources/{source_id}"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM secrets")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
}
