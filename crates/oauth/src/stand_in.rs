//! Stand-ins for the subscription services of ADR-0070 (feature `testing`): OpenAI's sign-in for
//! open-source apps with the parts of its API a ChatGPT plan uses, and OpenRouter's sign-in. They
//! check what the real services document (PKCE, the loopback callback, the issued client ID, the
//! `resource`, rotating refresh tokens, `store: false` and `stream: true`), sign ID tokens with
//! their own key (ES256) and record what they were asked. Never use them outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Subscriptions;

/// How the stand-in behaves.
#[derive(Clone)]
pub struct Options {
    /// The ChatGPT account (the ID token's `sub` and `email`).
    pub subject: String,
    pub email: String,
    /// The person allows Bragnan to use their plan (`chatgpt.tokens.use.direct` granted).
    pub plan: bool,
    /// The person refuses at the consent screen.
    pub deny: bool,
    /// A new registration comes back without its issued client ID.
    pub omit_client_id: bool,
    /// The ID token carries another nonce than the one asked.
    pub wrong_nonce: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            subject: "user-ada".into(),
            email: "ada@example.org".into(),
            plan: true,
            deny: false,
            omit_client_id: false,
            wrong_nonce: false,
        }
    }
}

struct Code {
    client_id: String,
    redirect_uri: String,
    challenge: String,
    nonce: String,
    scope: String,
}

#[derive(Default)]
struct Shared {
    options: Option<Options>,
    base: String,
    clients: Vec<String>,
    codes: HashMap<String, Code>,
    access: HashMap<String, String>,
    /// Refresh tokens: (client, still valid).
    refresh: HashMap<String, (String, bool)>,
    revoked: Vec<String>,
    /// The query of every authorization request.
    authorizations: Vec<HashMap<String, String>>,
    /// The body of every Responses request.
    responses: Vec<Value>,
    /// OpenRouter: codes and their PKCE challenge, and the keys made.
    openrouter_codes: HashMap<String, String>,
    openrouter_keys: Vec<String>,
    log: Vec<String>,
    next: u64,
}

#[derive(Clone)]
pub struct StandIn {
    /// `http://127.0.0.1:<port>`: OpenAI's issuer, OpenRouter's site, and under `/v1` OpenAI's API.
    pub base: String,
    shared: Arc<Mutex<Shared>>,
}

impl StandIn {
    /// Where the instance finds these services.
    pub fn subscriptions(&self, public_url: &str) -> Subscriptions {
        Subscriptions {
            public_url: public_url.to_owned(),
            chatgpt_issuer: self.base.clone(),
            chatgpt_api_url: format!("{}/v1", self.base),
            openrouter_url: self.base.clone(),
        }
    }

    pub fn set_options(&self, o: Options) {
        self.shared.lock().unwrap().options = Some(o);
    }

    /// The query of the last authorization request.
    pub fn last_authorization(&self) -> HashMap<String, String> {
        self.shared
            .lock()
            .unwrap()
            .authorizations
            .last()
            .cloned()
            .unwrap_or_default()
    }

    /// The body of every Responses request.
    pub fn responses(&self) -> Vec<Value> {
        self.shared.lock().unwrap().responses.clone()
    }

    pub fn revoked(&self) -> Vec<String> {
        self.shared.lock().unwrap().revoked.clone()
    }

    /// Whether `token` is a valid ChatGPT access token.
    pub fn accepts(&self, token: &str) -> bool {
        self.shared.lock().unwrap().access.contains_key(token)
    }

    /// Every access and refresh token issued so far.
    pub fn tokens(&self) -> Vec<String> {
        let s = self.shared.lock().unwrap();
        s.access.keys().chain(s.refresh.keys()).cloned().collect()
    }

    /// The OpenRouter keys made so far.
    pub fn openrouter_keys(&self) -> Vec<String> {
        self.shared.lock().unwrap().openrouter_keys.clone()
    }

    /// What was asked: `authorize`, `token:authorization_code`, `token:refresh_token`, `revoke`…
    pub fn log(&self) -> Vec<String> {
        self.shared.lock().unwrap().log.clone()
    }

    /// Expires every access token now (the next use must refresh).
    pub fn expire_access_tokens(&self) {
        self.shared.lock().unwrap().access.clear();
    }

