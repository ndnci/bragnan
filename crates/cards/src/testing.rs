//! A stand-in for every issuer, for tests (`{url}/{kind}` is each one's API). It answers the
//! requests each issuer documents, the way it documents them, and refuses the rest: a wrong
//! credential, a missing or wrong signature (bunq, Revolut), a card creation not approved (Qonto),
//! a sandbox request without its header (Qonto). Cards made here hold made-up numbers that pass
//! the Luhn check.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use aws_lc_rs::encoding::{AsDer, PublicKeyX509Der};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{self, KeyPair, RSA_PKCS1_SHA256, UnparsedPublicKey};
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

/// The credentials the stand-in takes.
pub const PRIVACY_KEY: &str = "privacy-test-key";
pub const LITHIC_KEY: &str = "lithic-test-key";
pub const STRIPE_KEY: &str = "sk_test_standin";
pub const STRIPE_CARDHOLDER: &str = "ich_standin";
pub const AIRWALLEX_CLIENT: &str = "airwallex-client";
pub const AIRWALLEX_KEY: &str = "airwallex-test-key";
pub const AIRWALLEX_CARDHOLDER: &str = "c0ffee00-0000-4000-8000-000000000001";
pub const REVOLUT_KEY: &str = "revolut-test-key";
pub const REVOLUT_EMAIL: &str = "ada@example.com";
pub const REVOLUT_MEMBER: &str = "7e57ab1e-0000-4000-8000-000000000002";
pub const QONTO_CLIENT: &str = "qonto-client";
pub const QONTO_SECRET: &str = "qonto-secret";
pub const QONTO_STAGING: &str = "qonto-staging";
pub const BUNQ_KEY: &str = "sandbox_bunq_standin";
pub const BUNQ_USER: u64 = 4242;

/// A card made at the stand-in.
#[derive(Debug, Clone)]
pub struct FakeCard {
    pub issuer: String,
    pub id: String,
    pub number: String,
    pub cvc: String,
    pub exp_month: u8,
    pub exp_year: u16,
    /// `active`, `frozen` or `closed`.
    pub state: String,
    /// In hundredths.
    pub limit: i64,
    pub currency: String,
    pub single_use: bool,
    /// The request that made it, as sent (bunq: with its limit once set).
    pub request: Value,
}

#[derive(Default)]
struct World {
    cards: BTreeMap<String, FakeCard>,
    serial: u64,
    /// Every request, as `METHOD /path`.
    calls: Vec<String>,
    airwallex_tokens: Vec<String>,
    revolut_public_key: Option<Vec<u8>>,
    qonto_codes: Vec<String>,
    qonto_access: Vec<String>,
    qonto_refresh: Option<String>,
    /// SCA sessions: token → `waiting`, `allow` or `deny`.
    qonto_sca: BTreeMap<String, String>,
    bunq_client_key: Option<Vec<u8>>,
    bunq_installation: Option<String>,
    bunq_device: bool,
    bunq_sessions: Vec<String>,
}

#[derive(Clone)]
struct Shared {
    world: Arc<Mutex<World>>,
    /// bunq's own key, signing its answers.
    bunq_key: Arc<aws_lc_rs::rsa::KeyPair>,
}

#[derive(Clone)]
pub struct StandIn {
    /// `http://127.0.0.1:<port>`.
    pub url: String,
    shared: Shared,
}

impl StandIn {
    pub async fn start() -> StandIn {
        StandIn::start_on("127.0.0.1:0").await
    }

    /// On a given address, for a local trial (`cargo run -p bragnan-cards --example stand_in`).
    pub async fn start_on(addr: &str) -> StandIn {
        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let shared = Shared {
            world: Arc::new(Mutex::new(World::default())),
            bunq_key: Arc::new(aws_lc_rs::rsa::KeyPair::generate(KeySize::Rsa2048).unwrap()),
        };
        let app = Router::new().fallback(handle).with_state(shared.clone());
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        StandIn { url, shared }
    }

    /// Settings pointing every issuer here.
    pub fn settings(&self, public_url: &str) -> crate::Settings {
        crate::Settings::stand_in(&self.url, public_url)
    }

    pub fn card(&self, id: &str) -> Option<FakeCard> {
        self.shared.world.lock().unwrap().cards.get(id).cloned()
    }

    pub fn cards(&self) -> Vec<FakeCard> {
        self.shared
            .world
            .lock()
            .unwrap()
            .cards
            .values()
            .cloned()
            .collect()
    }

    pub fn calls(&self) -> Vec<String> {
        self.shared.world.lock().unwrap().calls.clone()
    }

    /// Revolut checks signatures with this Ed25519 public key from now on.
    pub fn revolut_signing_key(&self, public_key: Vec<u8>) {
        self.shared.world.lock().unwrap().revolut_public_key = Some(public_key);
    }

    /// A code Qonto would send the person back with.
    pub fn qonto_code(&self) -> String {
        let code = format!("code-{}", uuid::Uuid::new_v4());
        self.shared.world.lock().unwrap().qonto_codes.push(code.clone());
        code
    }

    /// The person answers an SCA session in their Qonto app.
    pub fn qonto_answer(&self, token: &str, allow: bool) {
        let mut w = self.shared.world.lock().unwrap();
        if let Some(s) = w.qonto_sca.get_mut(token) {
            *s = if allow { "allow" } else { "deny" }.into();
        }
    }

    /// The SCA sessions waiting for an answer.
    pub fn qonto_waiting(&self) -> Vec<String> {
        let w = self.shared.world.lock().unwrap();
        w.qonto_sca
            .iter()
            .filter(|(_, r)| *r == "waiting")
            .map(|(t, _)| t.clone())
            .collect()
    }

