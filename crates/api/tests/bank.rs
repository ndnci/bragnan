// cspell:ignore Boulangerie Libell Librairie Montant Nordlys Virement salaire
//! Bank accounts (ADR-0216) through the API, against stand-in services on this computer: a bank of Europe with the person's own
//! key and their yes at the bank, SimpleFIN with a token that works once, statement files; the assistant's tool; a bank that
//! always fails is left alone in the end; and nobody reaching another person's accounts. Keys and addresses are never
//! returned, nor the number of an account.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der};
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::RsaKeyPair;
use axum::{Router, body::Body};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bragnan_api::{AppState, router};
use bragnan_bank::store::GIVES_UP;
use bragnan_bank::sync;
use bragnan_bank::testing::{self as standin, Standin, line};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::{Envelope, Keyring};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const JSON: &str = "application/json";

#[derive(Clone)]
struct Who {
    session: String,
    csrf: String,
}

impl Who {
    fn from(h: &HeaderMap) -> Self {
        let cookie = |name: &str| {
            h.get_all(header::SET_COOKIE)
                .iter()
                .find_map(|v| {
                    let pair = v.to_str().ok()?.split(';').next()?;
                    pair.strip_prefix(&format!("{name}=")).map(str::to_owned)
                })
                .unwrap()
        };
        Who {
            session: cookie("bragnan_session"),
            csrf: cookie("bragnan_csrf"),
        }
    }
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn send(
    app: &Router,
    w: &Who,
    method: &str,
    uri: &str,
    kind: &str,
    body: Body,
) -> (StatusCode, HeaderMap, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, kind)
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
        )
        .header("x-csrf-token", &w.csrf)
        .body(body)
        .unwrap();
    call(app, req).await
}

struct Instance {
    app: Router,
    db: bragnan_db::Db,
    envelope: Envelope,
    settings: bragnan_bank::Settings,
    ada: Who,
    bob: Who,
}

impl Instance {
    async fn ada(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        self.by(&self.ada, method, uri, body).await
    }

    async fn by(&self, w: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let body = if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        };
        let uri = format!("/api/v1/bank{uri}");
        let (s, _, v) = send(&self.app, w, method, &uri, JSON, body).await;
        (s, v)
    }

    async fn file(&self, path: &str, query: &[(&str, &str)], text: &str) -> (StatusCode, Value) {
        let query: String = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(query)
            .finish();
        let uri = format!("/api/v1/bank/{path}?{query}");
        let body = Body::from(text.to_owned());
        let (s, _, v) = send(
            &self.app,
            &self.ada,
            "POST",
            &uri,
            "application/octet-stream",
            body,
        )
        .await;
        (s, v)
    }

    async fn overview(&self) -> Value {
        let (s, v) = self.ada("GET", "", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    /// The first look begins by itself: waits for its end.
    async fn read(&self) -> Value {
        for _ in 0..100 {
            let v = self.overview().await;
            let s = &v["sources"][0];
            if s["reading"] == false && (!s["synced_at"].is_null() || s["status"] != "ok") {
                return v;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the bank was not read");
    }

    /// Day and amount of the lines found.
    async fn lines(&self, query: &str) -> Vec<String> {
        let (s, v) = self.ada("GET", &format!("/lines?{query}"), Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let all = v["lines"].as_array().unwrap();
        all.iter()
            .map(|l| format!("{} {}", l["day"].as_str().unwrap(), l["amount"].as_str().unwrap()))
            .collect()
    }

    /// Everything is due, then the worker comes by.
    async fn worker(&self) -> usize {
        sqlx::query("UPDATE bank_sources SET next_sync_at = now() WHERE next_sync_at <> 'infinity'")
            .execute(self.db.system())
            .await
            .unwrap();
        sync::due(&self.db, &self.envelope, &self.settings, 10)
            .await
            .unwrap()
    }

    /// Ada's key, then her bank: the address where it sent her back.
    async fn connect(&self, body: Value) -> String {
        let key = json!({ "application_id": "cf589be3-3755-465b-a8df-a90a16a31403", "key": pem() });
        let (s, v) = self.ada("PUT", "/key", key).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert!(!v.to_string().contains("PRIVATE"), "{v}");
        let (s, v) = self.ada("POST", "/connect", body).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        self.back(v["url"].as_str().unwrap(), &self.ada).await
    }

    async fn back(&self, url: &str, w: &Who) -> String {
        let url = url::Url::parse(url).unwrap();
        let uri = format!("{}?{}", url.path(), url.query().unwrap());
        let (s, h, _) = send(&self.app, w, "GET", &uri, JSON, Body::empty()).await;
        assert_eq!(s, StatusCode::SEE_OTHER);
        h[header::LOCATION].to_str().unwrap().to_owned()
    }
}

/// A key like the one that Enable Banking gives.
fn pem() -> String {
    let pair = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
    let der: Pkcs8V1Der<'_> = pair.as_der().unwrap();
    let body = STANDARD.encode(der.as_ref());
    format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\n")
}

async fn instance(bank: &Standin, on: bool) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-bank-{}", uuid::Uuid::now_v7()));
    let api = format!("{}/enable", bank.url);
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_FEATURE_BANK_ACCOUNTS" => Some(if on { "on" } else { "off" }.into()),
        "BRAGNAN_BANK_ENABLE_API_URL" => Some(api.clone()),
        _ => None,
    })
    .expect("config");
    bank.set_redirect("http://localhost:3000/api/v1/bank/back");
    let settings = bragnan_bank::Settings::from_config(&cfg);
    let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope.clone()));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let public = |uri: &str, body: Value| {
        Request::post(uri)
            .header(header::CONTENT_TYPE, JSON)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let setup = json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada", "locale": "en", "timezone": "Europe/Paris" });
    let (_, h, _) = call(&app, public("/api/v1/setup/bootstrap", setup)).await;
    let ada = Who::from(&h);
    // Bob shares a workspace with Ada: it gives no access to her accounts.
    let body = |v: Value| Body::from(v.to_string());
    let home = body(json!({ "kind": "family", "name": "Home" }));
    let (_, _, home) = send(&app, &ada, "POST", "/api/v1/workspaces", JSON, home).await;
    let bob = body(json!({ "email": "bob@example.test", "workspace_id": home["id"], "role": "member" }));
    let (_, _, invited) = send(&app, &ada, "POST", "/api/v1/invitations", JSON, bob).await;
    let link = invited["link"].as_str().unwrap();
    let accept = json!({ "token": link.split("token=").nth(1).unwrap(), "display_name": "Bob",
                         "password": "another long passphrase", "locale": "en", "timezone": "UTC" });
    let (_, h, _) = call(&app, public("/api/v1/invitations/accept", accept)).await;
    Instance {
        app,
        db,
        envelope,
        settings,
        ada,
        bob: Who::from(&h),
    }
}

