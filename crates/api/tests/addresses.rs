//! Addresses on the instance's own domain (ADR-0074), against a stand-in Relaynest that answers
//! like the real API (the shapes of relaynest apps/api: providers, domains, mailboxes, identities,
//! aliases with `expiresAt`, messages, webhooks) and a stand-in DNS over HTTPS resolver.
//! Administrators set up the domain; each person reaches their own addresses and messages and
//! nobody else's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::Body,
    extract::{Query, State},
};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const TOKEN: &str = "rn_ABCDEFGHIJ_0123456789abcdefghij0123456789ABCDEFGHIJ";
const DOMAIN: &str = "mail.example.test";

#[derive(Default)]
struct Fake {
    providers: Vec<Value>,
    domains: Vec<Value>,
    mailboxes: Vec<Uuid>,
    identities: HashMap<Uuid, Value>,
    aliases: HashMap<Uuid, Value>,
    messages: Vec<Value>,
    sent: HashMap<String, Value>,
    webhooks: Vec<(String, HeaderMap, String)>,
    /// What the stand-in resolver publishes: (name, type) → values.
    dns: HashMap<(String, String), Vec<String>>,
}

type Shared = Arc<Mutex<Fake>>;

fn authorized(h: &HeaderMap) -> bool {
    h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {TOKEN}"))
}

fn refused(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({ "errors": [{ "code": code, "message": code }] })),
    )
}

fn records() -> Vec<Value> {
    vec![
        json!({ "type": "MX", "name": DOMAIN, "value": "inbound.provider.test", "priority": 10, "purpose": "mx", "required": true, "status": "pending" }),
        json!({ "type": "TXT", "name": DOMAIN, "value": "v=spf1 include:provider.test ~all", "purpose": "spf", "required": true, "spfMechanism": "include:provider.test", "status": "pending" }),
        json!({ "type": "CNAME", "name": format!("rn1._domainkey.{DOMAIN}"), "value": "rn1.dkim.provider.test", "purpose": "dkim", "required": true, "status": "pending" }),
        json!({ "type": "TXT", "name": format!("_dmarc.{DOMAIN}"), "value": "v=DMARC1; p=none; adkim=r; aspf=r", "purpose": "dmarc", "required": false, "status": "pending" }),
    ]
}

