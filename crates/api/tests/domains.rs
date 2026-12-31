//! Domains of the instance (ADR-0075), against a stand-in DNS over HTTPS resolver: only
//! administrators manage them, a domain is verified by its records, Caddy's question says yes
//! only for verified extra domains, and the main domain cannot be removed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Query, State},
};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const MAIN: &str = "bragnan.example.test";
const SERVER: &str = "203.0.113.10";

/// What the stand-in resolver publishes: (name, type) → values, as the DNS JSON API gives them.
type Dns = Arc<Mutex<HashMap<(String, String), Vec<String>>>>;

async fn resolve(State(dns): State<Dns>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let name = q["name"].trim_end_matches('.').to_owned();
    let kind = q["type"].clone();
    let code = match kind.as_str() {
        "A" => 1,
        "AAAA" => 28,
        "CNAME" => 5,
        "TXT" => 16,
        _ => 0,
    };
    let data = dns
        .lock()
        .unwrap()
        .get(&(name.clone(), kind))
        .cloned()
        .unwrap_or_default();
    Json(json!({
        "Status": if data.is_empty() { 3 } else { 0 },
        "Answer": data.iter().map(|d| json!({ "name": format!("{name}."), "type": code, "TTL": 300, "data": d })).collect::<Vec<_>>(),
    }))
}

async fn stand_in() -> (String, Dns) {
    let dns: Dns = Arc::default();
    let app = Router::new()
        .route("/dns-query", axum::routing::get(resolve))
        .with_state(dns.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/dns-query"), dns)
}

fn publish(dns: &Dns, name: &str, kind: &str, value: &str) {
    dns.lock()
        .unwrap()
        .insert((name.to_owned(), kind.to_owned()), vec![value.to_owned()]);
}

async fn call(app: &Router, req: Request<axum::body::Body>) -> (StatusCode, HeaderMap, String) {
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

fn req(method: &str, uri: &str, who: &(String, String), body: Value) -> Request<axum::body::Body> {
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
            axum::body::Body::empty()
        } else {
            axum::body::Body::from(body.to_string())
        })
        .unwrap()
}

fn public(uri: &str, body: Value) -> Request<axum::body::Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(body.to_string()))
        .unwrap()
}

fn ask(domain: &str) -> Request<axum::body::Body> {
    Request::get(format!("/api/v1/domains/allowed?domain={domain}"))
        .body(axum::body::Body::empty())
        .unwrap()
}

async fn json_of(app: &Router, r: Request<axum::body::Body>) -> (StatusCode, Value) {
    let (s, _, body) = call(app, r).await;
    (s, serde_json::from_str(&body).unwrap_or(Value::Null))
}

/// An instance on https://bragnan.example.test with Ada (administrator) and Bob.
async fn instance(dns: &str) -> (Router, Db, (String, String), (String, String)) {
    instance_with(dns, None).await
}

/// The same, reached the way `install.sh way-in` wrote.
async fn instance_with(dns: &str, way_in: Option<&str>) -> (Router, Db, (String, String), (String, String)) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-domains-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let dns = dns.to_owned();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some(format!("https://{MAIN}")),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_DNS_JSON_URL" => Some(dns.clone()),
        "BRAGNAN_WAY_IN" => way_in.map(str::to_owned),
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
    (app, db, ada, cookies(&h))
}

