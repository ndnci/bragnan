//! Sign-in with an OpenID Connect provider (B-009), against an in-process provider that signs
//! ES256 ID tokens: start, callback, linking, two-step sign-in, single use, browser binding and
//! token checks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use axum::{
    Router,
    body::Body,
    extract::State,
    http::HeaderMap,
    routing::{get, post},
};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const CLIENT_ID: &str = "bragnan-test";
const CLIENT_SECRET: &str = "s3cret value";
const PASSWORD: &str = "correct horse battery staple";

struct Idp {
    issuer: String,
    key: EcdsaKeyPair,
    /// code → (claims, PKCE challenge)
    codes: Mutex<HashMap<String, (Value, String)>>,
}

fn sign(idp: &Idp, claims: &Value) -> String {
    let header = URL_SAFE_NO_PAD.encode(json!({ "alg": "ES256", "kid": "k1", "typ": "JWT" }).to_string());
    let payload = URL_SAFE_NO_PAD.encode(claims.to_string());
    let msg = format!("{header}.{payload}");
    let sig = idp.key.sign(&SystemRandom::new(), msg.as_bytes()).unwrap();
    format!("{msg}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref()))
}

async fn idp() -> Arc<Idp> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let idp = Arc::new(Idp {
        issuer: issuer.clone(),
        key: EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap(),
        codes: Mutex::new(HashMap::new()),
    });
    let app = Router::new()
        .route(
            "/.well-known/openid-configuration",
            get(|State(i): State<Arc<Idp>>| async move {
                axum::Json(json!({
                    "issuer": i.issuer,
                    "authorization_endpoint": format!("{}/authorize", i.issuer),
                    "token_endpoint": format!("{}/token", i.issuer),
                    "jwks_uri": format!("{}/jwks", i.issuer),
                }))
            }),
        )
        .route(
            "/jwks",
            get(|State(i): State<Arc<Idp>>| async move {
                let point = i.key.public_key().as_ref().to_vec();
                axum::Json(json!({ "keys": [{
                    "kty": "EC", "crv": "P-256", "kid": "k1", "use": "sig", "alg": "ES256",
                    "x": URL_SAFE_NO_PAD.encode(&point[1..33]), "y": URL_SAFE_NO_PAD.encode(&point[33..]),
                }]}))
            }),
        )
        .route(
            "/token",
            post(|State(i): State<Arc<Idp>>, headers: HeaderMap, body: String| async move {
                let expected = format!("Basic {}", STANDARD.encode(format!("{CLIENT_ID}:s3cret+value")));
                if headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) != Some(expected.as_str()) {
                    return (StatusCode::UNAUTHORIZED, axum::Json(json!({ "error": "invalid_client" })));
                }
                let form: HashMap<String, String> = url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
                let Some((claims, challenge)) = i.codes.lock().unwrap().remove(&form["code"]) else {
                    return (StatusCode::BAD_REQUEST, axum::Json(json!({ "error": "invalid_grant" })));
                };
                let verifier = form.get("code_verifier").cloned().unwrap_or_default();
                let computed = URL_SAFE_NO_PAD.encode(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, verifier.as_bytes()));
                if computed != challenge || form["grant_type"] != "authorization_code" {
                    return (StatusCode::BAD_REQUEST, axum::Json(json!({ "error": "invalid_grant" })));
                }
                (StatusCode::OK, axum::Json(json!({ "access_token": "x", "token_type": "Bearer", "id_token": sign(&i, &claims) })))
            }),
        )
        .with_state(idp.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    idp
}

async fn app(idp: &Idp, link_by_email: bool) -> (Router, bragnan_db::Db) {
    let link = link_by_email.to_string();
    app_with(idp, &[("BRAGNAN_OIDC_LINK_BY_EMAIL", &link)]).await
}