    /// Plays the browser at the sign-in page: follows `url` and returns the query of the redirect
    /// back to Bragnan.
    pub async fn consent(&self, url: &str) -> HashMap<String, String> {
        let client = bragnan_net::reqwest::Client::builder()
            .redirect(bragnan_net::reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let res = client.get(url).send().await.unwrap();
        assert_eq!(
            res.status().as_u16(),
            303,
            "the sign-in page answered {}",
            res.status()
        );
        let location = res.headers()[header::LOCATION.as_str()]
            .to_str()
            .unwrap()
            .to_owned();
        bragnan_net::Url::parse(&location)
            .unwrap()
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }

    /// OpenRouter's code for a headless sign-in (no callback): what its page would show.
    pub async fn openrouter_code(&self, url: &str) -> String {
        let res = bragnan_net::reqwest::get(url).await.unwrap();
        assert_eq!(res.status().as_u16(), 200);
        let body: Value = res.json().await.unwrap();
        body["code"].as_str().unwrap().to_owned()
    }
}

struct Keys {
    pair: EcdsaKeyPair,
}

fn options(s: &Shared) -> Options {
    s.options.clone().unwrap_or_default()
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "error": code }))).into_response()
}

fn next(s: &mut Shared, prefix: &str) -> String {
    s.next += 1;
    format!("{prefix}{}", s.next)
}

fn b64(v: &Value) -> String {
    URL_SAFE_NO_PAD.encode(v.to_string())
}

fn sign(keys: &Keys, claims: &Value) -> String {
    let msg = format!("{}.{}", b64(&json!({ "alg": "ES256", "kid": "k1" })), b64(claims));
    let sig = keys.pair.sign(&SystemRandom::new(), msg.as_bytes()).unwrap();
    format!("{msg}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref()))
}

type St = (Arc<Mutex<Shared>>, Arc<Keys>);

async fn discovery(State((s, _)): State<St>) -> Json<Value> {
    let b = s.lock().unwrap().base.clone();
    Json(json!({
        "issuer": b,
        "authorization_endpoint": format!("{b}/api/accounts/authorize"),
        "token_endpoint": format!("{b}/api/accounts/oauth/token"),
        "jwks_uri": format!("{b}/.well-known/jwks.json"),
        "revocation_endpoint": format!("{b}/api/accounts/oauth/revoke"),
    }))
}

async fn jwks(State((_, k)): State<St>) -> Json<Value> {
    let p = k.pair.public_key().as_ref().to_vec();
    Json(json!({ "keys": [{
        "kty": "EC", "crv": "P-256", "kid": "k1", "use": "sig",
        "x": URL_SAFE_NO_PAD.encode(&p[1..33]), "y": URL_SAFE_NO_PAD.encode(&p[33..]),
    }]}))
}

async fn authorize(State((s, _)): State<St>, Query(q): Query<HashMap<String, String>>) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("authorize".into());
    s.authorizations.push(q.clone());
    let o = options(&s);
    let redirect = q.get("redirect_uri").cloned().unwrap_or_default();
    // Only a loopback callback on 127.0.0.1 at /auth/callback, any port.
    let loopback = redirect
        .strip_prefix("http://127.0.0.1:")
        .and_then(|r| r.split_once('/'))
        .is_some_and(|(port, path)| port.parse::<u16>().is_ok() && path == "auth/callback");
    let client = q.get("client_id").cloned().unwrap_or_default();
    let new = client == crate::chatgpt::DYNAMIC_CLIENT;
    let ok = loopback
        && q.get("response_type").map(String::as_str) == Some("code")
        && q.get("code_challenge_method").map(String::as_str) == Some("S256")
        && q.get("resource").is_some_and(|r| *r == format!("{}/v1", s.base))
        && q.get("ext_agent_host_id")
            .is_some_and(|h| h.starts_with("urn:uuid:"))
        && q.get("scope").map(String::as_str) == Some(crate::chatgpt::SCOPES)
        && q.contains_key("nonce")
        && q.contains_key("state")
        && (new == q.contains_key("agent_name_hint"))
        && (new || s.clients.contains(&client));
    if !ok {
        return error(StatusCode::BAD_REQUEST, "invalid_request");
    }
    let mut back = bragnan_net::Url::parse(&redirect).unwrap();
    {
        let mut p = back.query_pairs_mut();
        if o.deny {
            p.append_pair("error", "access_denied");
        } else {
            let issued = if new {
                let c = next(&mut s, "oaiapp_");
                s.clients.push(c.clone());
                c
            } else {
                client
            };
            let scope = if o.plan {
                "chatgpt.tokens.use.direct email offline_access openid profile resource.invoke"
            } else {
                "email offline_access openid profile"
            };
            let code = next(&mut s, "code_");
            s.codes.insert(
                code.clone(),
                Code {
                    client_id: issued.clone(),
                    redirect_uri: redirect.clone(),
                    challenge: q["code_challenge"].clone(),
                    nonce: q["nonce"].clone(),
                    scope: scope.into(),
                },
            );
            p.append_pair("code", &code).append_pair("scope", scope);
            if new && !o.omit_client_id {
                p.append_pair("client_id", &issued);
            }
        }
        p.append_pair("state", &q["state"]);
    }
    Redirect::to(back.as_str()).into_response()
}

