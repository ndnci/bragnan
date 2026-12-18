#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Payment cards and purchase rules over HTTP (ADR-0054): a card is checked and shows only its
//! brand and last digits; rules are written by the person, checked, private, and removed; the
//! record of purchases is the person's own.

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

fn get(uri: &str, who: &(String, String)) -> Request<Body> {
    req("GET", uri, who, Value::Null)
}

struct Instance {
    db: bragnan_db::Db,
    app: Router,
    ada: (String, String),
    bob: (String, String),
}

async fn instance() -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-purchases-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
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
    let bob = cookies(&h);
    Instance { db, app, ada, bob }
}

async fn json_call(app: &Router, r: Request<Body>) -> (StatusCode, Value) {
    let (s, _, body) = call(app, r).await;
    (s, serde_json::from_str(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn cards_are_checked_and_show_their_brand_and_last_digits_only() {
    let i = instance().await;
    let (s, bad) = json_call(
        &i.app,
        req(
            "POST",
            "/api/v1/vault/items",
            &i.ada,
            json!({ "kind": "card", "name": "Typo", "fields": { "number": "4111 1111 1111 1112" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    assert!(bad.to_string().contains("fields.number"), "{bad}");

    let (s, card) = json_call(
        &i.app,
        req(
            "POST",
            "/api/v1/vault/items",
            &i.ada,
            json!({ "kind": "card", "name": "Virtual card", "fields": {
                "number": "4111 1111 1111 1111", "expiry": "1/30", "cvc": "123", "holder": "Ada Lovelace",
                "city": "Paris", "country": "fr" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{card}");
    assert_eq!(card["card"], json!({ "brand": "visa", "last4": "1111" }));
    let id = card["id"].as_str().unwrap().to_owned();
    let (_, list) = json_call(&i.app, get("/api/v1/vault/items?kind=card", &i.ada)).await;
    assert!(!list.to_string().contains("4111111111111111"), "{list}");
    assert_eq!(list.as_array().unwrap().len(), 1);

    let (s, shown) = json_call(
        &i.app,
        req(
            "POST",
            &format!("/api/v1/vault/items/{id}/reveal"),
            &i.ada,
            json!({ "purpose": "reveal" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(shown["fields"]["number"], "4111111111111111");
    assert_eq!(shown["fields"]["expiry"], "01/2030");
    assert_eq!(shown["fields"]["country"], "FR");

    // A new number changes what is shown in clear.
    let (s, changed) = json_call(
        &i.app,
        req(
            "PATCH",
            &format!("/api/v1/vault/items/{id}"),
            &i.ada,
            json!({ "fields": { "number": "5555 5555 5555 4444" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{changed}");
    assert_eq!(changed["card"], json!({ "brand": "mastercard", "last4": "4444" }));
    let (s, renamed) = json_call(
        &i.app,
        req(
            "PATCH",
            &format!("/api/v1/vault/items/{id}"),
            &i.ada,
            json!({ "name": "Groceries card" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(renamed["card"]["last4"], "4444");

    // The clear metadata in the database holds no card number.
    let meta: Value = sqlx::query_scalar("SELECT metadata FROM secrets WHERE kind = 'card'")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert!(!meta.to_string().contains("5555555555554444"));

    // The Bitwarden export keeps it as a card.
    let (s, _, export) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/vault/export",
            &i.ada,
            json!({ "format": "bitwarden_json", "password": PASSWORD }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{export}");
    let export: Value = serde_json::from_str(&export).unwrap();
    let item = &export["items"][0];
    assert_eq!(
        (item["type"].as_i64(), item["card"]["brand"].as_str()),
        (Some(3), Some("Mastercard"))
    );
    assert_eq!(
        (
            item["card"]["expMonth"].as_str(),
            item["card"]["expYear"].as_str()
        ),
        (Some("1"), Some("2030"))
    );
}

#[tokio::test]
async fn purchase_rules_are_written_by_the_person_and_private() {
    let i = instance().await;
    let (s, bad) = json_call(
        &i.app,
        req(
            "POST",
            "/api/v1/vault/purchase-rules",
            &i.ada,
            json!({ "merchant": "shop.test", "max_amount": "30", "currency": "EUR", "monthly_cap": "10" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    assert!(bad.to_string().contains("monthly_cap"), "{bad}");

    let (s, rule) = json_call(
        &i.app,
        req(
            "POST",
            "/api/v1/vault/purchase-rules",
            &i.ada,
            json!({ "merchant": "https://www.shop.test/ink", "product": "printer ink", "max_amount": "24,9",
                    "currency": "eur", "monthly_cap": "60", "expires_at": "2099-01-01T00:00:00Z" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{rule}");
    assert_eq!(rule["merchant"], "www.shop.test");
    assert_eq!(
        (rule["max_amount"].as_str(), rule["currency"].as_str()),
        (Some("24.90"), Some("EUR"))
    );
    assert_eq!(
        (rule["monthly_cap"].as_str(), rule["spent_this_month"].as_str()),
        (Some("60.00"), Some("0.00"))
    );
    let id = rule["id"].as_str().unwrap().to_owned();

    let (_, mine) = json_call(&i.app, get("/api/v1/vault/purchase-rules", &i.ada)).await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    let (_, theirs) = json_call(&i.app, get("/api/v1/vault/purchase-rules", &i.bob)).await;
    assert_eq!(theirs, json!([]));
    let (s, _) = json_call(
        &i.app,
        req(
            "DELETE",
            &format!("/api/v1/vault/purchase-rules/{id}"),
            &i.bob,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, purchases) = json_call(&i.app, get("/api/v1/vault/purchases", &i.ada)).await;
    assert_eq!(purchases, json!([]));

    let (s, _) = json_call(
        &i.app,
        req(
            "DELETE",
            &format!("/api/v1/vault/purchase-rules/{id}"),
            &i.ada,
            Value::Null,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, mine) = json_call(&i.app, get("/api/v1/vault/purchase-rules", &i.ada)).await;
    assert_eq!(mine, json!([]));
}

#[tokio::test]
async fn card_limits_are_set_by_the_owner_of_the_card_only() {
    let i = instance().await;
    let (s, card) = json_call(
        &i.app,
        req(
            "POST",
            "/api/v1/vault/items",
            &i.ada,
            json!({ "kind": "card", "name": "Virtual card", "fields": {
                "number": "4111 1111 1111 1111", "expiry": "1/30", "cvc": "123", "holder": "Ada Lovelace" } }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{card}");
    let id = card["id"].as_str().unwrap().to_owned();
    let path = format!("/api/v1/vault/cards/{id}/limits");

    let (s, bad) = json_call(
        &i.app,
        req("PUT", &path, &i.ada, json!({ "currency": "EUR", "day": "-5" })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    assert!(bad.to_string().contains("\"day\""), "{bad}");

    let (s, set) = json_call(
        &i.app,
        req(
            "PUT",
            &path,
            &i.ada,
            json!({ "currency": "eur", "payment": "50", "week": "120,5", "total": "" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{set}");
    assert_eq!(
        set,
        json!({ "card_id": id, "currency": "EUR", "limits": [
            { "period": "payment", "amount": "50.00", "spent": null },
            { "period": "week", "amount": "120.50", "spent": "0.00" }
        ] })
    );
    let (_, mine) = json_call(&i.app, get("/api/v1/vault/card-limits", &i.ada)).await;
    assert_eq!(mine, json!([set]));

    // Someone else can neither see nor set them.
    let (_, theirs) = json_call(&i.app, get("/api/v1/vault/card-limits", &i.bob)).await;
    assert_eq!(theirs, json!([]));
    let (s, _) = json_call(
        &i.app,
        req("PUT", &path, &i.bob, json!({ "currency": "EUR", "day": "1000" })),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // No amount at all removes them.
    let (s, cleared) = json_call(&i.app, req("PUT", &path, &i.ada, json!({ "currency": "EUR" }))).await;
    assert_eq!(s, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["limits"], json!([]));
    let (_, mine) = json_call(&i.app, get("/api/v1/vault/card-limits", &i.ada)).await;
    assert_eq!(mine, json!([]));
}