    /// Every token and session ends: the next calls must sign in again.
    pub fn expire_sessions(&self) {
        let mut w = self.shared.world.lock().unwrap();
        w.airwallex_tokens.clear();
        w.qonto_access.clear();
        w.bunq_sessions.clear();
    }
}

fn reply(status: StatusCode, body: Value) -> Response {
    (status, axum::Json(body)).into_response()
}

/// A 16-digit number starting with `prefix` that passes the Luhn check.
fn luhn_number(prefix: &str, serial: u64) -> String {
    let mut digits = format!("{prefix}{serial:0>width$}", width = 15 - prefix.len());
    let mut sum = 0;
    for (i, c) in digits.chars().rev().enumerate() {
        let mut d = c.to_digit(10).unwrap();
        if i % 2 == 0 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    digits.push(char::from_digit((10 - sum % 10) % 10, 10).unwrap());
    digits
}

fn header<'a>(h: &'a HeaderMap, name: &str) -> &'a str {
    h.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default()
}

fn form(body: &[u8]) -> BTreeMap<String, String> {
    url::form_urlencoded::parse(body).into_owned().collect()
}

fn last4(c: &FakeCard) -> &str {
    &c.number[c.number.len() - 4..]
}

impl World {
    fn new_card(
        &mut self,
        issuer: &str,
        id: Option<String>,
        limit: i64,
        currency: &str,
        single_use: bool,
        request: Value,
    ) -> FakeCard {
        self.serial += 1;
        let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let card = FakeCard {
            issuer: issuer.into(),
            id: id.clone(),
            number: luhn_number("4111", self.serial),
            cvc: format!("{:03}", 100 + self.serial % 900),
            exp_month: 12,
            exp_year: 2031,
            state: "active".into(),
            limit,
            currency: currency.into(),
            single_use,
            request,
        };
        self.cards.insert(id, card.clone());
        card
    }

    fn card_of(&self, issuer: &str, id: &str) -> Option<FakeCard> {
        self.cards.get(id).filter(|c| c.issuer == issuer).cloned()
    }

    fn set_state(&mut self, id: &str, state: &str) {
        if let Some(c) = self.cards.get_mut(id) {
            c.state = state.into();
        }
    }
}

async fn handle(
    State(s): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().to_owned();
    s.world.lock().unwrap().calls.push(format!("{method} {path}"));
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    let Some((kind, rest)) = segments.split_first() else {
        return reply(StatusCode::NOT_FOUND, json!({}));
    };
    let query = uri.query().unwrap_or_default();
    if *kind == "qonto" && method == Method::GET && rest == ["web", "oauth2", "auth"] {
        return qonto_allow(&s, query);
    }
    match *kind {
        "privacy" => privacy(&s, &method, rest, &headers, &body),
        "lithic" => lithic(&s, &method, rest, &headers, &body),
        "stripe_issuing" => stripe(&s, &method, rest, query, &headers, &body),
        "airwallex" => airwallex(&s, &method, rest, &headers, &body),
        "revolut_business" => revolut(&s, &method, &uri, rest, &headers, &body),
        "qonto" => qonto(&s, &method, rest, query, &headers, &body),
        "bunq" => bunq(&s, &method, rest, &headers, &body),
        _ => reply(StatusCode::NOT_FOUND, json!({})),
    }
}