fn issue(s: &mut Shared, keys: &Keys, client: &str, nonce: Option<&str>, scope: &str) -> Response {
    let o = options(s);
    let at = next(s, "at_");
    let rt = next(s, "rt_");
    s.access.insert(at.clone(), client.to_owned());
    s.refresh.insert(rt.clone(), (client.to_owned(), true));
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let nonce = if o.wrong_nonce { Some("another") } else { nonce };
    let id = sign(
        keys,
        &json!({
            "iss": s.base, "sub": o.subject, "aud": [client], "email": o.email, "email_verified": true,
            "nonce": nonce, "iat": now, "exp": now + 3600,
        }),
    );
    Json(json!({
        "access_token": at, "refresh_token": rt, "id_token": id, "token_type": "Bearer",
        "expires_in": 3600, "scope": scope, "earliest_refresh_at": now + 60,
    }))
    .into_response()
}

async fn token(State((s, k)): State<St>, Form(f): Form<HashMap<String, String>>) -> Response {
    let mut s = s.lock().unwrap();
    let grant = f.get("grant_type").cloned().unwrap_or_default();
    s.log.push(format!("token:{grant}"));
    let client = f.get("client_id").cloned().unwrap_or_default();
    // No client secret, ever; and never the registration entry point.
    if f.contains_key("client_secret")
        || client == crate::chatgpt::DYNAMIC_CLIENT
        || !s.clients.contains(&client)
    {
        return error(StatusCode::UNAUTHORIZED, "invalid_client");
    }
    if f.get("resource").is_none_or(|r| *r != format!("{}/v1", s.base)) {
        return error(StatusCode::BAD_REQUEST, "invalid_target");
    }
    match grant.as_str() {
        "authorization_code" => {
            let Some(code) = s
                .codes
                .remove(f.get("code").map(String::as_str).unwrap_or_default())
            else {
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            };
            let verifier = f.get("code_verifier").cloned().unwrap_or_default();
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
            if challenge != code.challenge {
                s.log.push("refused:pkce".into());
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            }
            if code.client_id != client || f.get("redirect_uri") != Some(&code.redirect_uri) {
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            }
            issue(&mut s, &k, &client, Some(&code.nonce), &code.scope)
        }
        "refresh_token" => {
            let rt = f.get("refresh_token").cloned().unwrap_or_default();
            match s.refresh.get(&rt).cloned() {
                Some((owner, true)) if owner == client && !f.contains_key("scope") => {
                    s.refresh.insert(rt, (owner, false));
                    issue(
                        &mut s,
                        &k,
                        &client,
                        None,
                        "chatgpt.tokens.use.direct email offline_access openid profile resource.invoke",
                    )
                }
                Some((_, false)) => error(StatusCode::BAD_REQUEST, "refresh_token_reused"),
                _ => error(StatusCode::BAD_REQUEST, "invalid_grant"),
            }
        }
        _ => error(StatusCode::BAD_REQUEST, "unsupported_grant_type"),
    }
}

async fn revoke(State((s, _)): State<St>, Form(f): Form<HashMap<String, String>>) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("revoke".into());
    let ok = f.get("token_type_hint").map(String::as_str) == Some("refresh_token")
        && f.get("client_id").is_some_and(|c| s.clients.contains(c));
    if !ok {
        return error(StatusCode::BAD_REQUEST, "invalid_request");
    }
    let t = f.get("token").cloned().unwrap_or_default();
    s.refresh.remove(&t);
    s.revoked.push(t);
    StatusCode::OK.into_response()
}

fn bearer(headers: &HeaderMap) -> String {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_owned()
}

async fn models(State((s, _)): State<St>, headers: HeaderMap) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("models".into());
    if !s.access.contains_key(&bearer(&headers)) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "detail": "Unauthorized" })),
        )
            .into_response();
    }
    Json(json!({ "models": [
        { "slug": "gpt-test-sol", "display_name": "GPT Test Sol", "visibility": "list" },
        { "slug": "gpt-test-internal", "display_name": "Internal", "visibility": "hide" },
        { "slug": "gpt-test-mini", "display_name": "GPT Test Mini", "visibility": "list" },
    ]}))
    .into_response()
}

const NOT_ALLOWED: [&str; 8] = [
    "temperature",
    "top_p",
    "max_output_tokens",
    "previous_response_id",
    "metadata",
    "user",
    "truncation",
    "prompt",
];

