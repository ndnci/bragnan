//! Passkeys (B-010) with a software authenticator: registration, sign-in, replay, cloned keys,
//! wrong origins, removal.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, Ed25519KeyPair, KeyPair};
use axum::{Router, body::Body};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use ciborium::Value as Cbor;
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const ORIGIN: &str = "http://localhost:3000";
const PASSWORD: &str = "correct horse battery staple";

/// One way to answer a sign-in challenge.
type Case = dyn Fn(&mut Authenticator, &Value) -> Value;

enum Key {
    Es(EcdsaKeyPair),
    Ed(Ed25519KeyPair),
}

/// A software authenticator holding one credential.
struct Authenticator {
    id: Vec<u8>,
    key: Key,
    count: u32,
}

impl Authenticator {
    fn new(ed: bool) -> Self {
        let key = if ed {
            Key::Ed(Ed25519KeyPair::generate().unwrap())
        } else {
            Key::Es(EcdsaKeyPair::generate(&ECDSA_P256_SHA256_ASN1_SIGNING).unwrap())
        };
        Self {
            id: uuid::Uuid::now_v7().as_bytes().to_vec(),
            key,
            count: 0,
        }
    }

    fn cose(&self) -> Vec<u8> {
        let i = |v: i64| Cbor::Integer(v.into());
        let map = match &self.key {
            Key::Es(k) => {
                let p = k.public_key().as_ref();
                vec![
                    (i(1), i(2)),
                    (i(3), i(-7)),
                    (i(-1), i(1)),
                    (i(-2), Cbor::Bytes(p[1..33].to_vec())),
                    (i(-3), Cbor::Bytes(p[33..].to_vec())),
                ]
            }
            Key::Ed(k) => vec![
                (i(1), i(1)),
                (i(3), i(-8)),
                (i(-1), i(6)),
                (i(-2), Cbor::Bytes(k.public_key().as_ref().to_vec())),
            ],
        };
        let mut out = Vec::new();
        ciborium::into_writer(&Cbor::Map(map), &mut out).unwrap();
        out
    }

    fn auth_data(&self, flags: u8, attested: bool) -> Vec<u8> {
        let mut d = digest(&SHA256, b"localhost").as_ref().to_vec();
        d.push(flags);
        d.extend(self.count.to_be_bytes());
        if attested {
            d.extend([0u8; 16]);
            d.extend((self.id.len() as u16).to_be_bytes());
            d.extend(&self.id);
            d.extend(self.cose());
        }
        d
    }

    fn create(&self, options: &Value, origin: &str, flags: u8) -> Value {
        let client =
            json!({ "type": "webauthn.create", "challenge": options["challenge"], "origin": origin })
                .to_string();
        let object = Cbor::Map(vec![
            (Cbor::Text("fmt".into()), Cbor::Text("none".into())),
            (Cbor::Text("attStmt".into()), Cbor::Map(vec![])),
            (
                Cbor::Text("authData".into()),
                Cbor::Bytes(self.auth_data(flags, true)),
            ),
        ]);
        let mut att = Vec::new();
        ciborium::into_writer(&object, &mut att).unwrap();
        json!({
            "id": URL_SAFE_NO_PAD.encode(&self.id),
            "client_data_json": URL_SAFE_NO_PAD.encode(client),
            "attestation_object": URL_SAFE_NO_PAD.encode(att),
            "transports": ["internal", "made-up"],
        })
    }

    fn get(&mut self, options: &Value, origin: &str, user: Option<&str>) -> Value {
        self.count += 1;
        let client = json!({ "type": "webauthn.get", "challenge": options["challenge"], "origin": origin })
            .to_string();
        let data = self.auth_data(0x05, false);
        let mut msg = data.clone();
        msg.extend(digest(&SHA256, client.as_bytes()).as_ref());
        let sig = match &self.key {
            Key::Es(k) => k.sign(&SystemRandom::new(), &msg).unwrap().as_ref().to_vec(),
            Key::Ed(k) => k.sign(&msg).as_ref().to_vec(),
        };
        json!({
            "id": URL_SAFE_NO_PAD.encode(&self.id),
            "client_data_json": URL_SAFE_NO_PAD.encode(client),
            "authenticator_data": URL_SAFE_NO_PAD.encode(data),
            "signature": URL_SAFE_NO_PAD.encode(sig),
            "user_handle": user,
        })
    }
}

