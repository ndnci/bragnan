//! A small web API for tests (feature `testing`): notes over REST and GraphQL, behind one key. It
//! says what it can do (an OpenAPI document and a GraphQL schema), repeats what it received at
//! `/v1/echo` as careless APIs do, gives short-lived tokens for a login, and records every call.
//! Never use it outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::services::Service;

/// The second key that everything under `/two` asks for.
pub const APP_KEY: &str = "app-key-1234567890";

static SERVICES: Mutex<Vec<&'static Service>> = Mutex::new(Vec::new());

/// The services the tests of this process added to the ready-made ones.
pub fn services() -> Vec<&'static Service> {
    SERVICES.lock().unwrap().clone()
}

/// The login that gets tokens at `/token`, and the token it gets.
pub const CLIENT: (&str, &str) = ("client-1", "client-secret-1");
pub const GIVEN_TOKEN: &str = "short-lived-token-1";

#[derive(Default)]
struct Shared {
    key: String,
    /// `METHOD path?query body` of each call a key opened.
    calls: Vec<String>,
    tokens_given: usize,
}

#[derive(Clone)]
pub struct FakeApi {
    /// `http://127.0.0.1:<port>`, to allow it as a private address.
    pub origin: String,
    shared: Arc<Mutex<Shared>>,
}

impl FakeApi {
    pub fn calls(&self) -> Vec<String> {
        self.shared.lock().unwrap().calls.clone()
    }

    pub fn tokens_given(&self) -> usize {
        self.shared.lock().unwrap().tokens_given
    }

    /// Adds what is under `/bot` to the services Bragnan knows: one that wants the word `Bot` before its key.
    pub fn becomes_known(&self) {
        let service = serde_json::from_value(json!({
            "id": format!("bots{}", self.origin.rsplit(':').next().unwrap()),
            "name": "Bots",
            "kind": "rest",
            "category": "messages",
            "base_url": format!("{}/bot", self.origin),
            "auth": { "as": "header", "name": "Authorization", "prefix": "Bot " },
            "docs_url": "https://bots.example/docs",
            "check": { "method": "GET", "path": "/me" }
        }));
        SERVICES
            .lock()
            .unwrap()
            .push(Box::leak(Box::new(service.unwrap())));
    }

    /// From now on only `key` opens it.
    pub fn change_key(&self, key: &str) {
        self.shared.lock().unwrap().key = key.to_owned();
    }
}

/// The OpenAPI document the server gives at `/openapi.json`.
pub fn document() -> Value {
    json!({
        "openapi": "3.1.0",
        "info": { "title": "Fake notes", "version": "1" },
        "servers": [{ "url": "/v1" }],
        "paths": {
            "/notes": {
                "get": { "operationId": "listNotes", "summary": "List the notes",
                         "parameters": [{ "name": "limit", "in": "query", "schema": { "type": "integer" } }] },
                "post": { "operationId": "addNote", "summary": "Add a note", "requestBody": { "required": true,
                    "content": { "application/json": { "schema": { "type": "object",
                        "required": ["text"], "properties": { "text": { "type": "string" } } } } } } }
            },
            "/notes/{id}": {
                "delete": { "operationId": "deleteNote", "summary": "Delete a note",
                            "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }] }
            }
        }
    })
}

fn schema() -> Value {
    let text = json!({ "kind": "SCALAR", "name": "String" });
    json!({ "data": { "__schema": {
        "queryType": { "name": "Query" },
        "mutationType": { "name": "Mutation" },
        "types": [
            { "kind": "OBJECT", "name": "Query", "fields": [
                { "name": "notes", "description": "The notes", "args": [], "type": { "kind": "LIST", "name": null, "ofType": { "kind": "OBJECT", "name": "Note" } } }] },
            { "kind": "OBJECT", "name": "Mutation", "fields": [
                { "name": "addNote", "description": "Adds a note", "args": [{ "name": "text", "type": text }], "type": { "kind": "OBJECT", "name": "Note" } }] },
            { "kind": "OBJECT", "name": "Note", "fields": [{ "name": "text", "args": [], "type": text }] },
            text
        ]
    } } })
}

async fn handle(
    State(shared): State<Arc<Mutex<Shared>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Response {
    let mut s = shared.lock().unwrap();
    let path = uri.path();
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if path == "/token" {
        let expected = STANDARD.encode(format!("{}:{}", CLIENT.0, CLIENT.1));
        if auth != format!("Basic {expected}") || !body.contains("grant_type=client_credentials") {
            return (StatusCode::UNAUTHORIZED, "refused").into_response();
        }
        s.tokens_given += 1;
        let given = json!({ "access_token": GIVEN_TOKEN, "token_type": "Bearer", "expires_in": 3600 });
        return Json(given).into_response();
    }
    // As many APIs, Discord among them: nothing at their own address, whatever the key is.
    if path == "/silent" {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Like the bots of Discord: another word before the key.
    let word = if path.starts_with("/bot") { "Bot" } else { "Bearer" };
    if auth != format!("{word} {}", s.key) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "wrong key" }))).into_response();
    }
    // An application key beside the person's own, as some APIs want: `X-App-Key: App <key>`.
    let app = headers
        .get("x-app-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if path.starts_with("/two") && app != format!("App {APP_KEY}") {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "wrong application" })),
        )
            .into_response();
    }
    if path == "/openapi.json" {
        return Json(document()).into_response();
    }
    if path == "/graphql" {
        let asked: Value = serde_json::from_str(&body).unwrap_or_default();
        let query = asked["query"].as_str().unwrap_or_default();
        if query.contains("__schema") {
            return Json(schema()).into_response();
        }
        if query.contains("__typename") {
            return Json(json!({ "data": { "__typename": "Query" } })).into_response();
        }
    }
    s.calls
        .push(format!("{method} {uri} {body}").trim_end().to_owned());
    match (method.as_str(), path) {
        ("POST", "/graphql") => {
            Json(json!({ "data": { "notes": [{ "text": "buy milk" }] } })).into_response()
        }
        // As a site behind Cloudflare that refuses the address it is called from.
        ("GET", "/v1/walled") => (
            StatusCode::FORBIDDEN,
            [("cf-ray", "8f0c-CDG")],
            "error code: 1006",
        )
            .into_response(),
        ("GET", "/v1/notes" | "/silent/notes") => {
            Json(json!({ "results": [{ "id": 1, "text": "buy milk" }], "next": null })).into_response()
        }
        ("POST", "/v1/notes") => (StatusCode::CREATED, Json(json!({ "id": 2 }))).into_response(),
        ("DELETE", _) => StatusCode::NO_CONTENT.into_response(),
        ("GET", "/bot/me") => Json(json!({ "id": 1 })).into_response(),
        ("GET", "/two/echo") => Json(json!({ "you_sent": auth, "and": app })).into_response(),
        ("GET", "/v1/echo") => Json(json!({ "you_sent": auth, "to": uri.to_string() })).into_response(),
        ("GET", "/v1/moved") => {
            let to = [(header::LOCATION, "https://elsewhere.example/")];
            (StatusCode::FOUND, to).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Starts the API on a free loopback port; it asks for `Authorization: Bearer <key>`.
pub async fn start(key: &str) -> FakeApi {
    let shared = Arc::new(Mutex::new(Shared {
        key: key.to_owned(),
        ..Shared::default()
    }));
    let app = Router::new().fallback(handle).with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    FakeApi {
        origin: format!("http://{addr}"),
        shared,
    }
}
