//! Card issuers and virtual cards over the API (ADR-0079), against the stand-in that plays every
//! issuer: the catalog, connecting with a key (checked, never returned), an issuer the person
//! allows on its own site (OAuth) and its single-use return, the cards listed without numbers,
//! the number read from the issuer when the person reveals the item, a virtual card neither
//! edited nor deleted by hand, closing one, and disconnecting an issuer with an open card. The
//! issuers' addresses are global: everything runs in one test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_cards::testing::{self as stand_in, StandIn};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Scope, sqlx};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::issued::{self, Request as CardRequest};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";

type Who = (String, String);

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

#[tokio::test]
async fn a_person_connects_issuers_and_sees_their_cards_never_their_numbers() {
    let issuers_at = StandIn::start().await;
    bragnan_vault::issuers::configure(issuers_at.settings("http://localhost:3000"));
    let db = fresh_db().await;
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_FEATURE_VIRTUAL_CARDS" => Some("on".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope.clone()));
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
    let ada = cookies(&h);
    let scope: Scope = {
        let (tenant_id, user_id): (Uuid, Uuid) = sqlx::query_as("SELECT tenant_id, id FROM users LIMIT 1")
            .fetch_one(db.system())
            .await
            .unwrap();
        Scope { tenant_id, user_id }
    };

    // The catalog: every issuer, what it can do and what it asks for.
    let (s, _, catalog) = call(
        &app,
        req("GET", "/api/v1/card-issuers/catalog", &ada, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(catalog.as_array().unwrap().len(), 7);
    let qonto = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "qonto")
        .unwrap();
    assert_eq!(qonto["capabilities"]["reveals_number"], false);
    assert_eq!(qonto["audience"], "business");
    assert!(qonto.get("api_live").is_none());

    // A wrong key is kept with the reason; a missing field is refused.
    let connect = |key: &str| {
        json!({ "kind": "privacy", "environment": "sandbox", "label": "Privacy",
                "credentials": { "api_key": key },
                "billing": { "holder": "Ada Lovelace", "postal_code": "10001" } })
    };
    let (s, _, wrong) = call(
        &app,
        req("POST", "/api/v1/card-issuers", &ada, connect("not-the-key")),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{wrong}");
    assert_eq!(
        (wrong["status"].as_str(), wrong["error"].as_str()),
        (Some("failed"), Some("unauthorized"))
    );
    let missing = json!({ "kind": "stripe", "environment": "sandbox", "label": "Stripe",
                          "credentials": { "secret_key": stand_in::STRIPE_KEY } });
    let (s, _, _) = call(&app, req("POST", "/api/v1/card-issuers", &ada, missing)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let uri = format!("/api/v1/card-issuers/{}", wrong["id"].as_str().unwrap());
    let (s, _, _) = call(&app, req("DELETE", &uri, &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    // The right key: checked, the default, and never given back.
    let (s, _, privacy) = call(
        &app,
        req(
            "POST",
            "/api/v1/card-issuers",
            &ada,
            connect(stand_in::PRIVACY_KEY),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{privacy}");
    assert_eq!(
        (privacy["status"].as_str(), privacy["is_default"].as_bool()),
        (Some("active"), Some(true))
    );
    let privacy_id = privacy["id"].as_str().unwrap().to_owned();
    let (_, _, listed) = call(&app, req("GET", "/api/v1/card-issuers", &ada, Value::Null)).await;
    assert!(!listed.to_string().contains(stand_in::PRIVACY_KEY));
    assert!(listed[0].get("secret_id").is_none());
    let uri = format!("/api/v1/card-issuers/{privacy_id}/billing");
    let (_, _, billing) = call(&app, req("GET", &uri, &ada, Value::Null)).await;
    assert_eq!(
        billing,
        json!({ "holder": "Ada Lovelace", "postal_code": "10001" })
    );
    // A new billing address, the key kept (an empty secret field keeps it).
    let uri = format!("/api/v1/card-issuers/{privacy_id}");
    let up = json!({ "credentials": { "api_key": "" }, "billing": { "holder": "A. Lovelace" } });
    let (s, _, after) = call(&app, req("PUT", &uri, &ada, up)).await;
    assert_eq!(
        (s, after["status"].as_str()),
        (StatusCode::OK, Some("active")),
        "{after}"
    );

    // Qonto: allowed on its own site, the return used once.
    let qonto = json!({ "kind": "qonto", "environment": "sandbox", "label": "Qonto",
        "credentials": { "client_id": stand_in::QONTO_CLIENT, "client_secret": stand_in::QONTO_SECRET,
                         "staging_token": stand_in::QONTO_STAGING } });
    let (s, _, qonto) = call(&app, req("POST", "/api/v1/card-issuers", &ada, qonto)).await;
    assert_eq!(
        (s, qonto["status"].as_str()),
        (StatusCode::CREATED, Some("sign_in")),
        "{qonto}"
    );
    let uri = format!("/api/v1/card-issuers/{}/sign-in", qonto["id"].as_str().unwrap());
    let (_, _, start) = call(&app, req("POST", &uri, &ada, Value::Null)).await;
    let url = bragnan_net::Url::parse(start["url"].as_str().unwrap()).unwrap();
    let state = url
        .query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned();
    assert_eq!(
        url.query_pairs().find(|(k, _)| k == "redirect_uri").unwrap().1,
        "http://localhost:3000/api/v1/card-issuers/callback"
    );
    let back = format!(
        "/api/v1/card-issuers/callback?state={state}&code={}",
        issuers_at.qonto_code()
    );
    let (s, h, _) = call(&app, req("GET", &back, &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(
        h["location"],
        "http://localhost:3000/vault/payments#card-issuer=connected"
    );
    let (_, h, _) = call(&app, req("GET", &back, &ada, Value::Null)).await;
    assert_eq!(
        h["location"],
        "http://localhost:3000/vault/payments#card-issuer=expired"
    );
    let cancelled = format!("/api/v1/card-issuers/callback?state={state}&error=access_denied");
    let (_, h, _) = call(&app, req("GET", &cancelled, &ada, Value::Null)).await;
    assert_eq!(
        h["location"],
        "http://localhost:3000/vault/payments#card-issuer=cancelled"
    );

    // A card made for a purchase (as the assistant does), listed without its number.
    let made = issued::issue(
        &db,
        &envelope,
        scope,
        CardRequest {
            run_id: None,
            call_key: "test:1",
            merchant: "books.example.com",
            amount: 2490,
            currency: "USD",
            issuer: None,
        },
    )
    .await
    .unwrap();
    let card_id = made.card.id;
    let item_id = made.card.secret_id.unwrap();
    let number = issuers_at.cards()[0].number.clone();
    let (_, _, cards) = call(&app, req("GET", "/api/v1/issued-cards", &ada, Value::Null)).await;
    assert_eq!(cards[0]["amount"], "24.90");
    assert_eq!(cards[0]["state"], "active");
    assert_eq!(cards[0]["issuer"], "Privacy");
    assert!(!cards.to_string().contains(&number));

    // Revealing the item reads the number from the issuer, with the new billing name.
    let uri = format!("/api/v1/vault/items/{item_id}/reveal");
    let (s, _, shown) = call(&app, req("POST", &uri, &ada, json!({ "purpose": "reveal" }))).await;
    assert_eq!(s, StatusCode::OK, "{shown}");
    assert_eq!(shown["fields"]["number"], number.as_str());
    assert_eq!(shown["fields"]["holder"], "A. Lovelace");
    // It closes by itself: no editing or deleting it by hand.
    let uri = format!("/api/v1/vault/items/{item_id}");
    let (s, _, _) = call(&app, req("PATCH", &uri, &ada, json!({ "name": "Mine now" }))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _, _) = call(&app, req("DELETE", &uri, &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Closed by the person: at the issuer, and its item gone.
    let uri = format!("/api/v1/issued-cards/{card_id}/close");
    let (s, _, closed) = call(&app, req("POST", &uri, &ada, Value::Null)).await;
    assert_eq!(
        (s, closed["state"].as_str()),
        (StatusCode::OK, Some("closed")),
        "{closed}"
    );
    assert_eq!(issuers_at.cards()[0].state, "closed");
    let uri = format!("/api/v1/vault/items/{item_id}");
    let (s, _, _) = call(&app, req("GET", &uri, &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Disconnecting an issuer closes its open cards first; the other issuer becomes the default.
    let second = issued::issue(
        &db,
        &envelope,
        scope,
        CardRequest {
            run_id: None,
            call_key: "test:2",
            merchant: "books.example.com",
            amount: 990,
            currency: "USD",
            issuer: None,
        },
    )
    .await
    .unwrap();
    let uri = format!("/api/v1/card-issuers/{privacy_id}");
    let (s, _, _) = call(&app, req("DELETE", &uri, &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let remote = issuers_at.cards().into_iter().find(|c| c.limit == 990).unwrap();
    assert_eq!(remote.state, "closed");
    let (_, _, listed) = call(&app, req("GET", "/api/v1/card-issuers", &ada, Value::Null)).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(
        (listed[0]["kind"].as_str(), listed[0]["is_default"].as_bool()),
        (Some("qonto"), Some(true))
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM issued_cards WHERE id = $1")
        .bind(second.card.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 0, "a disconnected issuer's cards go with it");
}