const CSV: &str = "Date;Libell\u{e9};Montant\n04/05/2026;Carte Boulangerie;-2,50\n04/05/2026;Carte Boulangerie;-2,50\n\
                   28/05/2026;Virement salaire;2 100,00\n";

fn lines_of_the_bank() -> Vec<Value> {
    vec![
        line("1", "2026-05-04", true, "42.10", "Harbour Market", "Card 1234"),
        line("2", "2026-05-12", true, "9.9", "Caf\u{e9} du Port", "Card 1234"),
        line("3", "2026-05-28", false, "2100", "Nordlys", "Salary of May"),
    ]
}

#[tokio::test]
async fn a_bank_of_europe_is_read_after_a_yes_at_the_bank() {
    let bank = standin::start().await;
    bank.set_lines(lines_of_the_bank());
    let i = instance(&bank, true).await;
    // Without a key, no bank is asked anything.
    let (s, v) = i.ada("GET", "/banks?country=FR", Value::Null).await;
    assert_eq!(
        (s, &v["fields"][0]["field"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("key"))
    );
    assert!(bank.take_log().is_empty());

    let back = i
        .connect(json!({ "bank": "Harbour Bank", "country": "FR", "language": "fr" }))
        .await;
    assert_eq!(back, "http://localhost:3000/account/bank#oauth=connected");
    let v = i.read().await;
    assert_eq!(v["sources"][0]["status"], "ok", "{v}");
    assert_eq!(v["sources"][0]["label"], "Harbour Bank");
    let a = &v["accounts"][0];
    assert_eq!(
        (
            &a["name"],
            &a["ending"],
            &a["balance"],
            &a["balance_on"],
            &a["lines"]
        ),
        (
            &json!("Current account"),
            &json!("0189"),
            &json!("1500.25"),
            &json!("2026-05-31"),
            &json!(3)
        ),
    );
    // Neither the key, nor the number of the account, nor what the service calls it.
    let shown = v.to_string();
    for hidden in [
        "PRIVATE",
        "FR7630006000011234567890189",
        standin::HANDLE,
        "4604aad7",
    ] {
        assert!(!shown.contains(hidden), "{shown}");
    }
    assert_eq!(
        i.lines("").await,
        ["2026-05-28 2100", "2026-05-12 -9.9", "2026-05-04 -42.1"]
    );
    assert_eq!(i.lines("q=cafe").await, ["2026-05-12 -9.9"]);
    assert_eq!(i.lines("way=in").await, ["2026-05-28 2100"]);
    assert_eq!(
        i.lines("from=2026-05-05&to=2026-05-20").await,
        ["2026-05-12 -9.9"]
    );

    // Read again: a line that is there already is not added twice.
    let mut more = lines_of_the_bank();
    more.push(line("4", "2026-05-30", true, "5", "Harbour Market", "Card 1234"));
    bank.set_lines(more);
    assert_eq!(i.worker().await, 1);
    assert_eq!(i.lines("").await.len(), 4);

    // Bob sees nothing of it, and cannot touch it.
    let id = v["sources"][0]["id"].as_str().unwrap();
    let (_, his) = i.by(&i.bob, "GET", "", Value::Null).await;
    assert_eq!(
        (&his["sources"], &his["accounts"], &his["key"]),
        (&json!([]), &json!([]), &Value::Null)
    );
    let (_, his) = i.by(&i.bob, "GET", "/lines", Value::Null).await;
    assert_eq!(his["lines"], json!([]));
    let (s, _) = i
        .by(&i.bob, "DELETE", &format!("/sources/{id}"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Taken out: nothing is left here, and the permission ends at the bank.
    bank.take_log();
    let (s, _) = i.ada("DELETE", &format!("/sources/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(i.lines("").await.is_empty());
    assert!(
        bank.take_log()
            .iter()
            .any(|l| l.starts_with("DELETE /enable/sessions/"))
    );
}

#[tokio::test]
async fn only_the_one_who_left_for_the_bank_comes_back_and_once() {
    let bank = standin::start().await;
    let i = instance(&bank, true).await;
    let key = json!({ "application_id": "cf589be3-3755-465b-a8df-a90a16a31403", "key": pem() });
    // Its application must know where to send people back.
    bank.set_redirect("https://elsewhere.example/back");
    let (s, v) = i.ada("PUT", "/key", key.clone()).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("redirect_missing"))
    );
    bank.set_redirect("http://localhost:3000/api/v1/bank/back");
    assert_eq!(i.ada("PUT", "/key", key).await.0, StatusCode::OK);
    let body = json!({ "bank": "Harbour Bank", "country": "FR" });
    let (_, v) = i.ada("POST", "/connect", body.clone()).await;
    let url = v["url"].as_str().unwrap().to_owned();
    assert!(
        i.back(&url, &i.bob)
            .await
            .ends_with("/account/bank#oauth=expired")
    );
    assert_eq!(i.overview().await["sources"][0]["status"], "waiting");
    // She said no: what was never read is not kept.
    let no = url.replace(&format!("code={}", standin::CODE), "error=access_denied");
    assert!(i.back(&no, &i.ada).await.ends_with("#oauth=refused"));
    assert_eq!(i.overview().await["sources"], json!([]));
    assert!(i.back(&url, &i.ada).await.ends_with("#oauth=expired"));
    // A bank that is not in the list is not asked.
    let (s, v) = i
        .ada("POST", "/connect", json!({ "bank": "Nowhere", "country": "FR" }))
        .await;
    assert_eq!(
        (s, &v["fields"][0]["field"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("bank"))
    );
}

#[tokio::test]
async fn simplefin_is_read_with_a_token_that_works_once() {
    let bank = standin::start().await;
    bank.set_simple(
        vec![json!({
            "id": "ACT-1", "name": "Checking 4321", "conn_id": "CON-1", "currency": "USD", "balance": "100.23",
            "balance-date": 1_780_000_000,
            "transactions": [{ "id": "T-1", "posted": 1_779_900_000, "amount": "-33.29", "description": "RIVER GROCERY" }]
        })],
        vec![],
    );
    let i = instance(&bank, true).await;
    // A token is an address that somebody pastes: only those of the service are called.
    for elsewhere in ["https://bridge.example/claim/x", "http://169.254.169.254/latest"] {
        let (s, v) = i
            .ada(
                "POST",
                "/simplefin",
                json!({ "token": STANDARD.encode(elsewhere) }),
            )
            .await;
        assert_eq!(
            (s, &v["fields"][0]["code"]),
            (StatusCode::UNPROCESSABLE_ENTITY, &json!("not_allowed"))
        );
    }
    let token = bank.token();
    let (s, v) = i.ada("POST", "/simplefin", json!({ "token": token })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let v = i.read().await;
    assert!(!v.to_string().contains("p%40ss"), "{v}");
    assert_eq!(v["accounts"][0]["balance"], "100.23");
    assert_eq!(v["accounts"][0]["bank"], "River Credit Union");
    assert_eq!(i.lines("q=grocery").await.len(), 1);
    let (s, v) = i.ada("POST", "/simplefin", json!({ "token": token })).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("token_used"))
    );
}

#[tokio::test]
async fn a_bank_that_always_fails_is_left_alone_in_the_end() {
    let bank = standin::start().await;
    bank.set_simple(vec![], vec![]);
    let i = instance(&bank, true).await;
    let (s, _) = i
        .ada("POST", "/simplefin", json!({ "token": bank.token() }))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    i.read().await;
    // `infinity` when nothing is there to read: begins again from a source that worked.
    sqlx::query("UPDATE bank_sources SET status = 'ok', failures = 0, next_sync_at = now()")
        .execute(i.db.system())
        .await
        .unwrap();
    bank.set_down(Some((503, "DOWN")));
    bank.take_log();
    let mut looks = 0;
    for _ in 0..GIVES_UP + 5 {
        looks += i.worker().await;
    }
    assert_eq!(looks as i32, GIVES_UP);
    let v = i.overview().await;
    assert_eq!(v["sources"][0]["given_up"], true, "{v}");
    assert!(bank.take_log().len() as i32 <= GIVES_UP);
    // The person asks: it is tried again.
    bank.set_down(None);
    bank.set_simple(
        vec![json!({ "id": "A", "name": "Checking", "conn_id": "CON-1", "currency": "USD", "balance": "1" })],
        vec![],
    );
    let id = v["sources"][0]["id"].as_str().unwrap();
    let (s, v) = i.ada("POST", &format!("/sources/{id}/sync"), Value::Null).await;
    assert_eq!(
        (s, &v["status"], &v["given_up"]),
        (StatusCode::OK, &json!("ok"), &json!(false))
    );
}

#[tokio::test]
async fn a_statement_is_shown_before_it_is_kept_and_its_lines_are_added_once() {
    let bank = standin::start().await;
    let i = instance(&bank, true).await;
    let (s, v) = i.file("file/look", &[], CSV).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((&v["format"], &v["count"]), (&json!("table"), &json!(3)), "{v}");
    assert_eq!(
        (&v["lines"][0]["day"], &v["lines"][0]["amount"]),
        (&json!("2026-05-04"), &json!("-2.5"))
    );
    assert_eq!(i.overview().await["sources"], json!([]));
    let columns = v["columns"].to_string();

    let query = [("label", "Mine"), ("columns", columns.as_str())];
    let (s, v) = i.file("file", &query, CSV).await;
    assert_eq!(
        (s, &v["fields"][0]["field"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("currency"))
    );
    let query = [
        ("label", "Mine"),
        ("columns", columns.as_str()),
        ("currency", "EUR"),
    ];
    let (s, v) = i.file("file", &query, CSV).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    // Two coffees on the same day are two lines.
    assert_eq!(
        i.lines("").await,
        ["2026-05-28 2100", "2026-05-04 -2.5", "2026-05-04 -2.5"]
    );
    let id = v["id"].as_str().unwrap();
    let later = format!("{CSV}30/05/2026;Librairie;-12,00\n");
    let (s, _) = i
        .file("file", &[("source_id", id), ("currency", "EUR")], &later)
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(i.lines("").await.len(), 4);
    assert_eq!(i.overview().await["sources"].as_array().unwrap().len(), 1);
    // A file is never read again by itself, and what is no statement is said so.
    assert_eq!(i.worker().await, 0);
    let (s, v) = i
        .file("file", &[("currency", "EUR")], "Dear bank, how are you?")
        .await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("not_statement"))
    );
}

#[tokio::test]
async fn turned_off_nothing_is_added_and_everything_can_be_removed() {
    let bank = standin::start().await;
    let i = instance(&bank, false).await;
    assert_eq!(i.overview().await["on"], false);
    let (s, _) = i
        .ada("POST", "/simplefin", json!({ "token": bank.token() }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(
        i.file("file", &[("currency", "EUR")], CSV).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        i.ada("DELETE", "/key", Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(bank.take_log().is_empty());
}