async fn handle(
    State(s): State<Shared>,
    method: http::Method,
    uri: http::Uri,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> (StatusCode, Json<Value>) {
    let path = uri.path().to_owned();
    if path == "/dns-query" {
        let key = (q["name"].clone(), q["type"].clone());
        let code = match key.1.as_str() {
            "MX" => 15,
            "TXT" => 16,
            _ => 5,
        };
        let f = s.lock().unwrap();
        let answer: Vec<Value> = f
            .dns
            .get(&key)
            .into_iter()
            .flatten()
            .map(|d| json!({ "name": key.0, "type": code, "TTL": 300, "data": d }))
            .collect();
        return (StatusCode::OK, Json(json!({ "Status": 0, "Answer": answer })));
    }
    if let Some(rest) = path.strip_prefix("/api/webhooks/") {
        s.lock().unwrap().webhooks.push((
            rest.to_owned(),
            headers,
            String::from_utf8_lossy(&body).into_owned(),
        ));
        return (StatusCode::ACCEPTED, Json(json!({ "received": true })));
    }
    if !authorized(&headers) {
        return refused(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let b: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let mut f = s.lock().unwrap();
    let parts: Vec<&str> = path.trim_start_matches("/api/v1/").split('/').collect();
    match (method.as_str(), parts.as_slice()) {
        ("GET", ["token", "self"]) => (StatusCode::OK, Json(json!({ "type": "token" }))),
        ("GET", ["provider-definitions"]) => (
            StatusCode::OK,
            Json(json!([{
                "key": "resend", "kind": "email", "displayName": "Resend", "maturity": "stable",
                "docsUrl": "https://resend.com/docs", "description": "Sends with Resend.",
                "configFields": [{ "key": "apiKey", "type": "secret", "required": true }],
                "secretFields": ["apiKey"]
            }])),
        ),
        ("POST", ["providers"]) => {
            if b["config"]["apiKey"].as_str().unwrap_or("").len() < 5 {
                return refused(StatusCode::UNPROCESSABLE_ENTITY, "provider_config_invalid");
            }
            let id = Uuid::now_v7();
            f.providers
                .push(json!({ "id": id, "providerKey": b["providerKey"] }));
            (StatusCode::CREATED, Json(json!({ "id": id })))
        }
        ("DELETE", ["providers", id]) => {
            f.providers.retain(|p| p["id"] != *id);
            (StatusCode::NO_CONTENT, Json(Value::Null))
        }
        ("POST", ["domains"]) => {
            if b["name"] == "taken.example.test" {
                return refused(StatusCode::CONFLICT, "domain_existing_mx");
            }
            let d =
                json!({ "id": Uuid::now_v7(), "name": b["name"], "status": "pending", "records": records() });
            f.domains.push(d.clone());
            (StatusCode::CREATED, Json(d))
        }
        ("GET", ["domains", id]) | ("POST", ["domains", id, "check"]) => {
            match f.domains.iter().find(|d| d["id"] == *id) {
                Some(d) => (StatusCode::OK, Json(d.clone())),
                None => refused(StatusCode::NOT_FOUND, "not_found"),
            }
        }
        ("POST", ["mailboxes"]) => {
            let id = Uuid::now_v7();
            f.mailboxes.push(id);
            (StatusCode::CREATED, Json(json!({ "id": id, "name": b["name"] })))
        }
        ("DELETE", ["mailboxes", id]) => {
            f.mailboxes.retain(|m| m.to_string() != *id);
            (StatusCode::NO_CONTENT, Json(Value::Null))
        }
        ("POST", ["identities" | "aliases"]) => {
            let address = b["address"].as_str().unwrap().to_owned();
            let in_use = f
                .identities
                .values()
                .chain(f.aliases.values())
                .any(|v| v["address"] == address);
            if in_use {
                return refused(StatusCode::CONFLICT, "address_in_use");
            }
            let id = Uuid::now_v7();
            let mut v = b.clone();
            v["id"] = json!(id);
            if parts[0] == "identities" {
                f.identities.insert(id, v.clone());
            } else {
                f.aliases.insert(id, v.clone());
            }
            (StatusCode::CREATED, Json(v))
        }
        ("DELETE", ["identities" | "aliases", id]) => {
            let id: Uuid = id.parse().unwrap();
            let gone = f.identities.remove(&id).or_else(|| f.aliases.remove(&id));
            if gone.is_some() {
                (StatusCode::NO_CONTENT, Json(Value::Null))
            } else {
                refused(StatusCode::NOT_FOUND, "not_found")
            }
        }
        ("GET", ["messages"]) => {
            let data: Vec<Value> = f
                .messages
                .iter()
                .filter(|m| m["mailboxId"].as_str() == q.get("mailboxId").map(String::as_str))
                .cloned()
                .collect();
            let total = data.len();
            (
                StatusCode::OK,
                Json(
                    json!({ "data": data, "meta": { "total": total, "perPage": 25, "currentPage": 1, "lastPage": 1 } }),
                ),
            )
        }
        ("GET", ["messages", id]) => match f.messages.iter().find(|m| m["id"] == *id) {
            Some(m) => {
                let mut d = m.clone();
                d["textBody"] = json!("Your code is 123456.");
                d["recipients"] = json!([{ "kind": "to", "address": m["to"][0] }]);
                d["attachments"] = json!([]);
                (StatusCode::OK, Json(d))
            }
            None => refused(StatusCode::NOT_FOUND, "not_found"),
        },
        ("POST", ["messages", "send"]) => {
            let key = headers
                .get("idempotency-key")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            if let Some(m) = f.sent.get(&key) {
                return (StatusCode::ACCEPTED, Json(m.clone()));
            }
            let m = json!({
                "id": Uuid::now_v7(), "direction": "outbound", "status": "queued", "mailboxId": null,
                "identityId": b["identityId"], "subject": b["subject"], "fromAddress": b["from"],
                "createdAt": "2026-12-18T10:00:00.000Z", "to": b["to"], "body": b["text"]
            });
            f.sent.insert(key, m.clone());
            (StatusCode::ACCEPTED, Json(m))
        }
        _ => refused(StatusCode::NOT_FOUND, "not_found"),
    }
}

async fn stand_in() -> (String, Shared) {
    let shared: Shared = Arc::default();
    let app = Router::new().fallback(handle).with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), shared)
}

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

async fn json_of(app: &Router, r: Request<Body>) -> (StatusCode, Value) {
    let (s, _, body) = call(app, r).await;
    (s, serde_json::from_str(&body).unwrap_or(Value::Null))
}

/// An instance with Ada (administrator) and Bob, and Relaynest when `relaynest` is given.
async fn instance(relaynest: Option<&str>) -> (Router, (String, String), (String, String)) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-addresses-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let url = relaynest.map(str::to_owned);
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_RELAYNEST_URL" => url.clone(),
        "BRAGNAN_RELAYNEST_TOKEN" if url.is_some() => Some(TOKEN.into()),
        "BRAGNAN_DNS_JSON_URL" => url.as_ref().map(|u| format!("{u}/dns-query")),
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
    (app, ada, cookies(&h))
}

