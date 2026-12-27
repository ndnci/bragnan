// cspell:ignore CLBD CRDT DBIT Wwpb errlist
//! Stand-in services for tests (feature `testing`), on one loopback port: Enable Banking under `/enable`, SimpleFIN under
//! `/simplefin`. Never use it outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::Settings;

/// The only code that the bank gives.
pub const CODE: &str = "yes-from-the-bank";
/// The handle of the account of the bank, for as long as a session lasts.
pub const HANDLE: &str = "07cc67f4-45d6-494b-adac-09b5cbc7e2b5";

#[derive(Default)]
struct Shared {
    /// `redirect_urls` of the application.
    redirects: Vec<String>,
    /// Lines of the bank, as Enable Banking gives them, two on each page.
    lines: Vec<Value>,
    /// Accounts of SimpleFIN, as it gives them.
    simple: Vec<Value>,
    /// Problems beside them (`errlist`).
    problems: Vec<Value>,
    claimed: bool,
    /// Answered to everything: a status and an error code.
    down: Option<(u16, String)>,
    log: Vec<String>,
}

#[derive(Clone)]
pub struct Standin {
    /// `http://127.0.0.1:<port>`.
    pub url: String,
    shared: Arc<Mutex<Shared>>,
}

impl Standin {
    pub fn settings(&self) -> Settings {
        Settings {
            enable_api: format!("{}/enable", self.url),
            private_origins: Arc::new(vec![self.url.clone()]),
            ..Settings::default()
        }
    }

    /// A setup token of SimpleFIN, which works once.
    pub fn token(&self) -> String {
        self.shared.lock().unwrap().claimed = false;
        STANDARD.encode(format!("{}/simplefin/claim/one", self.url))
    }

    pub fn set_redirect(&self, url: &str) {
        self.shared.lock().unwrap().redirects = vec![url.to_owned()];
    }

    pub fn set_lines(&self, lines: Vec<Value>) {
        self.shared.lock().unwrap().lines = lines;
    }

    pub fn set_simple(&self, accounts: Vec<Value>, problems: Vec<Value>) {
        let mut s = self.shared.lock().unwrap();
        (s.simple, s.problems) = (accounts, problems);
    }

    /// Every request is answered with this status and this error, until `None`.
    pub fn set_down(&self, down: Option<(u16, &str)>) {
        self.shared.lock().unwrap().down = down.map(|(s, e)| (s, e.to_owned()));
    }

    /// Requests seen (`METHOD path?query`), then forgotten.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.lock().unwrap().log)
    }
}

/// A line of the bank.
pub fn line(reference: &str, day: &str, out: bool, amount: &str, who: &str, what: &str) -> Value {
    json!({
        "entry_reference": reference, "status": "BOOK", "booking_date": day,
        "credit_debit_indicator": if out { "DBIT" } else { "CRDT" },
        "transaction_amount": { "currency": "EUR", "amount": amount },
        (if out { "creditor" } else { "debtor" }): { "name": who },
        "remittance_information": [what],
    })
}

pub async fn start() -> Standin {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let standin = Standin {
        url: format!("http://{}", listener.local_addr().unwrap()),
        shared: Arc::default(),
    };
    let app = Router::new().fallback(answer).with_state(standin.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    standin
}

fn json(status: u16, body: Value) -> Response {
    (
        StatusCode::from_u16(status).unwrap(),
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

async fn answer(
    State(me): State<Standin>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut s = me.shared.lock().unwrap();
    s.log.push(format!("{method} {uri}"));
    if let Some((status, error)) = &s.down {
        return json(*status, json!({ "error": error, "code": status }));
    }
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let path = uri.path().to_owned();
    if let Some(path) = path.strip_prefix("/simplefin") {
        return simple(&me, &mut s, &method, path, &auth);
    }
    let Some(path) = path.strip_prefix("/enable") else {
        return json(404, json!({}));
    };
    // The signature itself is tested where it is made (`bragnan_vault::rs256`).
    if auth
        .strip_prefix("Bearer ")
        .is_none_or(|t| t.split('.').count() != 3)
    {
        return json(401, json!({ "error": "UNAUTHORIZED" }));
    }
    let said: Value = serde_json::from_slice(&body).unwrap_or_default();
    match (method.as_str(), path) {
        ("GET", "/application") => json(
            200,
            json!({ "name": "Mine", "active": true, "redirect_urls": s.redirects, "countries": ["FR", "FI"] }),
        ),
        ("GET", "/aspsps") => json(
            200,
            json!({ "aspsps": [
                { "name": "Harbour Bank", "country": "FR", "maximum_consent_validity": 15_552_000 },
                { "name": "Bank of the Hills", "country": "FR" }
            ] }),
        ),
        ("POST", "/auth") => {
            let back = said["redirect_url"].as_str().unwrap_or_default();
            let state = said["state"].as_str().unwrap_or_default();
            json(
                200,
                json!({ "url": format!("{back}?code={CODE}&state={state}"), "authorization_id": "a" }),
            )
        }
        ("POST", "/sessions") if said["code"] == CODE => json(
            200,
            json!({
                "session_id": "4604aad7-3b0a-4d43-8b0c-1f5a0d7d6a10",
                "access": { "valid_until": "2999-06-20T00:00:00+00:00" },
                "accounts": [{ "uid": HANDLE, "identification_hash": "WwpbC", "currency": "EUR", "name": "Ada",
                               "details": "Current account", "account_id": { "iban": "FR7630006000011234567890189" } }]
            }),
        ),
        ("POST", "/sessions") => json(400, json!({ "error": "WRONG_AUTHORIZATION_CODE" })),
        ("DELETE", p) if p.starts_with("/sessions/") => json(200, json!({ "message": "OK" })),
        ("GET", p) if p == format!("/accounts/{HANDLE}/balances") => json(
            200,
            json!({ "balances": [{ "balance_type": "CLBD", "reference_date": "2026-05-31",
                                   "balance_amount": { "currency": "EUR", "amount": "1500.25" } }] }),
        ),
        ("GET", p) if p == format!("/accounts/{HANDLE}/transactions") => {
            let page: usize = uri
                .query()
                .unwrap_or_default()
                .split('&')
                .find_map(|q| q.strip_prefix("continuation_key=page"))
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            let more = s.lines.len() > (page + 1) * 2;
            let some: Vec<Value> = s.lines.iter().skip(page * 2).take(2).cloned().collect();
            json(
                200,
                json!({ "transactions": some, "continuation_key": more.then(|| format!("page{}", page + 1)) }),
            )
        }
        _ => json(404, json!({ "error": "NOT_FOUND" })),
    }
}

fn simple(me: &Standin, s: &mut Shared, method: &Method, path: &str, auth: &str) -> Response {
    match (method.as_str(), path) {
        ("POST", "/claim/one") if !s.claimed => {
            s.claimed = true;
            let host = me.url.trim_start_matches("http://");
            // A sign that an address must write otherwise.
            format!("http://ada:p%40ss@{host}/simplefin").into_response()
        }
        ("POST", "/claim/one") => {
            (StatusCode::FORBIDDEN, "Forbidden (was it already claimed?)").into_response()
        }
        ("GET", "/accounts") if auth == format!("Basic {}", STANDARD.encode("ada:p@ss")) => json(
            200,
            json!({
                "errlist": s.problems,
                "connections": [{ "conn_id": "CON-1", "org_name": "River Credit Union" }],
                "accounts": s.simple
            }),
        ),
        _ => json(403, json!({ "errlist": [{ "code": "gen.auth" }] })),
    }
}
