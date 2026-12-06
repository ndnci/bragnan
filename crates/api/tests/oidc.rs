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
        "BRAGNAN_OIDC_LINK_BY_EMAIL" => Some(link_by_email.to_string()),
        _ => None,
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
        "display_name": "Ada", "agent_name": "Nova", "locale": "en", "timezone": "UTC"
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
    assert_eq!(st, json!({ "enabled": true, "name": "Example ID" }));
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
    assert_eq!(to, "http://localhost:3000/#oidc=linked");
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
                         "agent_name": "Max", "locale": "en", "timezone": "UTC" });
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
    assert_eq!(to, "http://localhost:3000/#oidc=taken");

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