async fn app() -> (Router, bragnan_db::Db) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-passkeys-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some(ORIGIN.into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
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

fn post(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn passkeys_register_sign_in_and_refuse_replays() {
    let (app, db) = app().await;
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let (_, h, _) = call(
        &app,
        post(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "agent_name": "Nova", "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let (session, csrf) = (
        cookie(&h, "bragnan_session").unwrap(),
        cookie(&h, "bragnan_csrf").unwrap(),
    );
    let ada_cookie = format!("bragnan_session={session}; bragnan_csrf={csrf}");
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
    let (_, _, me) = call(&app, authed("GET", "/api/v1/me", Value::Null)).await;
    let user_id: uuid::Uuid = me["user"]["id"].as_str().unwrap().parse().unwrap();
    let handle = URL_SAFE_NO_PAD.encode(user_id.as_bytes());

    // Adding a passkey asks for the password.
    let (s, _, _) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/passkeys/options",
            json!({ "password": "nope" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, options) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/passkeys/options",
            json!({ "password": PASSWORD }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{options}");
    assert_eq!(options["rp"]["id"], "localhost");
    assert_eq!(options["user"]["id"], handle);
    assert_eq!(options["attestation"], "none");
    assert_eq!(options["authenticatorSelection"]["userVerification"], "required");

    // Wrong origin or no user verification: refused (and the challenge is not spent by a bad request
    // before its checks, so the good answer still works).
    let laptop = Authenticator::new(false);
    let bad = laptop.create(&options, "https://evil.example", 0x45);
    let (s, _, _) = call(
        &app,
        authed("POST", "/api/v1/me/passkeys", json!({ "credential": bad })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let bad = laptop.create(&options, ORIGIN, 0x41);
    let (s, _, _) = call(
        &app,
        authed("POST", "/api/v1/me/passkeys", json!({ "credential": bad })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let good = laptop.create(&options, ORIGIN, 0x45);
    let (s, _, saved) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/passkeys",
            json!({ "name": "Laptop", "credential": good.clone() }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{saved}");
    assert_eq!(
        (saved["name"].as_str(), saved["synced"].as_bool()),
        (Some("Laptop"), Some(false))
    );
    // The ceremony works once.
    let (s, _, _) = call(
        &app,
        authed("POST", "/api/v1/me/passkeys", json!({ "credential": good })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // A second, synced Ed25519 passkey; the first one is excluded from the new ceremony.
    let (_, _, options) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/passkeys/options",
            json!({ "password": PASSWORD }),
        ),
    )
    .await;
    assert_eq!(options["excludeCredentials"].as_array().unwrap().len(), 1);
    let mut phone = Authenticator::new(true);
    let (s, _, saved) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/passkeys",
            json!({ "name": "Phone", "credential": phone.create(&options, ORIGIN, 0x4d) }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(saved["synced"], true);
    let (_, _, list) = call(&app, authed("GET", "/api/v1/me/passkeys", Value::Null)).await;
    assert_eq!(list.as_array().unwrap().len(), 2);

    // Signing in: no password, no email.
    let mut laptop = laptop;
    let (s, _, options) = call(&app, post("/api/v1/auth/passkey/options", json!({}))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(options["rpId"], "localhost");
    let answer = laptop.get(&options, ORIGIN, Some(&handle));
    let (s, h, body) = call(
        &app,
        post("/api/v1/auth/passkey", json!({ "credential": answer.clone() })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let session = cookie(&h, "bragnan_session").expect("session");
    let (s, _, me) = call(
        &app,
        Request::get("/api/v1/me")
            .header(header::COOKIE, format!("bragnan_session={session}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        (s, me["user"]["email"].as_str()),
        (StatusCode::OK, Some("ada@example.test"))
    );
    // A replayed answer is refused.
    let (s, _, _) = call(
        &app,
        post("/api/v1/auth/passkey", json!({ "credential": answer })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // The Ed25519 passkey works too.
    let (_, _, options) = call(
        &app,
        post("/api/v1/auth/passkey/options", json!({ "client": "cli" })),
    )
    .await;
    let (s, _, body) = call(
        &app,
        post(
            "/api/v1/auth/passkey",
            json!({ "credential": phone.get(&options, ORIGIN, None) }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        body["refresh_token"].as_str().unwrap().starts_with("bgr_"),
        "device sessions get tokens"
    );

    // Refused: another site, a forged signature, someone else's handle, a counter going back, an
    // unknown key.
    let cases: Vec<Box<Case>> = vec![
        Box::new(|a, o| a.get(o, "https://evil.example", None)),
        Box::new(|a, o| {
            let mut v = a.get(o, ORIGIN, None);
            let mut sig = URL_SAFE_NO_PAD.decode(v["signature"].as_str().unwrap()).unwrap();
            let last = sig.len() - 1;
            sig[last] ^= 1;
            v["signature"] = json!(URL_SAFE_NO_PAD.encode(sig));
            v
        }),
        Box::new(|a, o| {
            a.get(
                o,
                ORIGIN,
                Some(&URL_SAFE_NO_PAD.encode(uuid::Uuid::now_v7().as_bytes())),
            )
        }),
        Box::new(|a, o| {
            a.count = 0; // a copy of the key that has not seen the newer uses
            a.get(o, ORIGIN, None)
        }),
        Box::new(|_, o| Authenticator::new(false).get(o, ORIGIN, None)),
    ];
    for (n, case) in cases.iter().enumerate() {
        let (_, _, options) = call(&app, post("/api/v1/auth/passkey/options", json!({}))).await;
        let before = laptop.count;
        let answer = case(&mut laptop, &options);
        laptop.count = laptop.count.max(before);
        let (s, _, _) = call(
            &app,
            post("/api/v1/auth/passkey", json!({ "credential": answer })),
        )
        .await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "case {n}");
    }

    // Removed passkeys stop working.
    let id = list
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Laptop")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (s, _, _) = call(
        &app,
        authed("DELETE", &format!("/api/v1/me/passkeys/{id}"), Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, options) = call(&app, post("/api/v1/auth/passkey/options", json!({}))).await;
    let (s, _, _) = call(
        &app,
        post(
            "/api/v1/auth/passkey",
            json!({ "credential": laptop.get(&options, ORIGIN, None) }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}