/// `active`, `frozen` or `closed` from the issuer's word for it.
fn to_state(map: &[(&str, &'static str)], v: Option<&str>) -> Option<&'static str> {
    let v = v?;
    map.iter().find(|(k, _)| *k == v).map(|(_, s)| *s)
}

// ── Privacy.com ─────────────────────────────────────────────────────────────

const OPEN_PAUSED_CLOSED: &[(&str, &str)] = &[("OPEN", "active"), ("PAUSED", "frozen"), ("CLOSED", "closed")];

fn privacy_card(c: &FakeCard) -> Value {
    json!({
        "token": c.id, "last_four": last4(c),
        "exp_month": format!("{:02}", c.exp_month), "exp_year": c.exp_year.to_string(),
        "state": match c.state.as_str() { "active" => "OPEN", "frozen" => "PAUSED", _ => "CLOSED" },
        "type": c.request["type"], "memo": c.request["memo"],
        "spend_limit": c.limit, "spend_limit_duration": c.request["spend_limit_duration"],
        "pan": c.number, "cvv": c.cvc,
    })
}

fn privacy(s: &Shared, method: &Method, rest: &[&str], h: &HeaderMap, body: &[u8]) -> Response {
    let refuse = |status: StatusCode, message: &str| {
        reply(status, json!({ "message": message, "debugging_request_id": "x" }))
    };
    if header(h, "authorization") != format!("api-key {PRIVACY_KEY}") {
        return refuse(
            StatusCode::UNAUTHORIZED,
            "Please provide API key in the form Authorization: api-key [api-key]",
        );
    }
    let mut w = s.world.lock().unwrap();
    match (method.as_str(), rest) {
        ("GET", ["cards"]) => reply(
            StatusCode::OK,
            json!({ "data": [], "page": 1, "total_entries": 0, "total_pages": 0 }),
        ),
        ("POST", ["cards"]) => {
            let b: Value = serde_json::from_slice(body).unwrap_or_default();
            if b["type"].as_str().is_none() {
                return refuse(StatusCode::BAD_REQUEST, "type is required");
            }
            let single = b["type"] == "SINGLE_USE";
            let c = w.new_card(
                "privacy",
                None,
                b["spend_limit"].as_i64().unwrap_or(0),
                "USD",
                single,
                b,
            );
            reply(StatusCode::OK, privacy_card(&c))
        }
        ("GET", ["cards", id]) => match w.card_of("privacy", id) {
            Some(c) => reply(StatusCode::OK, privacy_card(&c)),
            None => refuse(StatusCode::NOT_FOUND, "Card not found"),
        },
        ("PATCH", ["cards", id]) => {
            let b: Value = serde_json::from_slice(body).unwrap_or_default();
            let Some(to) = to_state(OPEN_PAUSED_CLOSED, b["state"].as_str()) else {
                return refuse(StatusCode::BAD_REQUEST, "Invalid state");
            };
            if w.card_of("privacy", id).is_none() {
                return refuse(StatusCode::NOT_FOUND, "Card not found");
            }
            w.set_state(id, to);
            reply(StatusCode::OK, privacy_card(&w.card_of("privacy", id).unwrap()))
        }
        _ => refuse(StatusCode::NOT_FOUND, "Not found"),
    }
}

// ── Lithic ──────────────────────────────────────────────────────────────────

fn lithic(s: &Shared, method: &Method, rest: &[&str], h: &HeaderMap, body: &[u8]) -> Response {
    let refuse = |status: StatusCode, message: &str| {
        reply(status, json!({ "message": message, "debugging_request_id": "x" }))
    };
    if header(h, "authorization") != LITHIC_KEY {
        return refuse(StatusCode::UNAUTHORIZED, "Could not find API key");
    }
    if header(h, "api-version") != crate::lithic::API_VERSION {
        return refuse(StatusCode::BAD_REQUEST, "Unknown api-version");
    }
    let mut w = s.world.lock().unwrap();
    match (method.as_str(), rest) {
        ("GET", ["v1", "cards"]) => reply(StatusCode::OK, json!({ "data": [], "has_more": false })),
        ("POST", ["v1", "cards"]) => {
            if header(h, "idempotency-key").is_empty() {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    "This stand-in expects an Idempotency-Key",
                );
            }
            let b: Value = serde_json::from_slice(body).unwrap_or_default();
            let single = b["type"] == "SINGLE_USE";
            let c = w.new_card(
                "lithic",
                None,
                b["spend_limit"].as_i64().unwrap_or(0),
                "USD",
                single,
                b,
            );
            reply(StatusCode::OK, privacy_card(&c))
        }
        ("GET", ["v1", "cards", id]) => match w.card_of("lithic", id) {
            Some(c) => reply(StatusCode::OK, privacy_card(&c)),
            None => refuse(StatusCode::NOT_FOUND, "Card not found"),
        },
        ("PATCH", ["v1", "cards", id]) => {
            let b: Value = serde_json::from_slice(body).unwrap_or_default();
            let Some(to) = to_state(OPEN_PAUSED_CLOSED, b["state"].as_str()) else {
                return refuse(StatusCode::BAD_REQUEST, "Invalid state");
            };
            if w.card_of("lithic", id).is_none() {
                return refuse(StatusCode::NOT_FOUND, "Card not found");
            }
            w.set_state(id, to);
            reply(StatusCode::OK, privacy_card(&w.card_of("lithic", id).unwrap()))
        }
        _ => refuse(StatusCode::NOT_FOUND, "Not found"),
    }
}

// ── Stripe Issuing ──────────────────────────────────────────────────────────

fn stripe_error(status: StatusCode, message: &str) -> Response {
    reply(
        status,
        json!({ "error": { "type": "invalid_request_error", "message": message } }),
    )
}

fn stripe_card(c: &FakeCard, query: &str) -> Value {
    let mut v = json!({
        "id": c.id, "object": "issuing.card", "last4": last4(c),
        "exp_month": c.exp_month, "exp_year": c.exp_year, "type": "virtual",
        "status": match c.state.as_str() { "active" => "active", "frozen" => "inactive", _ => "canceled" },
        "cardholder": { "id": STRIPE_CARDHOLDER, "name": "Ada Lovelace" },
    });
    let expand: Vec<String> = url::form_urlencoded::parse(query.as_bytes())
        .filter(|(k, _)| k == "expand[]")
        .map(|(_, v)| v.into_owned())
        .collect();
    if expand.iter().any(|e| e == "number") {
        v["number"] = json!(c.number);
    }
    if expand.iter().any(|e| e == "cvc") {
        v["cvc"] = json!(c.cvc);
    }
    v
}

fn stripe(s: &Shared, method: &Method, rest: &[&str], query: &str, h: &HeaderMap, body: &[u8]) -> Response {
    if header(h, "authorization") != format!("Bearer {STRIPE_KEY}") {
        return stripe_error(StatusCode::UNAUTHORIZED, "Invalid API Key provided");
    }
    if header(h, "stripe-version") != crate::stripe::API_VERSION {
        return stripe_error(StatusCode::BAD_REQUEST, "Unexpected Stripe-Version");
    }
    let mut w = s.world.lock().unwrap();
    match (method.as_str(), rest) {
        ("GET", ["v1", "issuing", "cardholders", id]) if *id == STRIPE_CARDHOLDER => reply(
            StatusCode::OK,
            json!({ "id": STRIPE_CARDHOLDER, "object": "issuing.cardholder", "name": "Ada Lovelace", "status": "active" }),
        ),
        ("POST", ["v1", "issuing", "cards"]) => {
            let f = form(body);
            let get = |k: &str| f.get(k).map(String::as_str);
            if get("cardholder") != Some(STRIPE_CARDHOLDER) || get("type") != Some("virtual") {
                return stripe_error(StatusCode::BAD_REQUEST, "No such cardholder");
            }
            let limit = get("spending_controls[spending_limits][0][amount]")
                .and_then(|a| a.parse().ok())
                .unwrap_or(0);
            let single = get("lifecycle_controls[cancel_after][payment_count]") == Some("1");
            let currency = get("currency").unwrap_or_default().to_uppercase();
            let active = get("status") == Some("active");
            let id = format!("ic_{}", w.serial + 1);
            let c = w.new_card("stripe_issuing", Some(id), limit, &currency, single, json!(f));
            if !active {
                w.set_state(&c.id, "frozen");
            }
            reply(
                StatusCode::OK,
                stripe_card(&w.card_of("stripe_issuing", &c.id).unwrap(), ""),
            )
        }
        ("GET", ["v1", "issuing", "cards", id]) => match w.card_of("stripe_issuing", id) {
            Some(c) => reply(StatusCode::OK, stripe_card(&c, query)),
            None => stripe_error(StatusCode::NOT_FOUND, "No such issuing card"),
        },
        ("POST", ["v1", "issuing", "cards", id]) => {
            let map: &[(&str, &str)] = &[
                ("active", "active"),
                ("inactive", "frozen"),
                ("canceled", "closed"),
            ];
            let Some(to) = to_state(map, form(body).get("status").map(String::as_str)) else {
                return stripe_error(StatusCode::BAD_REQUEST, "Invalid status");
            };
            if w.card_of("stripe_issuing", id).is_none() {
                return stripe_error(StatusCode::NOT_FOUND, "No such issuing card");
            }
            w.set_state(id, to);
            reply(
                StatusCode::OK,
                stripe_card(&w.card_of("stripe_issuing", id).unwrap(), ""),
            )
        }
        _ => stripe_error(StatusCode::NOT_FOUND, "Unrecognized request URL"),
    }
}

// ── Airwallex ───────────────────────────────────────────────────────────────

fn airwallex_card(c: &FakeCard) -> Value {
    json!({
        "card_id": c.id, "card_number": format!("************{}", last4(c)),
        "card_status": match c.state.as_str() { "active" => "ACTIVE", "frozen" => "INACTIVE", _ => "CLOSED" },
        "cardholder_id": AIRWALLEX_CARDHOLDER, "nick_name": c.request["nick_name"],
    })
}

fn airwallex(s: &Shared, method: &Method, rest: &[&str], h: &HeaderMap, body: &[u8]) -> Response {
    let refuse = |status: StatusCode, code: &str, message: &str| {
        reply(status, json!({ "code": code, "message": message }))
    };
    let mut w = s.world.lock().unwrap();
    if let ("POST", ["api", "v1", "authentication", "login"]) = (method.as_str(), rest) {
        if header(h, "x-client-id") != AIRWALLEX_CLIENT || header(h, "x-api-key") != AIRWALLEX_KEY {
            return refuse(
                StatusCode::UNAUTHORIZED,
                "credentials_invalid",
                "Invalid credentials",
            );
        }
        let token = format!("awx-{}", uuid::Uuid::new_v4());
        w.airwallex_tokens.push(token.clone());
        let until = (time::OffsetDateTime::now_utc() + time::Duration::minutes(30))
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        return reply(
            StatusCode::CREATED,
            json!({ "token": token, "expires_at": until }),
        );
    }
    let bearer = header(h, "authorization")
        .strip_prefix("Bearer ")
        .unwrap_or_default();
    if !w.airwallex_tokens.iter().any(|t| t == bearer) {
        return refuse(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Access denied, authentication failed",
        );
    }
    match (method.as_str(), rest) {
        ("GET", ["api", "v1", "issuing", "cardholders", id]) if *id == AIRWALLEX_CARDHOLDER => reply(
            StatusCode::OK,
            json!({ "cardholder_id": id, "status": "READY", "type": "INDIVIDUAL",
                    "individual": { "name": { "first_name": "Ada", "last_name": "Lovelace" } } }),
        ),
        ("POST", ["api", "v1", "issuing", "cards", "create"]) => {
            let b: Value = serde_json::from_slice(body).unwrap_or_default();
            let ok = b["cardholder_id"] == AIRWALLEX_CARDHOLDER
                && b["form_factor"] == "VIRTUAL"
                && b["is_personalized"] == false
                && b["request_id"].is_string()
                && b["created_by"] == "Ada Lovelace"
                && b["program"]["purpose"].is_string();
            if !ok {
                return refuse(
                    StatusCode::BAD_REQUEST,
                    "validation_failed",
                    "A required field is missing",
                );
            }
            let limits = &b["authorization_controls"]["transaction_limits"];
            let limit = (limits["limits"][0]["amount"].as_f64().unwrap_or(0.0) * 100.0).round() as i64;
            let single = b["authorization_controls"]["allowed_transaction_count"] == "SINGLE";
            let currency = limits["currency"].as_str().unwrap_or("USD").to_owned();
            let c = w.new_card("airwallex", None, limit, &currency, single, b);
            reply(StatusCode::ACCEPTED, airwallex_card(&c))
        }
        ("GET", ["api", "v1", "issuing", "cards", id]) => match w.card_of("airwallex", id) {
            Some(c) => reply(StatusCode::OK, airwallex_card(&c)),
            None => refuse(StatusCode::NOT_FOUND, "resource_not_found", "Card not found"),
        },
        ("GET", ["api", "v1", "issuing", "cards", id, "details"]) => match w.card_of("airwallex", id) {
            Some(c) if c.state == "active" => reply(
                StatusCode::OK,
                json!({ "card_number": c.number, "cvv": c.cvc, "expiry_month": c.exp_month,
                        "expiry_year": c.exp_year, "name_on_card": "ADA LOVELACE" }),
            ),
            Some(_) => refuse(StatusCode::BAD_REQUEST, "card_not_active", "Card is not active"),
            None => refuse(StatusCode::NOT_FOUND, "resource_not_found", "Card not found"),
        },
        ("POST", ["api", "v1", "issuing", "cards", id, "update"]) => {
            let b: Value = serde_json::from_slice(body).unwrap_or_default();
            let map: &[(&str, &str)] = &[("ACTIVE", "active"), ("INACTIVE", "frozen"), ("CLOSED", "closed")];
            let Some(to) = to_state(map, b["card_status"].as_str()) else {
                return refuse(StatusCode::BAD_REQUEST, "validation_failed", "card_status");
            };
            if w.card_of("airwallex", id).is_none() {
                return refuse(StatusCode::NOT_FOUND, "resource_not_found", "Card not found");
            }
            w.set_state(id, to);
            reply(
                StatusCode::OK,
                airwallex_card(&w.card_of("airwallex", id).unwrap()),
            )
        }
        _ => refuse(StatusCode::NOT_FOUND, "not_found", "Not found"),
    }
}

// ── Revolut Business ────────────────────────────────────────────────────────

fn revolut_card(c: &FakeCard) -> Value {
    json!({
        "id": c.id, "last_digits": last4(c),
        "expiry": format!("{:02}/{}", c.exp_month, c.exp_year), "virtual": true,
        "state": match c.state.as_str() { "active" => "active", "frozen" => "frozen", _ => "terminated" },
        "label": c.request["label"], "holder_id": REVOLUT_MEMBER,
        "spending_limits": c.request["spending_limits"],
        "spending_period": c.request["spending_period"],
    })
}

fn revolut(s: &Shared, method: &Method, uri: &Uri, rest: &[&str], h: &HeaderMap, body: &[u8]) -> Response {
    let refuse = |code: u16, status: StatusCode, message: &str| {
        reply(
            status,
            json!({ "error_id": "x", "code": code, "message": message }),
        )
    };
    if header(h, "authorization") != format!("Bearer {REVOLUT_KEY}") {
        return refuse(
            1000,
            StatusCode::UNAUTHORIZED,
            "The request should be authorized.",
        );
    }
    let mut w = s.world.lock().unwrap();
    if let Some(public) = &w.revolut_public_key {
        let stamp = header(h, "revolut-api-timestamp");
        let sig = STANDARD
            .decode(header(h, "revolut-api-signature"))
            .unwrap_or_default();
        let msg = crate::revolut::signed_message(
            stamp,
            method.as_str(),
            uri.path(),
            uri.query().unwrap_or_default(),
            std::str::from_utf8(body).unwrap_or_default(),
        );
        let ok = !stamp.is_empty()
            && UnparsedPublicKey::new(&signature::ED25519, public)
                .verify(msg.as_bytes(), &sig)
                .is_ok();
        if !ok {
            return refuse(9002, StatusCode::UNAUTHORIZED, "Invalid signature");
        }
    } else if !header(h, "revolut-api-signature").is_empty() {
        return refuse(9002, StatusCode::BAD_REQUEST, "This key has no signing key");
    }
    match (method.as_str(), rest) {
        ("GET", ["team-members"]) => reply(
            StatusCode::OK,
            json!([{ "id": REVOLUT_MEMBER, "email": REVOLUT_EMAIL, "first_name": "Ada", "last_name": "Lovelace", "state": "active" }]),
        ),
        ("GET", ["accounts"]) => reply(
            StatusCode::OK,
            json!([{ "id": "a1", "currency": "EUR", "state": "active" },
                   { "id": "a2", "currency": "GBP", "state": "active" },
                   { "id": "a3", "currency": "USD", "state": "inactive" }]),
        ),
        ("POST", ["cards"]) => {
            let b: Value = serde_json::from_slice(body).unwrap_or_default();
            if b["virtual"] != true || b["request_id"].as_str().is_none_or(|r| r.len() > 40) {
                return refuse(3000, StatusCode::BAD_REQUEST, "Invalid request");
            }
            if b["holder_id"] != REVOLUT_MEMBER {
                return refuse(3001, StatusCode::NOT_FOUND, "Team member not found");
            }
            let all_time = &b["spending_limits"]["all_time"];
            let limit = (all_time["amount"].as_f64().unwrap_or(0.0) * 100.0).round() as i64;
            let currency = all_time["currency"].as_str().unwrap_or_default().to_owned();
            let c = w.new_card("revolut_business", None, limit, &currency, false, b);
            reply(StatusCode::CREATED, revolut_card(&c))
        }
        ("GET", ["cards", id]) => match w.card_of("revolut_business", id) {
            Some(c) => reply(StatusCode::OK, revolut_card(&c)),
            None => refuse(3002, StatusCode::NOT_FOUND, "Card not found"),
        },
        ("GET", ["cards", id, "sensitive-details"]) => match w.card_of("revolut_business", id) {
            Some(c) => reply(
                StatusCode::OK,
                json!({ "pan": c.number, "cvv": c.cvc, "expiry": format!("{:02}/{}", c.exp_month, c.exp_year) }),
            ),
            None => refuse(3002, StatusCode::NOT_FOUND, "Card not found"),
        },
        ("POST", ["cards", id, "freeze"]) => match w.card_of("revolut_business", id) {
            Some(c) if c.state == "active" => {
                w.set_state(id, "frozen");
                StatusCode::NO_CONTENT.into_response()
            }
            Some(_) => refuse(9002, StatusCode::FORBIDDEN, "Card is not active"),
            None => refuse(3002, StatusCode::NOT_FOUND, "Card not found"),
        },
        ("DELETE", ["cards", id]) => match w.card_of("revolut_business", id) {
            Some(_) => {
                w.set_state(id, "closed");
                StatusCode::NO_CONTENT.into_response()
            }
            None => refuse(3002, StatusCode::NOT_FOUND, "Card not found"),
        },
        _ => refuse(3000, StatusCode::NOT_FOUND, "Not found"),
    }
}

// ── Qonto ───────────────────────────────────────────────────────────────────

fn qonto_error(status: StatusCode, code: &str, detail: &str) -> Response {
    reply(
        status,
        json!({ "errors": [{ "code": code, "detail": detail }], "trace_id": "x" }),
    )
}

fn qonto_card(c: &FakeCard) -> Value {
    json!({
        "id": c.id, "nickname": null, "card_level": "flash",
        "status": match c.state.as_str() { "active" => "live", "frozen" => "paused", _ => "discarded" },
        "mask_pan": format!("411111******{}", last4(c)), "last_digits": last4(c),
        "exp_month": format!("{:02}", c.exp_month), "exp_year": c.exp_year.to_string(),
        "payment_lifespan_limit": c.request["card"]["payment_lifespan_limit"],
        "pre_expires_at": c.request["card"]["pre_expires_at"],
    })
}

/// Qonto's sign-in page, as if the person allowed at once: back to Bragnan with a code.
fn qonto_allow(s: &Shared, query: &str) -> Response {
    let q: BTreeMap<String, String> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let (Some(back), Some(state)) = (q.get("redirect_uri"), q.get("state")) else {
        return reply(StatusCode::BAD_REQUEST, json!({ "error": "invalid_request" }));
    };
    if q.get("client_id").map(String::as_str) != Some(QONTO_CLIENT) {
        return reply(StatusCode::BAD_REQUEST, json!({ "error": "invalid_client" }));
    }
    let Ok(mut to) = url::Url::parse(back) else {
        return reply(StatusCode::BAD_REQUEST, json!({ "error": "invalid_request" }));
    };
    let code = format!("code-{}", uuid::Uuid::new_v4());
    s.world.lock().unwrap().qonto_codes.push(code.clone());
    to.query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", state);
    (
        StatusCode::SEE_OTHER,
        [(axum::http::header::LOCATION, to.to_string())],
    )
        .into_response()
}

fn qonto(s: &Shared, method: &Method, rest: &[&str], query: &str, h: &HeaderMap, body: &[u8]) -> Response {
    if header(h, "x-qonto-staging-token") != QONTO_STAGING {
        return qonto_error(StatusCode::UNAUTHORIZED, "unauthorized", "Missing staging token");
    }
    let mut w = s.world.lock().unwrap();
    if let ("POST", ["web", "oauth2", "token"]) = (method.as_str(), rest) {
        let f = form(body);
        let get = |k: &str| f.get(k).map(String::as_str);
        if header(h, "authorization").starts_with("Basic")
            || get("client_id") != Some(QONTO_CLIENT)
            || get("client_secret") != Some(QONTO_SECRET)
        {
            return reply(StatusCode::UNAUTHORIZED, json!({ "error": "invalid_client" }));
        }
        let granted = match get("grant_type") {
            Some("authorization_code") => {
                let code = get("code").unwrap_or_default().to_owned();
                match w.qonto_codes.iter().position(|c| *c == code) {
                    Some(i) => {
                        w.qonto_codes.remove(i);
                        true
                    }
                    None => false,
                }
            }
            Some("refresh_token") => {
                get("refresh_token").is_some() && get("refresh_token") == w.qonto_refresh.as_deref()
            }
            _ => false,
        };
        if !granted {
            return reply(StatusCode::BAD_REQUEST, json!({ "error": "invalid_grant" }));
        }
        let access = format!("qat-{}", uuid::Uuid::new_v4());
        let refresh = format!("qrt-{}", uuid::Uuid::new_v4());
        w.qonto_access.push(access.clone());
        // The refresh token rotates.
        w.qonto_refresh = Some(refresh.clone());
        return reply(
            StatusCode::OK,
            json!({ "access_token": access, "expires_in": 3600, "refresh_token": refresh,
                    "scope": crate::qonto::SCOPES, "token_type": "bearer" }),
        );
    }
    let bearer = header(h, "authorization")
        .strip_prefix("Bearer ")
        .unwrap_or_default();
    if !w.qonto_access.iter().any(|t| t == bearer) {
        return qonto_error(StatusCode::UNAUTHORIZED, "unauthorized", "Invalid access token");
    }
    match (method.as_str(), rest) {
        ("GET", ["v2", "membership"]) => reply(
            StatusCode::OK,
            json!({ "membership": { "id": "m-1", "first_name": "Ada", "last_name": "Lovelace", "role": "owner", "status": "active" } }),
        ),
        ("GET", ["v2", "organization"]) => reply(
            StatusCode::OK,
            json!({ "organization": { "id": "o-1", "legal_name": "Analytical Engines SAS", "bank_accounts": [
                { "id": "ba-2", "currency": "EUR", "status": "active", "main": false },
                { "id": "ba-1", "currency": "EUR", "status": "active", "main": true },
            ]}}),
        ),
        ("POST", ["v2", "cards"]) => {
            if header(h, "x-qonto-idempotency-key").is_empty() {
                return qonto_error(
                    StatusCode::BAD_REQUEST,
                    "parameter_missing",
                    "X-Qonto-Idempotency-Key",
                );
            }
            let b: Value = serde_json::from_slice(body).unwrap_or_default();
            let card = &b["card"];
            let ok = card["card_level"] == "flash"
                && card["holder_id"] == "m-1"
                && card["initiator_id"] == "m-1"
                && card["organization_id"] == "o-1"
                && card["bank_account_id"] == "ba-1"
                && card["payment_lifespan_limit"]
                    .as_i64()
                    .is_some_and(|l| (5..=20_000).contains(&l))
                && card["pre_expires_at"].is_string();
            if !ok {
                return qonto_error(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "card");
            }
            let sca = header(h, "x-qonto-sca-session-token");
            if sca.is_empty() {
                let token = format!("sca-{}", uuid::Uuid::new_v4());
                w.qonto_sca.insert(token.clone(), "waiting".into());
                return reply(
                    StatusCode::PRECONDITION_REQUIRED,
                    json!({ "errors": [{ "code": "sca_required", "detail": "SCA required" }],
                            "message": "SCA required", "sca_session_token": token }),
                );
            }
            if w.qonto_sca.get(sca).map(String::as_str) != Some("allow") {
                return qonto_error(
                    StatusCode::PRECONDITION_FAILED,
                    "sca_invalid",
                    "SCA session not approved",
                );
            }
            w.qonto_sca.remove(sca);
            let limit = card["payment_lifespan_limit"].as_i64().unwrap_or(0) * 100;
            let c = w.new_card("qonto", None, limit, "EUR", false, b);
            reply(StatusCode::OK, json!({ "card": qonto_card(&c) }))
        }
        ("GET", ["v2", "sca_sessions" | "mocked_sca_sessions", token]) => match w.qonto_sca.get(*token) {
            Some(r) => reply(StatusCode::OK, json!({ "result": r, "canceled_at": "" })),
            None => qonto_error(StatusCode::NOT_FOUND, "not_found", "SCA session"),
        },
        ("GET", ["v2", "cards"]) => {
            let ids: Vec<String> = url::form_urlencoded::parse(query.as_bytes())
                .filter(|(k, _)| k == "ids[]")
                .map(|(_, v)| v.into_owned())
                .collect();
            let cards: Vec<Value> = ids
                .iter()
                .filter_map(|id| w.card_of("qonto", id))
                .map(|c| qonto_card(&c))
                .collect();
            let count = cards.len();
            reply(
                StatusCode::OK,
                json!({ "cards": cards, "meta": { "current_page": 1, "total_count": count } }),
            )
        }
        ("PUT", ["v2", "cards", id, action]) => {
            if w.card_of("qonto", id).is_none() {
                return qonto_error(StatusCode::NOT_FOUND, "not_found", "card");
            }
            let to = match *action {
                "lock" => "frozen",
                "discard" => "closed",
                _ => return qonto_error(StatusCode::NOT_FOUND, "not_found", "action"),
            };
            w.set_state(id, to);
            reply(
                StatusCode::OK,
                json!({ "card": qonto_card(&w.card_of("qonto", id).unwrap()) }),
            )
        }
        _ => qonto_error(StatusCode::NOT_FOUND, "not_found", "route"),
    }
}

// ── bunq ────────────────────────────────────────────────────────────────────

/// An answer signed with bunq's key over its body.
fn bunq_reply(s: &Shared, status: StatusCode, body: Value) -> Response {
    let bytes = body.to_string().into_bytes();
    let mut sig = vec![0u8; s.bunq_key.public_modulus_len()];
    s.bunq_key
        .sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), &bytes, &mut sig)
        .unwrap();
    (
        status,
        [
            ("content-type", "application/json".to_owned()),
            ("x-bunq-server-signature", STANDARD.encode(sig)),
        ],
        bytes,
    )
        .into_response()
}