/// An instance whose sign-in settings also carry `extra`.
async fn app_with(idp: &Idp, extra: &[(&str, &str)]) -> (Router, bragnan_db::Db) {
    let extra: HashMap<String, String> = extra
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-oidc-{}", uuid::Uuid::now_v7()));
    let issuer = idp.issuer.clone();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_OIDC_ISSUER" => Some(issuer.clone()),
        "BRAGNAN_OIDC_CLIENT_ID" => Some(CLIENT_ID.into()),
        "BRAGNAN_OIDC_CLIENT_SECRET" => Some(CLIENT_SECRET.into()),
        "BRAGNAN_OIDC_NAME" => Some("Example ID".into()),
        other => extra.get(other).cloned(),
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    (router(AppState::new(cfg, db.clone(), envelope)), db)
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

fn location(headers: &HeaderMap) -> String {
    headers[header::LOCATION].to_str().unwrap().to_owned()
}

/// Ada, the administrator: returns her cookie header and CSRF token.
async fn ada(app: &Router, db: &bragnan_db::Db) -> (String, String) {
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let body = json!({
        "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
        "display_name": "Ada", "locale": "en", "timezone": "UTC"
    });
    let (s, h, _) = call(
        app,
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (session, csrf) = (
        cookie(&h, "bragnan_session").unwrap(),
        cookie(&h, "bragnan_csrf").unwrap(),
    );
    (format!("bragnan_session={session}; bragnan_csrf={csrf}"), csrf)
}

/// The provider's side: checks the authorization request and issues a code for `claims`
/// (the request's nonce is used unless `claims` sets one).
fn authorize(idp: &Idp, url: &str, mut claims: Value) -> (String, String) {
    let url = url::Url::parse(url).unwrap();
    assert!(url.as_str().starts_with(&format!("{}/authorize?", idp.issuer)));
    let q: HashMap<String, String> = url.query_pairs().into_owned().collect();
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["client_id"], CLIENT_ID);
    assert_eq!(
        q["redirect_uri"],
        "http://localhost:3000/api/v1/auth/oidc/callback"
    );
    assert_eq!(q["scope"], "openid email profile");
    assert_eq!(q["code_challenge_method"], "S256");
    assert!(q["state"].starts_with("bgo_"));
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let base =
        json!({ "iss": idp.issuer, "aud": CLIENT_ID, "exp": now + 300, "iat": now, "nonce": q["nonce"] });
    for (k, v) in base.as_object().unwrap() {
        if claims.get(k).is_none() {
            claims[k] = v.clone();
        }
    }
    let code = format!("code-{}", uuid::Uuid::now_v7());
    idp.codes
        .lock()
        .unwrap()
        .insert(code.clone(), (claims, q["code_challenge"].clone()));
    (q["state"].clone(), code)
}

async fn start(app: &Router) -> (String, String) {
    let (s, h, _) = call(
        app,
        Request::get("/api/v1/auth/oidc/start")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(
        set.contains("HttpOnly") && set.contains("SameSite=Lax") && set.contains("Path=/api/v1/auth/oidc")
    );
    (location(&h), cookie(&h, "bragnan_oidc").unwrap())
}

async fn callback(app: &Router, state: &str, code: &str, cookies: &str) -> (String, HeaderMap) {
    let (s, h, _) = call(
        app,
        Request::get(format!("/api/v1/auth/oidc/callback?state={state}&code={code}"))
            .header(header::COOKIE, cookies)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    (location(&h), h)
}

fn sub(s: &str) -> Value {
    json!({ "sub": s, "email": "ada@example.test", "email_verified": true })
}

#[tokio::test]
async fn link_then_sign_in_with_the_provider() {
    let idp = idp().await;
    let (app, db) = app(&idp, false).await;
    let (_, _, st) = call(
        &app,
        Request::get("/api/v1/auth/oidc").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(
        st,
        json!({ "enabled": true, "name": "Example ID", "saml": null, "directory": null, "owner_sign_in": false,
                "first": false })
    );
    let (ada_cookie, csrf) = ada(&app, &db).await;
    let authed = |method: &str, uri: &str, body: Value| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &ada_cookie)
            .header("x-csrf-token", &csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap()
    };

    // Not linked yet: a verified email alone does not sign in (linking by email is off).
    let (url, binding) = start(&app).await;
    let (state, code) = authorize(&idp, &url, sub("ada-at-idp"));
    let (to, h) = callback(&app, &state, &code, &format!("bragnan_oidc={binding}")).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    assert!(cookie(&h, "bragnan_session").is_none());

    // Linking asks for the password, then a fresh sign-in at the provider.
    let (s, _, _) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/identities/oidc",
            json!({ "password": "nope" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, h, body) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/identities/oidc",
            json!({ "password": PASSWORD }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let url = body["url"].as_str().unwrap();
    assert!(url.contains("prompt=login"));
    let binding = cookie(&h, "bragnan_oidc").unwrap();
    let (state, code) = authorize(&idp, url, sub("ada-at-idp"));
    let (to, _) = callback(
        &app,
        &state,
        &code,
        &format!("{ada_cookie}; bragnan_oidc={binding}"),
    )
    .await;
    assert_eq!(to, "http://localhost:3000/account/security#oidc=linked");
    let (_, _, ids) = call(&app, authed("GET", "/api/v1/me/identities", Value::Null)).await;
    assert_eq!(ids.as_array().unwrap().len(), 1, "{ids}");
    assert_eq!(ids[0]["email"], "ada@example.test");

    // Now the provider signs Ada in, whatever email it reports later.
    let (url, binding) = start(&app).await;
    let (state, code) = authorize(
        &idp,
        &url,
        json!({ "sub": "ada-at-idp", "email": "ada@new.example" }),
    );
    let (to, h) = callback(&app, &state, &code, &format!("bragnan_oidc={binding}")).await;
    assert_eq!(to, "http://localhost:3000/");
    let session = cookie(&h, "bragnan_session").expect("session cookie");
    assert!(
        h.get_all(header::SET_COOKIE)
            .iter()
            .any(|v| v.to_str().unwrap().starts_with("bragnan_oidc=;")),
        "binding cookie cleared"
    );
    let (s, _, me) = call(
        &app,
        Request::get("/api/v1/me")
            .header(header::COOKIE, format!("bragnan_session={session}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(me["user"]["email"], "ada@example.test");

    // An attempt works once, and only in the browser that started it.
    let (to, _) = callback(&app, &state, &code, &format!("bragnan_oidc={binding}")).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=failed");
    let (url, _) = start(&app).await;
    let (state, code) = authorize(&idp, &url, sub("ada-at-idp"));
    // Another browser does not carry the cookie that started the attempt.
    let (to, _) = callback(&app, &state, &code, "bragnan_oidc=bgo_someone_else").await;
    assert_eq!(to, "http://localhost:3000/login#oidc=failed");
    let (to, _) = callback(&app, "bgo_unknown", "code", "").await;
    assert_eq!(to, "http://localhost:3000/login#oidc=failed");
    let (s, h, _) = call(
        &app,
        Request::get("/api/v1/auth/oidc/callback?error=access_denied")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        (s, location(&h).as_str()),
        (StatusCode::SEE_OTHER, "http://localhost:3000/login#oidc=failed")
    );

    // Tokens for another client, with a replayed nonce, from another issuer or expired are refused.
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    for bad in [
        json!({ "sub": "ada-at-idp", "aud": "someone-else" }),
        json!({ "sub": "ada-at-idp", "aud": [CLIENT_ID, "someone-else"] }),
        json!({ "sub": "ada-at-idp", "nonce": "guessed" }),
        json!({ "sub": "ada-at-idp", "iss": "https://evil.example" }),
        json!({ "sub": "ada-at-idp", "exp": now - 600 }),
    ] {
        let (url, binding) = start(&app).await;
        let (state, code) = authorize(&idp, &url, bad.clone());
        let (to, h) = callback(&app, &state, &code, &format!("bragnan_oidc={binding}")).await;
        assert_eq!(to, "http://localhost:3000/login#oidc=failed", "{bad}");
        assert!(cookie(&h, "bragnan_session").is_none());
    }

    // The same provider account cannot be linked to a second person.
    let (_, _, inv) = call(
        &app,
        authed(
            "POST",
            "/api/v1/invitations",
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
    let accept = json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                         "locale": "en", "timezone": "UTC" });
    let (s, h, _) = call(
        &app,
        Request::post("/api/v1/invitations/accept")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(accept.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (bob_session, bob_csrf) = (
        cookie(&h, "bragnan_session").unwrap(),
        cookie(&h, "bragnan_csrf").unwrap(),
    );
    let bob_cookie = format!("bragnan_session={bob_session}; bragnan_csrf={bob_csrf}");
    let (s, h, body) = call(
        &app,
        Request::post("/api/v1/me/identities/oidc")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &bob_cookie)
            .header("x-csrf-token", &bob_csrf)
            .body(Body::from(
                json!({ "password": "another long passphrase" }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (state, code) = authorize(&idp, body["url"].as_str().unwrap(), sub("ada-at-idp"));
    let binding = cookie(&h, "bragnan_oidc").unwrap();
    let (to, _) = callback(
        &app,
        &state,
        &code,
        &format!("{bob_cookie}; bragnan_oidc={binding}"),
    )
    .await;
    assert_eq!(to, "http://localhost:3000/account/security#oidc=taken");

    // Unlinking stops provider sign-in; the password still works.
    let id = ids[0]["id"].as_str().unwrap();
    let (s, _, _) = call(
        &app,
        authed("DELETE", &format!("/api/v1/me/identities/{id}"), Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (url, binding) = start(&app).await;
    let (state, code) = authorize(&idp, &url, sub("ada-at-idp"));
    let (to, _) = callback(&app, &state, &code, &format!("bragnan_oidc={binding}")).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
}

#[tokio::test]
async fn verified_email_links_and_two_step_sign_in_still_applies() {
    let idp = idp().await;
    let (app, db) = app(&idp, true).await;
    let (ada_cookie, csrf) = ada(&app, &db).await;
    let authed = |uri: &str, body: Value| {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &ada_cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };

    // An address the provider has not verified links nothing.
    let (url, binding) = start(&app).await;
    let (state, code) = authorize(
        &idp,
        &url,
        json!({ "sub": "ada-at-idp", "email": "ada@example.test", "email_verified": false }),
    );
    let (to, _) = callback(&app, &state, &code, &format!("bragnan_oidc={binding}")).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");

    // Ada turns on two-step sign-in.
    let (_, _, setup) = call(
        &app,
        authed("/api/v1/me/two-factor/setup", json!({ "password": PASSWORD })),
    )
    .await;
    let totp = bragnan_vault::totp::Totp::parse(setup["secret"].as_str().unwrap()).unwrap();
    let now = || time::OffsetDateTime::now_utc().unix_timestamp() as u64;
    let (s, _, _) = call(
        &app,
        authed(
            "/api/v1/me/two-factor/confirm",
            json!({ "code": totp.code_at(now()).0 }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // A verified address links on first sign-in ("email_verified" as a string, as some send it),
    // and the provider is not a way around the second step.
    let (url, binding) = start(&app).await;
    let (state, code) = authorize(
        &idp,
        &url,
        json!({ "sub": "ada-at-idp", "email": "ADA@example.test", "email_verified": "true" }),
    );
    let (to, h) = callback(&app, &state, &code, &format!("bragnan_oidc={binding}")).await;
    assert!(
        to.starts_with("http://localhost:3000/login#challenge=bgc_"),
        "{to}"
    );
    assert!(cookie(&h, "bragnan_session").is_none());
    let challenge = to.split("challenge=").nth(1).unwrap();
    // The confirm step used this time step's code; take the recovery path instead of waiting.
    let (_, _, codes) = call(
        &app,
        authed(
            "/api/v1/me/two-factor/recovery-codes",
            json!({ "password": PASSWORD, "code": totp.code_at(now() + 30).0 }),
        ),
    )
    .await;
    let recovery = codes["codes"][0].as_str().expect("recovery codes").to_owned();
    let body = json!({ "challenge": challenge, "recovery_code": recovery });
    let (s, h, _) = call(
        &app,
        Request::post("/api/v1/auth/login/second-factor")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(cookie(&h, "bragnan_session").is_some());
}

/// One whole sign-in at the provider for `claims`: where the browser lands, and the answer's headers.
async fn sign_in(app: &Router, idp: &Idp, claims: Value) -> (String, HeaderMap) {
    let (url, binding) = start(app).await;
    let (state, code) = authorize(idp, &url, claims);
    callback(app, &state, &code, &format!("bragnan_oidc={binding}")).await
}

/// The cookie header and CSRF token of the session an answer opened.
fn session_of(h: &HeaderMap) -> (String, String) {
    let (session, csrf) = (
        cookie(h, "bragnan_session").expect("session cookie"),
        cookie(h, "bragnan_csrf").expect("csrf cookie"),
    );
    (format!("bragnan_session={session}; bragnan_csrf={csrf}"), csrf)
}

async fn me(app: &Router, cookies: &str) -> Value {
    let (s, _, me) = call(
        app,
        Request::get("/api/v1/me")
            .header(header::COOKIE, cookies)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    me
}

async fn count(db: &bragnan_db::Db, sql: &'static str) -> i64 {
    bragnan_db::sqlx::query_scalar(sql)
        .fetch_one(db.system())
        .await
        .unwrap()
}

async fn set_password(app: &Router, session: &(String, String), body: Value) -> StatusCode {
    let (s, _, _) = call(
        app,
        Request::put("/api/v1/me/password")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &session.0)
            .header("x-csrf-token", &session.1)
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    s
}

const OWNER: (&str, &str) = ("BRAGNAN_OIDC_OWNER_SUBJECT", "owner-at-idp");
const CREATE: (&str, &str) = ("BRAGNAN_OIDC_CREATE_ACCOUNTS", "true");

#[tokio::test]
async fn the_expected_subject_becomes_the_first_administrator() {
    let idp = idp().await;
    let (app, db) = app_with(&idp, &[OWNER]).await;
    let (_, _, st) = call(
        &app,
        Request::get("/api/v1/auth/oidc").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(st["owner_sign_in"], true);
    // A setup link was handed out earlier: it stops working once the owner is in.
    bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap();

    // Anyone else the provider lets through gets nothing on an instance nobody set up.
    let stranger = json!({ "sub": "someone-else", "email": "eve@example.test", "email_verified": true });
    let (to, h) = sign_in(&app, &idp, stranger).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    assert!(cookie(&h, "bragnan_session").is_none());
    // Without an address there is no account to create.
    let (to, _) = sign_in(&app, &idp, json!({ "sub": "owner-at-idp" })).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 0);
    assert_eq!(count(&db, "SELECT count(*) FROM tenants").await, 0);

    let owner = json!({ "sub": "owner-at-idp", "email": "Grace@Example.test", "name": " Grace Hopper ", "locale": "fr-FR" });
    let (to, h) = sign_in(&app, &idp, owner.clone()).await;
    assert_eq!(to, "http://localhost:3000/");
    let session = session_of(&h);
    let me_ = me(&app, &session.0).await;
    assert_eq!(me_["user"]["email"], "grace@example.test");
    assert_eq!(me_["user"]["display_name"], "Grace Hopper");
    assert_eq!(me_["user"]["last_name"], "Hopper");
    assert_eq!(me_["user"]["locale"], "fr");
    assert_eq!(me_["role"]["key"], "owner");
    assert_eq!(me_["user"]["has_password"], false);
    assert_eq!(me_["workspaces"].as_array().unwrap().len(), 1);
    assert!(me_["agent"]["id"].is_string());
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM bootstrap_tokens WHERE used_at IS NULL AND expires_at > now()"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM audit_log WHERE action = 'bootstrap.complete' AND outcome = 'success'
               AND metadata->>'reason' = 'oidc_owner'"
        )
        .await,
        1
    );
    let (_, _, st) = call(
        &app,
        Request::get("/api/v1/auth/oidc").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(st["owner_sign_in"], false, "only while nobody is set up");

    // Later sign-ins find the same person; the stranger is still nobody.
    let (to, _) = sign_in(&app, &idp, owner).await;
    assert_eq!(to, "http://localhost:3000/");
    let stranger = json!({ "sub": "someone-else", "email": "eve@example.test", "email_verified": true });
    let (to, _) = sign_in(&app, &idp, stranger).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 1);
}

/// Only the owner of a hosted instance is told where its subscription is (ADR-0148).
#[tokio::test]
async fn the_owner_of_a_hosted_instance_finds_the_hosting_account() {
    const ACCOUNT: &str = "https://hosting.example.test/account";
    let idp = idp().await;
    let hosted = [
        OWNER,
        ("BRAGNAN_OIDC_CREATE_ACCOUNTS", "true"),
        ("BRAGNAN_CLOUD_ACCOUNT_URL", ACCOUNT),
    ];
    let (app, _db) = app_with(&idp, &hosted).await;
    let status = Request::get("/api/v1/auth/oidc").body(Body::empty()).unwrap();
    assert_eq!(call(&app, status).await.2["first"], true);
    let person = |sub: &str| {
        let email = format!("{sub}@example.test");
        json!({ "sub": sub, "email": email, "email_verified": true, "name": "Ada Lovelace" })
    };
    let (_, h) = sign_in(&app, &idp, person("owner-at-idp")).await;
    let owner = me(&app, &session_of(&h).0).await;
    assert_eq!(owner["role"]["key"], "owner");
    assert_eq!(owner["hosting_account_url"], ACCOUNT);
    let (_, h) = sign_in(&app, &idp, person("a-colleague")).await;
    let other = me(&app, &session_of(&h).0).await;
    assert_ne!(other["role"]["key"], "owner");
    assert!(other["hosting_account_url"].is_null());

    // An instance people host themselves has no such page, and its own sign-in comes first.
    let (app, _db) = app_with(&idp, &[OWNER]).await;
    let status = Request::get("/api/v1/auth/oidc").body(Body::empty()).unwrap();
    assert_eq!(call(&app, status).await.2["first"], false);
    let (_, h) = sign_in(&app, &idp, person("owner-at-idp")).await;
    assert!(me(&app, &session_of(&h).0).await["hosting_account_url"].is_null());
}

/// The owner of a hosted instance reads their subscription, told by the hosting service (ADR-0148).
#[tokio::test]
async fn the_owner_of_a_hosted_instance_reads_the_subscription() {
    const KEY: &str = "brs_0123456789abcdefghij0123456789abcdefghij";
    const PATH: &str = "/api/v1/admin/subscription";
    // The hosting service: it answers what `told` holds, to whoever shows the key, and counts the calls.
    type Told = Arc<Mutex<(StatusCode, Value, u32)>>;
    let example: Value = serde_json::from_str(include_str!(
        "../../../contracts/cloud/v1/examples/valid/subscription.Subscription.solo.json"
    ))
    .unwrap();
    let told: Told = Arc::new(Mutex::new((StatusCode::SERVICE_UNAVAILABLE, Value::Null, 0)));
    let service = Router::new()
        .route(
            "/v1/subscription",
            get(|State(told): State<Told>, headers: HeaderMap| async move {
                let mut told = told.lock().unwrap();
                told.2 += 1;
                let shown = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
                if shown != Some(&format!("Bearer {KEY}")) {
                    return (StatusCode::UNAUTHORIZED, axum::Json(Value::Null));
                }
                (told.0, axum::Json(told.1.clone()))
            }),
        )
        .with_state(told.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1/subscription", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });

    let idp = idp().await;
    let hosted = [
        OWNER,
        ("BRAGNAN_OIDC_CREATE_ACCOUNTS", "true"),
        ("BRAGNAN_CLOUD_ACCOUNT_URL", "https://hosting.example.com/account"),
        ("BRAGNAN_CLOUD_SUBSCRIPTION_URL", url.as_str()),
        ("BRAGNAN_CLOUD_SUBSCRIPTION_KEY", KEY),
    ];
    let person = |sub: &str| {
        let email = format!("{sub}@example.test");
        json!({ "sub": sub, "email": email, "email_verified": true, "name": "Ada Lovelace" })
    };
    let ask = async |app: &Router, cookies: &str| {
        let req = Request::get(PATH).header(header::COOKIE, cookies);
        let (status, _, body) = call(app, req.body(Body::empty()).unwrap()).await;
        (status, body)
    };

    let (app, _db) = app_with(&idp, &hosted).await;
    let (_, h) = sign_in(&app, &idp, person("owner-at-idp")).await;
    let owner = session_of(&h).0;
    assert_eq!(me(&app, &owner).await["hosting_subscription"], true);

    // The service does not answer: the page of the account is still there, and the next look asks again.
    let (status, view) = ask(&app, &owner).await;
    assert_eq!(status, StatusCode::OK);
    assert!(view["subscription"].is_null() && view["disk"].is_null());
    assert_eq!(view["account_url"], "https://hosting.example.com/account");
    assert_eq!(view["people"], 1);

    (told.lock().unwrap().0, told.lock().unwrap().1) = (StatusCode::OK, example.clone());
    let (_, view) = ask(&app, &owner).await;
    assert_eq!(view["subscription"], example);
    assert!(
        view["disk"]["total_bytes"].as_u64().unwrap() > 0,
        "its server is its own"
    );
    // Looked at twice, asked once.
    ask(&app, &owner).await;
    assert_eq!(told.lock().unwrap().2, 2);
    assert!(!view.to_string().contains(KEY), "the key stays on the server");

    // Nobody else, whatever they run.
    let (_, h) = sign_in(&app, &idp, person("a-colleague")).await;
    let other = session_of(&h).0;
    assert_eq!(me(&app, &other).await["hosting_subscription"], false);
    assert_eq!(ask(&app, &other).await.0, StatusCode::FORBIDDEN);

    // An instance people host themselves has nothing of the kind.
    let (app, _db) = app_with(&idp, &[OWNER]).await;
    let (_, h) = sign_in(&app, &idp, person("owner-at-idp")).await;
    let owner = session_of(&h).0;
    assert_eq!(me(&app, &owner).await["hosting_subscription"], false);
    assert_eq!(ask(&app, &owner).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_expected_subject_gets_nothing_on_an_instance_already_set_up() {
    let idp = idp().await;
    let (app, db) = app_with(&idp, &[OWNER]).await;
    ada(&app, &db).await;
    for email in ["grace@example.test", "ada@example.test"] {
        let claims = json!({ "sub": "owner-at-idp", "email": email, "email_verified": true });
        let (to, h) = sign_in(&app, &idp, claims).await;
        assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
        assert!(cookie(&h, "bragnan_session").is_none());
    }
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 1);
    assert_eq!(count(&db, "SELECT count(*) FROM user_identities").await, 0);
}

#[tokio::test]
async fn two_first_sign_ins_at_once_create_one_instance() {
    let idp = idp().await;
    let (app, db) = app_with(&idp, &[OWNER]).await;
    let owner = json!({ "sub": "owner-at-idp", "email": "grace@example.test" });
    let (url_a, binding_a) = start(&app).await;
    let (url_b, binding_b) = start(&app).await;
    let (state_a, code_a) = authorize(&idp, &url_a, owner.clone());
    let (state_b, code_b) = authorize(&idp, &url_b, owner);
    let (cookie_a, cookie_b) = (
        format!("bragnan_oidc={binding_a}"),
        format!("bragnan_oidc={binding_b}"),
    );
    let ((to_a, _), (to_b, _)) = tokio::join!(
        callback(&app, &state_a, &code_a, &cookie_a),
        callback(&app, &state_b, &code_b, &cookie_b),
    );
    assert_eq!(to_a, "http://localhost:3000/");
    assert_eq!(to_b, "http://localhost:3000/");
    assert_eq!(count(&db, "SELECT count(*) FROM tenants").await, 1);
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 1);
    assert_eq!(count(&db, "SELECT count(*) FROM user_identities").await, 1);
}

#[tokio::test]
async fn the_provider_creates_accounts_only_when_the_operator_allows_it() {
    let idp = idp().await;
    let bob = json!({ "sub": "bob-at-idp", "email": "bob@example.test", "email_verified": true, "name": "Bob",
            "given_name": "Bob Lee", "family_name": "Swagger" });

    // Off by default: a person the instance does not know stays out.
    let (app, db) = app(&idp, false).await;
    ada(&app, &db).await;
    let (to, _) = sign_in(&app, &idp, bob.clone()).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 1);

    // Allowed, but nobody set the instance up: there is no instance to join yet.
    let (app, db) = app_with(&idp, &[CREATE]).await;
    let (to, _) = sign_in(&app, &idp, bob.clone()).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 0);

    ada(&app, &db).await;
    // An address the provider did not verify, or gave none: no account.
    let unverified = json!({ "sub": "carol-at-idp", "email": "carol@example.test", "email_verified": false });
    let (to, _) = sign_in(&app, &idp, unverified).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    let (to, _) = sign_in(&app, &idp, json!({ "sub": "carol-at-idp" })).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    // An address that already has an account is not taken over (linking by email is off).
    let ada_twin = json!({ "sub": "not-ada", "email": "ada@example.test", "email_verified": true });
    let (to, _) = sign_in(&app, &idp, ada_twin).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=no_account");
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 1);

    let (to, h) = sign_in(&app, &idp, bob.clone()).await;
    assert_eq!(to, "http://localhost:3000/");
    let session = session_of(&h);
    let me_ = me(&app, &session.0).await;
    assert_eq!(me_["user"]["email"], "bob@example.test");
    // Its first and last names are taken as they are, not from the whole one.
    assert_eq!(me_["user"]["first_name"], "Bob Lee");
    assert_eq!(me_["user"]["last_name"], "Swagger");
    assert_eq!(me_["user"]["display_name"], "Bob Lee Swagger");
    assert_eq!(me_["role"]["key"], "member");
    assert_eq!(me_["user"]["has_password"], false);
    assert_eq!(me_["workspaces"].as_array().unwrap().len(), 1);
    assert_eq!(me_["workspaces"][0]["kind"], "personal");
    assert_eq!(count(&db, "SELECT count(*) FROM tenants").await, 1);
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM audit_log WHERE action = 'auth.oidc.account_created'"
        )
        .await,
        1
    );
    // The second visit signs the same person in.
    let (to, _) = sign_in(&app, &idp, bob).await;
    assert_eq!(to, "http://localhost:3000/");
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 2);

    // A disabled account stays out, and is not created again.
    bragnan_db::sqlx::query("UPDATE users SET disabled_at = now() WHERE email = 'bob@example.test'")
        .execute(db.system())
        .await
        .unwrap();
    let bob = json!({ "sub": "bob-at-idp", "email": "bob@example.test", "email_verified": true });
    let (to, h) = sign_in(&app, &idp, bob).await;
    assert_eq!(to, "http://localhost:3000/login#oidc=failed");
    assert!(cookie(&h, "bragnan_session").is_none());
    assert_eq!(count(&db, "SELECT count(*) FROM users").await, 2);
}

#[tokio::test]
async fn an_account_made_by_the_provider_sets_its_first_password() {
    let idp = idp().await;
    let (app, db) = app_with(&idp, &[CREATE]).await;
    let ada_session = ada(&app, &db).await;
    let bob = json!({ "sub": "bob-at-idp", "email": "bob@example.test", "email_verified": true });
    let (_, h) = sign_in(&app, &idp, bob.clone()).await;
    let session = session_of(&h);
    let (_, h) = sign_in(&app, &idp, bob.clone()).await;
    let other_session = session_of(&h);

    // The usual rules apply to the first password too.
    assert_eq!(
        set_password(&app, &session, json!({ "new_password": "short" })).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // A session that has been open for a while proves less: sign in again first.
    bragnan_db::sqlx::query(
        "UPDATE sessions SET created_at = now() - interval '11 minutes'
         WHERE user_id = (SELECT id FROM users WHERE email = 'bob@example.test')",
    )
    .execute(db.system())
    .await
    .unwrap();
    assert_eq!(
        set_password(&app, &session, json!({ "new_password": PASSWORD })).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(me(&app, &session.0).await["user"]["has_password"], false);

    let (_, h) = sign_in(&app, &idp, bob).await;
    let session = session_of(&h);
    assert_eq!(
        set_password(&app, &session, json!({ "new_password": PASSWORD })).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(me(&app, &session.0).await["user"]["has_password"], true);
    // The other browsers are signed out; this one stays.
    let (s, _, _) = call(
        &app,
        Request::get("/api/v1/me")
            .header(header::COOKIE, &other_session.0)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // From now on the current password is asked.
    let next = "another correct horse staple";
    assert_eq!(
        set_password(&app, &session, json!({ "new_password": next })).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        set_password(
            &app,
            &session,
            json!({ "current_password": "not the password", "new_password": next })
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        set_password(
            &app,
            &session,
            json!({ "current_password": PASSWORD, "new_password": next })
        )
        .await,
        StatusCode::NO_CONTENT
    );
    let login = |password: &str| {
        Request::post("/api/v1/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": "bob@example.test", "password": password }).to_string(),
            ))
            .unwrap()
    };
    let (s, _, _) = call(&app, login(PASSWORD)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, body) = call(&app, login(next)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM audit_log WHERE action IN ('auth.password.set', 'auth.password.change')
               AND outcome = 'success'"
        )
        .await,
        2
    );

    // An API token acts for scripts: it never changes the password.
    let (s, _, token) = call(
        &app,
        Request::post("/api/v1/me/tokens")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &ada_session.0)
            .header("x-csrf-token", &ada_session.1)
            .body(Body::from(
                json!({ "name": "script", "access": "full", "expires_in_days": 1, "password": PASSWORD })
                    .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{token}");
    let (s, _, _) = call(
        &app,
        Request::put("/api/v1/me/password")
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", token["token"].as_str().unwrap()),
            )
            .body(Body::from(
                json!({ "current_password": PASSWORD, "new_password": next }).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}