fn field_code(v: &Value) -> String {
    v["fields"][0]["code"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test]
async fn only_administrators_manage_the_domains() {
    let (dns, _) = stand_in().await;
    let (app, _, _, bob) = instance(&dns).await;
    let id = Uuid::now_v7();
    for (method, uri, body) in [
        ("GET", "/api/v1/admin/domains".to_owned(), Value::Null),
        (
            "POST",
            "/api/v1/admin/domains".to_owned(),
            json!({ "domain": "old.example.test" }),
        ),
        ("POST", format!("/api/v1/admin/domains/{id}/check"), Value::Null),
        ("POST", format!("/api/v1/admin/domains/{id}/mail"), Value::Null),
        (
            "PUT",
            format!("/api/v1/admin/domains/{id}/pages"),
            json!({ "on": true }),
        ),
        (
            "POST",
            format!("/api/v1/admin/domains/{id}/main"),
            json!({ "password": PASSWORD }),
        ),
        (
            "POST",
            format!("/api/v1/admin/domains/{id}/platform"),
            Value::Null,
        ),
        ("POST", format!("/api/v1/admin/domains/{id}/settled"), Value::Null),
        ("DELETE", format!("/api/v1/admin/domains/{id}"), Value::Null),
    ] {
        let (s, _) = json_of(&app, req(method, &uri, &bob, body)).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

#[tokio::test]
async fn a_domain_is_verified_by_its_records_and_only_then_served() {
    let (dns_url, dns) = stand_in().await;
    let (app, db, ada, _) = instance(&dns_url).await;
    publish(&dns, MAIN, "A", SERVER);

    // Names are normalized; the main domain, addresses and wildcards are refused.
    for (name, code) in [
        (MAIN, "is_main"),
        ("203.0.113.5", "ip_address"),
        ("*.example.test", "wildcard"),
        ("intranet", "not_public"),
    ] {
        let (s, v) = json_of(
            &app,
            req("POST", "/api/v1/admin/domains", &ada, json!({ "domain": name })),
        )
        .await;
        assert!(s.is_client_error(), "{name}: {s} {v}");
        assert_eq!(field_code(&v), code, "{name}: {v}");
    }
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/domains",
            &ada,
            json!({ "domain": "https://Old.Example.TEST./" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["domain"], "old.example.test");
    assert_eq!(v["status"], "pending");
    let id = v["id"].as_str().unwrap().to_owned();
    let txt = v["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["purpose"] == "ownership")
        .expect("ownership record")
        .clone();
    assert_eq!(txt["type"], "TXT");
    assert_eq!(txt["name"], "_bragnan.old.example.test");
    let address = v["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["purpose"] == "address")
        .expect("address record")
        .clone();
    assert_eq!(address["type"], "A");
    assert_eq!(address["value"], SERVER);
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            "/api/v1/admin/domains",
            &ada,
            json!({ "domain": "old.example.test" }),
        ),
    )
    .await;
    assert_eq!(
        (s, field_code(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, "taken".into()),
        "{v}"
    );

    // Not verified yet: Caddy gets no certificate for it and email cannot use it.
    let (s, _) = json_of(&app, ask("old.example.test")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            &format!("/api/v1/admin/domains/{id}/mail"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(
        (s, field_code(&v)),
        (StatusCode::CONFLICT, "not_verified".into()),
        "{v}"
    );

    // Nothing published: each record says what is missing.
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            &format!("/api/v1/admin/domains/{id}/check"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["domain"]["status"], "pending");
    assert!(
        v["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["problem"] == "missing"),
        "{v}"
    );

    // A wrong address, then the right records.
    publish(
        &dns,
        "_bragnan.old.example.test",
        "TXT",
        &format!("\"{}\"", txt["value"].as_str().unwrap()),
    );
    publish(&dns, "old.example.test", "A", "198.51.100.7");
    let (_, v) = json_of(
        &app,
        req(
            "POST",
            &format!("/api/v1/admin/domains/{id}/check"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(v["domain"]["status"], "pending", "{v}");
    let reach = v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["purpose"] == "address")
        .unwrap()
        .clone();
    assert_eq!(reach["problem"], "wrong_value", "{v}");
    publish(&dns, "old.example.test", "A", SERVER);
    let (_, v) = json_of(
        &app,
        req(
            "POST",
            &format!("/api/v1/admin/domains/{id}/check"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(v["domain"]["status"], "verified", "{v}");

    // Verified: Caddy's question says yes and gives the main address; the main domain and an
    // unknown name get no.
    let (s, v) = json_of(&app, ask("old.example.test")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["main"], format!("https://{MAIN}"));
    let (s, _) = json_of(&app, ask(MAIN)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = json_of(&app, ask("unknown.example.test")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Email may use it now.
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            &format!("/api/v1/admin/domains/{id}/mail"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["use_for_mail"], true);

    // Without the manager or a platform, the main domain changes by hand only.
    let (s, v) = json_of(
        &app,
        req(
            "POST",
            &format!("/api/v1/admin/domains/{id}/main"),
            &ada,
            json!({ "password": PASSWORD }),
        ),
    )
    .await;
    assert_eq!(
        (s, field_code(&v)),
        (StatusCode::CONFLICT, "not_automatic".into()),
        "{v}"
    );

    let (s, v) = json_of(&app, req("GET", "/api/v1/admin/domains", &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["main"], MAIN);
    assert_eq!(v["serving"], "manual");
    assert_eq!(v["domains"].as_array().unwrap().len(), 1);

    // The daily check: a domain that no longer points here is failing and no longer served, and
    // comes back once it does again.
    publish(&dns, "old.example.test", "A", "198.51.100.7");
    let lost = bragnan_domains::recheck(db.system(), &dns_url, MAIN)
        .await
        .unwrap();
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0].domain, "old.example.test");
    assert_eq!(lost[0].error, "wrong_value");
    let (s, _) = json_of(&app, ask("old.example.test")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(
        bragnan_domains::recheck(db.system(), &dns_url, MAIN)
            .await
            .unwrap()
            .is_empty()
    );
    publish(&dns, "old.example.test", "A", SERVER);
    assert!(
        bragnan_domains::recheck(db.system(), &dns_url, MAIN)
            .await
            .unwrap()
            .is_empty()
    );
    let (s, _) = json_of(&app, ask("old.example.test")).await;
    assert_eq!(s, StatusCode::OK);

    // Removed: it is no longer served.
    let (s, _, _) = call(
        &app,
        req(
            "DELETE",
            &format!("/api/v1/admin/domains/{id}"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = json_of(&app, ask("old.example.test")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = json_of(&app, req("GET", "/api/v1/admin/domains", &ada, Value::Null)).await;
    assert_eq!(v["domains"].as_array().unwrap().len(), 0);

    // Each step is in the audit log.
    let (_, v) = json_of(
        &app,
        req("GET", "/api/v1/admin/audit?limit=50", &ada, Value::Null),
    )
    .await;
    let actions: Vec<&str> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["action"].as_str())
        .collect();
    for action in [
        "admin.domains.add",
        "admin.domains.verify",
        "admin.domains.mail",
        "admin.domains.remove",
    ] {
        assert!(actions.contains(&action), "{action} in {actions:?}");
    }
}

#[tokio::test]
async fn the_main_domain_cannot_be_removed() {
    let (dns, _) = stand_in().await;
    let (app, db, ada, _) = instance(&dns).await;
    // A row for the main domain, as a former main domain kept after a change would be.
    let id = Uuid::now_v7();
    bragnan_db::sqlx::query(
        "INSERT INTO instance_domains (id, tenant_id, domain, token, status, verified_at)
         SELECT $1, id, $2, $3, 'verified', now() FROM tenants LIMIT 1",
    )
    .bind(id)
    .bind(MAIN)
    .bind("0123456789abcdef0123456789abcdef")
    .execute(db.system())
    .await
    .unwrap();
    let (s, v) = json_of(
        &app,
        req(
            "DELETE",
            &format!("/api/v1/admin/domains/{id}"),
            &ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(
        (s, field_code(&v)),
        (StatusCode::CONFLICT, "is_main".into()),
        "{v}"
    );
    // Nor is it served as an extra domain.
    let (s, _) = json_of(&app, ask(MAIN)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_way_in_without_an_open_port_is_said() {
    let (dns, _) = stand_in().await;
    for (written, said) in [
        (None, Value::Null),
        (Some("tailscale"), json!("tailscale")),
        (Some("tailscale-public"), json!("tailscale_public")),
        (Some("cloudflare"), json!("cloudflare")),
    ] {
        let (app, _, ada, _) = instance_with(&dns, written).await;
        let (s, v) = json_of(&app, req("GET", "/api/v1/admin/domains", &ada, Value::Null)).await;
        assert_eq!((s, &v["way_in"]), (StatusCode::OK, &said), "{v}");
        // Nothing here can change the main domain: no manager, no platform.
        assert_eq!(v["can_make_main"], json!(false));
    }
}

/// What still calls a former main domain is answered, noted, and shown until an administrator says it is changed.
#[tokio::test]
async fn a_former_main_domain_is_answered_and_what_uses_it_is_listed() {
    const OLD: &str = "old.example.test";
    let (dns, _) = stand_in().await;
    let (app, db, ada, bob) = instance(&dns).await;
    let read = || req("GET", "/api/v1/admin/domains", &ada, Value::Null);
    let (_, v) = json_of(&app, read()).await;
    assert_eq!(v["former"], Value::Null);
    assert_eq!(v["to_change"], json!([]), "nothing here knows the address yet");

    let asked = json!({ "name": "Watch", "access": "read", "expires_in_days": 30, "password": "another long passphrase" });
    let (s, key) = json_of(&app, req("POST", "/api/v1/me/tokens", &bob, asked)).await;
    assert_eq!(s, StatusCode::CREATED, "{key}");
    let key = key["token"].as_str().unwrap().to_owned();
    let by = |host: &str, key: &str| {
        Request::get("/api/v1/me")
            .header(header::HOST, host)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .body(axum::body::Body::empty())
            .unwrap()
    };
    let item = |v: &Value, what: &str| {
        let all = v["to_change"].as_array().unwrap().clone();
        all.into_iter().find(|i| i["what"] == what).unwrap_or_default()
    };

    let id = Uuid::now_v7();
    bragnan_db::sqlx::query(
        "INSERT INTO instance_domains (id, tenant_id, domain, token, status, verified_at, main_until)
         SELECT $1, id, $2, $3, 'verified', now(), now() FROM tenants LIMIT 1",
    )
    .bind(id)
    .bind(OLD)
    .bind("0123456789abcdef0123456789abcdef")
    .execute(db.system())
    .await
    .unwrap();
    // The main domain, a name nobody proved, and a key that is not good leave nothing.
    for (host, key, status) in [
        (MAIN, key.as_str(), StatusCode::OK),
        ("invented.example.test", key.as_str(), StatusCode::OK),
        (OLD, "bgk_not-a-key", StatusCode::UNAUTHORIZED),
    ] {
        assert_eq!(json_of(&app, by(host, key)).await.0, status, "{host}");
    }
    let (_, v) = json_of(&app, read()).await;
    assert_eq!(v["former"]["domain"], OLD, "{v}");
    let programs = item(&v, "programs");
    assert_eq!(
        (&programs["count"], &programs["by"], &programs["called"]),
        (&json!(1), &json!("people"), &Value::Null),
        "{v}"
    );

    // By the former domain: answered, and said.
    let answered = json_of(&app, by(&format!("{OLD}:443"), &key)).await.0;
    assert_eq!(answered, StatusCode::OK);
    let (_, v) = json_of(&app, read()).await;
    assert_eq!(item(&v, "programs")["called"], OLD, "{v}");

    // Everything is changed: the list goes away, until something calls again.
    let settle = format!("/api/v1/admin/domains/{id}/settled");
    let (s, v) = json_of(&app, req("POST", &settle, &ada, Value::Null)).await;
    assert_eq!((s, &v["former"]), (StatusCode::OK, &Value::Null), "{v}");
    bragnan_domains::moves::note(db.system(), OLD, "chat_sms")
        .await
        .unwrap();
    let (_, v) = json_of(&app, read()).await;
    assert_eq!(v["former"]["domain"], OLD);
    // It was removed here, and still calls.
    assert_eq!(item(&v, "chat_sms")["called"], OLD, "{v}");
}