async fn responses(State((s, _)): State<St>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("responses".into());
    s.responses.push(body.clone());
    if !s.access.contains_key(&bearer(&headers)) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "detail": "Unauthorized" })),
        )
            .into_response();
    }
    let system = body["input"]
        .as_array()
        .is_some_and(|items| items.iter().any(|i| i["role"] == "system"));
    if body["store"] != json!(false)
        || body["stream"] != json!(true)
        || system
        || NOT_ALLOWED.iter().any(|k| body.get(*k).is_some())
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "code": "subscription_sharing_unsupported_capability", "message": "unsupported" } })),
        )
            .into_response();
    }
    // A request that asks for it plays the plan's usage limit, as OpenAI sends it mid-stream.
    if body["input"].to_string().contains("limit please") {
        return sse(&[(
            "response.failed",
            json!({ "type": "response.failed", "response": { "status": "failed",
                "error": { "code": "subscription_sharing_usage_limit_exceeded", "message": "Usage limit reached" } } }),
        )]);
    }
    let mut events = vec![(
        "response.created",
        json!({ "type": "response.created", "response": { "status": "in_progress" } }),
    )];
    for part in ["Hello ", "from your plan."] {
        events.push((
            "response.output_text.delta",
            json!({ "type": "response.output_text.delta", "delta": part }),
        ));
    }
    if body["tools"].as_array().is_some_and(|t| !t.is_empty())
        && !body["input"].to_string().contains("function_call_output")
    {
        events.push((
            "response.output_item.done",
            json!({ "type": "response.output_item.done", "item": {
                "type": "function_call", "call_id": "call_1", "name": "get_time", "namespace": "bragnan",
                "arguments": "{\"zone\":\"UTC\"}", "status": "completed" } }),
        ));
    }
    events.push((
        "response.completed",
        json!({ "type": "response.completed", "response": { "status": "completed", "usage": {
            "input_tokens": 12, "input_tokens_details": { "cached_tokens": 2 },
            "output_tokens": 5, "output_tokens_details": { "reasoning_tokens": 1 } } } }),
    ));
    sse(&events)
}

fn sse(events: &[(&str, Value)]) -> Response {
    let body: String = events
        .iter()
        .map(|(name, data)| format!("event: {name}\ndata: {data}\n\n"))
        .collect();
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

async fn openrouter_auth(State((s, _)): State<St>, Query(q): Query<HashMap<String, String>>) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("openrouter:auth".into());
    let (Some(challenge), Some("S256")) = (
        q.get("code_challenge"),
        q.get("code_challenge_method").map(String::as_str),
    ) else {
        return error(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let code = next(&mut s, "orc_");
    s.openrouter_codes.insert(code.clone(), challenge.clone());
    match q.get("callback_url") {
        Some(cb) => {
            let mut back = bragnan_net::Url::parse(cb).unwrap();
            back.query_pairs_mut().append_pair("code", &code);
            if let Some(st) = q.get("state") {
                back.query_pairs_mut().append_pair("state", st);
            }
            Redirect::to(back.as_str()).into_response()
        }
        // Headless: the page shows the code.
        None => Json(json!({ "code": code })).into_response(),
    }
}

async fn openrouter_keys(State((s, _)): State<St>, Json(b): Json<Value>) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("openrouter:keys".into());
    if b["code_challenge_method"] != "S256" {
        return error(StatusCode::BAD_REQUEST, "Invalid code_challenge_method");
    }
    let code = b["code"].as_str().unwrap_or_default();
    let verifier = b["code_verifier"].as_str().unwrap_or_default();
    let Some(challenge) = s.openrouter_codes.remove(code) else {
        return error(StatusCode::FORBIDDEN, "Invalid code or code_verifier");
    };
    if URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())) != challenge {
        return error(StatusCode::FORBIDDEN, "Invalid code or code_verifier");
    }
    let key = next(&mut s, "sk-or-v1-test");
    s.openrouter_keys.push(key.clone());
    Json(json!({ "key": key, "user_id": "user_1" })).into_response()
}

async fn openrouter_models(State((s, _)): State<St>, headers: HeaderMap) -> Response {
    let s = s.lock().unwrap();
    if !s.openrouter_keys.contains(&bearer(&headers)) {
        return error(StatusCode::UNAUTHORIZED, "No auth credentials found");
    }
    Json(json!({ "data": [{ "id": "openrouter/test-model", "name": "Test model", "context_length": 8192 }] }))
        .into_response()
}

/// Starts the stand-in on a free loopback port.
pub async fn start(options: Options) -> StandIn {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let shared = Arc::new(Mutex::new(Shared {
        options: Some(options),
        base: base.clone(),
        ..Shared::default()
    }));
    let keys = Arc::new(Keys {
        pair: EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap(),
    });
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/.well-known/jwks.json", get(jwks))
        .route("/api/accounts/authorize", get(authorize))
        .route("/api/accounts/oauth/token", post(token))
        .route("/api/accounts/oauth/revoke", post(revoke))
        .route("/v1/models", get(models))
        .route("/v1/responses", post(responses))
        .route("/auth", get(openrouter_auth))
        .route("/api/v1/auth/keys", post(openrouter_keys))
        .route("/api/v1/models", get(openrouter_models))
        .with_state((shared.clone(), keys));
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    StandIn { base, shared }
}