#[tokio::test]
async fn without_relaynest_people_are_told_why() {
    let (app, ada, bob) = instance(None).await;
    let (s, v) = json_of(&app, req("GET", "/api/v1/me/addresses", &bob, Value::Null)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["unavailable"], "not_installed");
    let (s, v) = json_of(&app, req("GET", "/api/v1/admin/addresses", &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["installed"], false);
    let (s, _) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/me/addresses",
            &bob,
            json!({ "kind": "main", "local_part": "bob" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Nothing is passed on to a Relaynest that is not there.
    let (s, _, _) = call(
        &app,
        public("/api/v1/relaynest/api/webhooks/inbound/x", json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_administrators_set_up_the_domain() {
    let (url, _) = stand_in().await;
    let (app, _, bob) = instance(Some(&url)).await;
    for (method, uri, body) in [
        ("GET", "/api/v1/admin/addresses", Value::Null),
        (
            "POST",
            "/api/v1/admin/addresses/domain",
            json!({ "provider": "resend", "config": { "apiKey": "re_12345" }, "domain": DOMAIN }),
        ),
        ("POST", "/api/v1/admin/addresses/check", Value::Null),
    ] {
        let (s, _) = json_of(&app, req(method, uri, &bob, body)).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

#[tokio::test]
async fn the_domain_is_set_up_and_its_records_are_looked_up() {
    let (url, fake) = stand_in().await;
    let (app, ada, bob) = instance(Some(&url)).await;
    let (s, v) = json_of(&app, req("GET", "/api/v1/admin/addresses", &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["installed"], true);
    assert_eq!(v["reachable"], true);
    assert_eq!(v["providers"][0]["key"], "resend");
    assert_eq!(v["providers"][0]["config_fields"][0]["type"], "secret");
    let (_, v) = json_of(&app, req("GET", "/api/v1/me/addresses", &bob, Value::Null)).await;
    assert_eq!(v["unavailable"], "no_domain");

    // A provider's settings Relaynest refuses, and a domain that receives mail elsewhere.
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/addresses/domain",
            &ada,
            json!({ "provider": "resend", "config": { "apiKey": "x" }, "domain": DOMAIN }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["field"], "config", "{v}");
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/addresses/domain",
            &ada,
            json!({ "provider": "resend", "config": { "apiKey": "re_12345" }, "domain": "taken.example.test" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["code"], "existing_mx", "{v}");
    assert!(
        fake.lock().unwrap().providers.is_empty(),
        "the provider is taken back"
    );

    // MX and SPF published (SPF with another mechanism too), DKIM not yet, DMARC stricter.
    {
        let mut f = fake.lock().unwrap();
        f.dns.insert(
            (DOMAIN.into(), "MX".into()),
            vec!["10 inbound.provider.test.".into()],
        );
        f.dns.insert(
            (DOMAIN.into(), "TXT".into()),
            vec![r#""v=spf1 include:other.test " "include:provider.test -all""#.into()],
        );
        f.dns.insert(
            (format!("_dmarc.{DOMAIN}"), "TXT".into()),
            vec![r#""v=DMARC1; p=reject""#.into()],
        );
    }
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/addresses/domain",
            &ada,
            json!({ "provider": "resend", "config": { "apiKey": "re_12345" }, "domain": "Mail.Example.Test." }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["name"], DOMAIN);
    assert_eq!(v["ready"], false, "DKIM is missing");
    let found: HashMap<String, bool> = v["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["purpose"].as_str().unwrap().to_owned(),
                r["found"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(found["mx"], true);
    assert_eq!(found["spf"], true);
    assert_eq!(found["dkim"], false);
    assert_eq!(found["dmarc"], true);
    // A second domain is refused.
    let (s, _) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/addresses/domain",
            &ada,
            json!({ "provider": "resend", "config": { "apiKey": "re_12345" }, "domain": "other.example.test" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    fake.lock().unwrap().dns.insert(
        (format!("rn1._domainkey.{DOMAIN}"), "CNAME".into()),
        vec!["rn1.dkim.provider.test.".into()],
    );
    let (s, v) = json_of(
        &app,
        req("POST", "/api/v1/admin/addresses/check", &ada, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["ready"], true);
    let (_, v) = json_of(&app, req("GET", "/api/v1/me/addresses", &bob, Value::Null)).await;
    assert!(v["unavailable"].is_null(), "{v}");
    assert_eq!(v["domain"], DOMAIN);
}

async fn with_domain() -> (Router, (String, String), (String, String), Shared) {
    let (url, fake) = stand_in().await;
    let (app, ada, bob) = instance(Some(&url)).await;
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/addresses/domain",
            &ada,
            json!({ "provider": "resend", "config": { "apiKey": "re_12345" }, "domain": DOMAIN }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    (app, ada, bob, fake)
}

fn create(who: &(String, String), body: Value) -> Request<Body> {
    req("POST", "/api/v1/me/addresses", who, body)
}

#[tokio::test]
async fn each_person_has_their_own_addresses_and_nobody_else_reaches_them() {
    let (app, ada, bob, fake) = with_domain().await;

    // The main address comes first; reserved and malformed names are refused.
    let (s, v) = json_of(
        &app,
        create(&ada, json!({ "kind": "alias", "local_part": "shop" })),
    )
    .await;
    assert_eq!(
        (s, v["fields"][0]["code"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("main_first"))
    );
    for bad in ["postmaster", "a..b", "Bad Name", ""] {
        let (s, v) = json_of(&app, create(&ada, json!({ "kind": "main", "local_part": bad }))).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}: {v}");
    }
    let (s, main) = json_of(&app, create(&ada, json!({ "kind": "main", "local_part": "Ada" }))).await;
    assert_eq!(s, StatusCode::CREATED, "{main}");
    assert_eq!(main["address"], format!("ada@{DOMAIN}"));
    let (s, v) = json_of(
        &app,
        create(&ada, json!({ "kind": "main", "local_part": "ada2" })),
    )
    .await;
    assert_eq!(
        (s, v["fields"][0]["code"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("main_exists"))
    );
    let (s, alias) = json_of(
        &app,
        create(
            &ada,
            json!({ "kind": "alias", "local_part": "shop", "note": "Shopping" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{alias}");
    let (s, temp) = json_of(&app, create(&ada, json!({ "kind": "temporary", "hours": 2 }))).await;
    assert_eq!(s, StatusCode::CREATED, "{temp}");
    assert!(temp["expires_at"].is_string());
    let (s, _) = json_of(&app, create(&ada, json!({ "kind": "temporary", "hours": 721 }))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    {
        let f = fake.lock().unwrap();
        let a = f
            .aliases
            .values()
            .find(|a| a["address"] == temp["address"])
            .unwrap();
        assert!(a["expiresAt"].is_string(), "Relaynest is told when it expires");
        let identity = f.identities.values().next().unwrap();
        assert_eq!(identity["displayName"], "Ada");
        assert!(
            f.identities
                .values()
                .all(|i| !i.to_string().to_lowercase().contains("bragnan"))
        );
    }

    // Bob: Ada's name is taken, his own works; he sees only his own.
    let (s, v) = json_of(&app, create(&bob, json!({ "kind": "main", "local_part": "ada" }))).await;
    assert_eq!(
        (s, v["fields"][0]["code"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("taken"))
    );
    let (s, _) = json_of(&app, create(&bob, json!({ "kind": "main", "local_part": "bob" }))).await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, v) = json_of(&app, req("GET", "/api/v1/me/addresses", &bob, Value::Null)).await;
    let bobs: Vec<&str> = v["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["address"].as_str().unwrap())
        .collect();
    assert_eq!(bobs, [format!("bob@{DOMAIN}")]);
    let (s, _) = json_of(
        &app,
        req(
            "DELETE",
            &format!("/api/v1/me/addresses/{}", alias["id"].as_str().unwrap()),
            &bob,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "Bob cannot remove Ada's alias");
    assert_eq!(fake.lock().unwrap().aliases.len(), 2);

    // A message for Ada: she reads it, Bob does not, even with its id.
    let ada_mailbox = fake
        .lock()
        .unwrap()
        .identities
        .values()
        .find(|i| i["address"] == format!("ada@{DOMAIN}"))
        .unwrap()["mailboxId"]
        .clone();
    let message = Uuid::now_v7();
    fake.lock().unwrap().messages.push(json!({
        "id": message, "direction": "inbound", "status": "received", "mailboxId": ada_mailbox,
        "subject": "Your code", "fromAddress": "shop@seller.test", "snippet": "Your code is",
        "hasAttachments": false, "isRead": false, "receivedAt": "2026-12-18T09:00:00.000Z",
        "createdAt": "2026-12-18T09:00:00.000Z", "to": [format!("shop@{DOMAIN}")]
    }));
    let (s, v) = json_of(
        &app,
        req("GET", "/api/v1/me/addresses/messages", &ada, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["messages"][0]["subject"], "Your code");
    let (s, v) = json_of(
        &app,
        req("GET", "/api/v1/me/addresses/messages", &bob, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["messages"].as_array().unwrap().len(), 0);
    let (s, v) = json_of(
        &app,
        req(
            "GET",
            &format!("/api/v1/me/addresses/messages/{message}"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["text"], "Your code is 123456.");
    let (s, _) = json_of(
        &app,
        req(
            "GET",
            &format!("/api/v1/me/addresses/messages/{message}"),
            &bob,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "Bob cannot read Ada's message");

    // Sending: from one's own addresses only, once per key.
    let send = |who: &(String, String), from: Value, key: &str| {
        let mut r = req(
            "POST",
            "/api/v1/me/addresses/messages",
            who,
            json!({ "from": from, "to": ["friend@elsewhere.test"], "subject": "Hello", "text": "Hi there." }),
        );
        r.headers_mut().insert("idempotency-key", key.parse().unwrap());
        r
    };
    let (s, v) = json_of(&app, send(&bob, json!(format!("ada@{DOMAIN}")), "key-0000001")).await;
    assert_eq!(
        (s, v["fields"][0]["code"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("not_yours"))
    );
    let (s, v) = json_of(&app, send(&ada, alias["address"].clone(), "key-0000002")).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["from"], alias["address"]);
    let (s, _) = json_of(&app, send(&ada, alias["address"].clone(), "key-0000002")).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(fake.lock().unwrap().sent.len(), 1, "the same key sends once");

    // The main address goes last.
    let (s, _) = json_of(
        &app,
        req(
            "DELETE",
            &format!("/api/v1/me/addresses/{}", main["id"].as_str().unwrap()),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    for id in [&alias["id"], &temp["id"], &main["id"]] {
        let (s, _) = json_of(
            &app,
            req(
                "DELETE",
                &format!("/api/v1/me/addresses/{}", id.as_str().unwrap()),
                &ada,
                Value::Null,
            ),
        )
        .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    }
    let f = fake.lock().unwrap();
    assert!(f.aliases.is_empty());
    assert_eq!(f.identities.len(), 1, "only Bob's is left");
    assert_eq!(f.mailboxes.len(), 1);
}

#[tokio::test]
async fn providers_reach_relaynest_webhooks_and_nothing_else() {
    let (app, _, _, fake) = with_domain().await;
    let r = Request::post("/api/v1/relaynest/api/webhooks/inbound/abc-123?x=1")
        .header(header::CONTENT_TYPE, "application/json")
        .header("svix-signature", "v1,signed")
        .header(header::COOKIE, "bragnan_session=secret")
        .body(Body::from(r#"{"type":"email.received"}"#))
        .unwrap();
    let (s, _, body) = call(&app, r).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{body}");
    {
        let f = fake.lock().unwrap();
        let (path, headers, body) = &f.webhooks[0];
        assert_eq!(path, "inbound/abc-123");
        assert_eq!(headers.get("svix-signature").unwrap(), "v1,signed");
        assert!(
            headers.get(header::COOKIE).is_none(),
            "Bragnan's cookies stay here"
        );
        assert_eq!(body, r#"{"type":"email.received"}"#);
    }
    // Only the webhooks, and no way out of them.
    for path in [
        "/api/v1/relaynest/api/v1/domains",
        "/api/v1/relaynest/api/webhooks/../v1/domains",
    ] {
        let (s, _, _) = call(&app, public(path, json!({}))).await;
        assert!(
            s == StatusCode::NOT_FOUND || s == StatusCode::METHOD_NOT_ALLOWED,
            "{path}: {s}"
        );
    }
    assert_eq!(fake.lock().unwrap().webhooks.len(), 1);
}