fn bunq_error(s: &Shared, status: StatusCode, description: &str) -> Response {
    bunq_reply(
        s,
        status,
        json!({ "Error": [{ "error_description": description, "error_description_translated": description }] }),
    )
}

fn pem_der(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect::<String>();
    STANDARD.decode(body.trim()).ok()
}

fn bunq_card(c: &FakeCard) -> Value {
    json!({ "CardDebit": {
        "id": c.id.parse::<u64>().unwrap_or(0), "type": "MASTERCARD", "second_line": c.request["second_line"],
        "status": match c.state.as_str() { "active" => "ACTIVE", "frozen" => "DEACTIVATED", _ => "CANCELLED" },
        "order_status": "VIRTUAL_DELIVERY",
        "expiry_date": format!("{}-{:02}-28", c.exp_year, c.exp_month),
        "card_limit": c.request["card_limit"],
        "primary_account_numbers": [{ "id": 1, "four_digit": last4(c), "status": "ACTIVE" }],
    }})
}

fn bunq(s: &Shared, method: &Method, rest: &[&str], h: &HeaderMap, body: &[u8]) -> Response {
    if header(h, "cache-control").is_empty() || header(h, "user-agent").is_empty() {
        return bunq_error(s, StatusCode::BAD_REQUEST, "Missing required header.");
    }
    let mut w = s.world.lock().unwrap();
    // Every request with a body after the installation is signed with the installed key.
    if !matches!(rest, ["installation"]) && !body.is_empty() {
        let sig = STANDARD
            .decode(header(h, "x-bunq-client-signature"))
            .unwrap_or_default();
        let ok = w.bunq_client_key.as_ref().is_some_and(|k| {
            UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, k)
                .verify(body, &sig)
                .is_ok()
        });
        if !ok {
            return bunq_error(
                s,
                StatusCode::from_u16(466).unwrap(),
                "Request signature is required or invalid.",
            );
        }
    }
    let auth = header(h, "x-bunq-client-authentication");
    let b: Value = serde_json::from_slice(body).unwrap_or_default();
    let user = BUNQ_USER.to_string();
    match (method.as_str(), rest) {
        ("POST", ["installation"]) => {
            let Some(der) = b["client_public_key"].as_str().and_then(pem_der) else {
                return bunq_error(s, StatusCode::BAD_REQUEST, "client_public_key is required.");
            };
            let token = format!("inst-{}", uuid::Uuid::new_v4());
            w.bunq_client_key = Some(der);
            w.bunq_installation = Some(token.clone());
            let public = AsDer::<PublicKeyX509Der>::as_der(s.bunq_key.public_key()).unwrap();
            let pem = format!(
                "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----\n",
                STANDARD.encode(public.as_ref())
            );
            // Not signed: the client does not have bunq's key yet.
            reply(
                StatusCode::OK,
                json!({ "Response": [{ "Id": { "id": 1 } }, { "Token": { "id": 2, "token": token } },
                                     { "ServerPublicKey": { "server_public_key": pem } }] }),
            )
        }
        ("POST", ["device-server"]) => {
            if w.bunq_installation.as_deref() != Some(auth) || b["secret"] != BUNQ_KEY {
                return bunq_error(s, StatusCode::UNAUTHORIZED, "Insufficient authentication.");
            }
            w.bunq_device = true;
            bunq_reply(s, StatusCode::OK, json!({ "Response": [{ "Id": { "id": 3 } }] }))
        }
        ("POST", ["session-server"]) => {
            if w.bunq_installation.as_deref() != Some(auth) || !w.bunq_device || b["secret"] != BUNQ_KEY {
                return bunq_error(s, StatusCode::UNAUTHORIZED, "Insufficient authentication.");
            }
            let token = format!("session-{}", uuid::Uuid::new_v4());
            w.bunq_sessions.push(token.clone());
            bunq_reply(
                s,
                StatusCode::OK,
                json!({ "Response": [{ "Id": { "id": 4 } }, { "Token": { "id": 5, "token": token } },
                                     { "UserPerson": { "id": BUNQ_USER, "display_name": "Ada" } }] }),
            )
        }
        (_, ["user", u, ..]) if *u != user => bunq_error(s, StatusCode::NOT_FOUND, "User not found."),
        _ if !w.bunq_sessions.iter().any(|t| t == auth) => {
            bunq_error(s, StatusCode::UNAUTHORIZED, "Insufficient authentication.")
        }
        ("GET", ["user", _, "card-name"]) => bunq_reply(
            s,
            StatusCode::OK,
            json!({ "Response": [{ "CardUserNameArray": { "possible_card_name_array": ["A. LOVELACE", "ADA LOVELACE"] } }] }),
        ),
        ("POST", ["user", _, "card-debit"]) => {
            let ok = b["name_on_card"] == "A. LOVELACE"
                && b["type"] == "MASTERCARD"
                && b["order_status"] == "VIRTUAL_DELIVERY"
                && b["second_line"].as_str().is_some_and(|l| l.len() <= 17);
            if !ok {
                return bunq_error(s, StatusCode::BAD_REQUEST, "Invalid card order.");
            }
            let id = (1001 + w.serial).to_string();
            let c = w.new_card("bunq", Some(id), 0, "EUR", false, b);
            let n: u64 = c.id.parse().unwrap();
            bunq_reply(s, StatusCode::OK, json!({ "Response": [{ "Id": { "id": n } }] }))
        }
        ("GET", ["user", _, "card", id]) => match w.card_of("bunq", id) {
            Some(c) => bunq_reply(s, StatusCode::OK, json!({ "Response": [bunq_card(&c)] })),
            None => bunq_error(s, StatusCode::NOT_FOUND, "Card not found."),
        },
        ("PUT", ["user", _, "card", id]) => {
            let Some(mut c) = w.card_of("bunq", id) else {
                return bunq_error(s, StatusCode::NOT_FOUND, "Card not found.");
            };
            if let Some(limit) = b.get("card_limit") {
                let value: f64 = limit["value"]
                    .as_str()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0.0);
                c.limit = (value * 100.0).round() as i64;
                c.request["card_limit"] = limit.clone();
            }
            if let Some(status) = b["status"].as_str() {
                let map: &[(&str, &str)] = &[
                    ("ACTIVE", "active"),
                    ("DEACTIVATED", "frozen"),
                    ("CANCELLED", "closed"),
                ];
                let Some(to) = to_state(map, Some(status)) else {
                    return bunq_error(s, StatusCode::BAD_REQUEST, "Invalid status.");
                };
                c.state = to.into();
            }
            let n: u64 = c.id.parse().unwrap();
            w.cards.insert(c.id.clone(), c);
            bunq_reply(s, StatusCode::OK, json!({ "Response": [{ "Id": { "id": n } }] }))
        }
        _ => bunq_error(s, StatusCode::NOT_FOUND, "Route not found."),
    }
}
