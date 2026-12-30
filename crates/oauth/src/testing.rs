//! An OAuth authorization server for tests (feature `testing`). It plays a provider configured by
//! the administrator (a confidential client `test-client` / `test-secret`) and an MCP server's
//! authorization server (metadata, protected resource metadata, dynamic registration of public
//! clients). It checks PKCE, the redirect URI and the resource, rotates refresh tokens (a used one
//! is refused), revokes tokens and records what it was asked. Never use it outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::App;

pub const CLIENT_ID: &str = "test-client";
pub const CLIENT_SECRET: &str = "test-secret";

/// How the fake behaves.
#[derive(Clone)]
pub struct Options {
    /// Put in the ID token.
    pub email: String,
    /// Access token lifetime in seconds.
    pub expires_in: i64,
    /// Every access token has this value (a mail server that compares it with a password).
    pub fixed_access_token: Option<String>,
    /// Scopes reported as granted; `None` reports what was asked.
    pub granted: Option<String>,
    /// Announce PKCE with S256.
    pub pkce: bool,
    /// Offer dynamic client registration.
    pub registration: bool,
    /// Announce that it says who it is when the person comes back.
    pub names_itself: bool,
    /// Read the document at a client's own address: any `https` client ID is known.
    pub client_documents: bool,
    /// The person refuses at the consent screen.
    pub deny: bool,
    /// Read the client in the body only, as LinkedIn: one in the header is not known.
    pub client_in_body: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            email: "ada@example.org".into(),
            expires_in: 3600,
            fixed_access_token: None,
            granted: None,
            pkce: true,
            registration: true,
            names_itself: false,
            client_documents: false,
            deny: false,
            client_in_body: false,
        }
    }
}

struct Code {
    client_id: String,
    redirect_uri: String,
    challenge: String,
    resource: Option<String>,
    scope: String,
}

#[derive(Default)]
struct Shared {
    options: Option<Options>,
    issuer: String,
    resource: Option<String>,
    clients: HashMap<String, Option<String>>,
    codes: HashMap<String, Code>,
    /// Valid access tokens and their resource.
    access: HashMap<String, Option<String>>,
    /// Refresh tokens: (client, resource, scope, still valid).
    refresh: HashMap<String, (String, Option<String>, String, bool)>,
    revoked: Vec<String>,
    log: Vec<String>,
    next: u64,
}

#[derive(Clone)]
pub struct FakeAuth {
    /// The issuer, `http://127.0.0.1:<port>`.
    pub issuer: String,
    shared: Arc<Mutex<Shared>>,
}

impl FakeAuth {
    /// The fake as an administrator-configured app.
    pub fn app(&self) -> App {
        App {
            client_id: CLIENT_ID.into(),
            client_secret: bragnan_core::redact::Secret::new(CLIENT_SECRET.into()),
            auth_url: format!("{}/authorize", self.issuer),
            token_url: format!("{}/token", self.issuer),
            revoke_url: Some(format!("{}/revoke", self.issuer)),
        }
    }

    /// The protected resource (an MCP server URL) this server issues tokens for; its metadata is
    /// served at `<issuer>/.well-known/oauth-protected-resource`.
    pub fn protect(&self, resource: &str) {
        self.shared.lock().unwrap().resource = Some(resource.to_owned());
    }

    /// Where the protected resource metadata is.
    pub fn resource_metadata_url(&self) -> String {
        format!("{}/.well-known/oauth-protected-resource", self.issuer)
    }

    /// Whether `token` is a valid access token (for `resource` when the fake protects one).
    pub fn accepts(&self, token: &str) -> bool {
        let s = self.shared.lock().unwrap();
        s.access
            .get(token)
            .is_some_and(|r| s.resource.is_none() || r == &s.resource)
    }

    /// Tokens revoked at the revocation endpoint.
    pub fn revoked(&self) -> Vec<String> {
        self.shared.lock().unwrap().revoked.clone()
    }

    /// What was asked: `authorize`, `token:authorization_code`, `token:refresh_token`, `register`…
    pub fn log(&self) -> Vec<String> {
        self.shared.lock().unwrap().log.clone()
    }

    /// Forgets every grant, as when the person revokes access at the provider.
    pub fn revoke_everything(&self) {
        let mut s = self.shared.lock().unwrap();
        s.access.clear();
        s.refresh.clear();
    }

    /// Expires every access token now (the next use must refresh).
    pub fn expire_access_tokens(&self) {
        self.shared.lock().unwrap().access.clear();
    }

    pub fn set_options(&self, o: Options) {
        self.shared.lock().unwrap().options = Some(o);
    }

    /// Plays the browser at the consent screen: follows the authorization URL and returns the
    /// query of the redirect back to Bragnan (`code` and `state`, or `error`).
    pub async fn consent(&self, authorization_url: &str) -> HashMap<String, String> {
        let client = reqwest_client();
        let res = client.get(authorization_url).send().await.unwrap();
        assert_eq!(res.status().as_u16(), 303, "authorize answered {}", res.status());
        let location = res.headers()[header::LOCATION.as_str()]
            .to_str()
            .unwrap()
            .to_owned();
        let url = bragnan_net::Url::parse(&location).unwrap();
        url.query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }
}

fn reqwest_client() -> bragnan_net::reqwest::Client {
    bragnan_net::reqwest::Client::builder()
        .redirect(bragnan_net::reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

fn options(s: &Shared) -> Options {
    s.options.clone().unwrap_or_default()
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "error": code }))).into_response()
}

fn id_token(issuer: &str, email: &str) -> String {
    let body = json!({ "iss": issuer, "sub": "fake-subject", "aud": CLIENT_ID, "email": email });
    format!(
        "{}.{}.unsigned",
        URL_SAFE_NO_PAD.encode(br#"{"alg":"none"}"#),
        URL_SAFE_NO_PAD.encode(body.to_string())
    )
}

async fn metadata(State(s): State<Arc<Mutex<Shared>>>) -> Response {
    let s = s.lock().unwrap();
    let o = options(&s);
    let i = &s.issuer;
    let mut m = json!({
        "issuer": i,
        "authorization_endpoint": format!("{i}/authorize"),
        "token_endpoint": format!("{i}/token"),
        "revocation_endpoint": format!("{i}/revoke"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
    });
    if o.pkce {
        m["code_challenge_methods_supported"] = json!(["S256"]);
    }
    if o.registration {
        m["registration_endpoint"] = json!(format!("{i}/register"));
    }
    m["authorization_response_iss_parameter_supported"] = json!(o.names_itself);
    if o.client_documents {
        m["client_id_metadata_document_supported"] = json!(true);
    }
    Json(m).into_response()
}

async fn protected_resource(State(s): State<Arc<Mutex<Shared>>>) -> Response {
    let s = s.lock().unwrap();
    match &s.resource {
        Some(r) => Json(json!({
            "resource": r,
            "authorization_servers": [s.issuer],
            "scopes_supported": ["notes"],
        }))
        .into_response(),
        None => error(StatusCode::NOT_FOUND, "not_found"),
    }
}

async fn register(State(s): State<Arc<Mutex<Shared>>>, Json(body): Json<Value>) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("register".into());
    if !options(&s).registration {
        return error(StatusCode::NOT_FOUND, "not_found");
    }
    assert_eq!(body["token_endpoint_auth_method"], "none");
    assert!(body["redirect_uris"].as_array().is_some_and(|a| a.len() == 1));
    s.next += 1;
    let id = format!("dyn-client-{}", s.next);
    s.clients.insert(id.clone(), None);
    (
        StatusCode::CREATED,
        Json(json!({ "client_id": id, "token_endpoint_auth_method": "none" })),
    )
        .into_response()
}

async fn authorize(
    State(s): State<Arc<Mutex<Shared>>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("authorize".into());
    let o = options(&s);
    let client = q.get("client_id").cloned().unwrap_or_default();
    if o.client_documents && client.starts_with("https://") {
        s.clients.entry(client.clone()).or_insert(None);
    }
    let known = client == CLIENT_ID || s.clients.contains_key(&client);
    let (Some(redirect), Some(state), Some(challenge)) =
        (q.get("redirect_uri"), q.get("state"), q.get("code_challenge"))
    else {
        return error(StatusCode::BAD_REQUEST, "invalid_request");
    };
    if !known || q.get("code_challenge_method").map(String::as_str) != Some("S256") {
        return error(StatusCode::BAD_REQUEST, "invalid_request");
    }
    let mut back = bragnan_net::Url::parse(redirect).unwrap();
    if o.deny {
        back.query_pairs_mut()
            .append_pair("error", "access_denied")
            .append_pair("state", state);
        return Redirect::to(back.as_str()).into_response();
    }
    s.next += 1;
    let code = format!("code-{}", s.next);
    s.codes.insert(
        code.clone(),
        Code {
            client_id: client,
            redirect_uri: redirect.clone(),
            challenge: challenge.clone(),
            resource: q.get("resource").cloned(),
            scope: q.get("scope").cloned().unwrap_or_default(),
        },
    );
    back.query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", state);
    Redirect::to(back.as_str()).into_response()
}

/// The client: from Basic, or from the body (with its secret for the confidential client).
fn client_of(headers: &HeaderMap, f: &HashMap<String, String>, s: &Shared) -> Option<String> {
    if let Some(basic) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Basic "))
    {
        if options(s).client_in_body {
            return None;
        }
        let pair = String::from_utf8(STANDARD.decode(basic).ok()?).ok()?;
        let (id, secret) = pair.split_once(':')?;
        return (id == CLIENT_ID && secret == CLIENT_SECRET).then(|| id.to_owned());
    }
    let id = f.get("client_id")?;
    if id == CLIENT_ID {
        return (f.get("client_secret").map(String::as_str) == Some(CLIENT_SECRET)).then(|| id.clone());
    }
    s.clients.contains_key(id).then(|| id.clone())
}

fn issue(s: &mut Shared, client: String, resource: Option<String>, scope: String) -> Response {
    let o = options(s);
    s.next += 1;
    let access = o
        .fixed_access_token
        .clone()
        .unwrap_or_else(|| format!("at-{}", s.next));
    let refresh = format!("rt-{}", s.next);
    s.access.insert(access.clone(), resource.clone());
    s.refresh
        .insert(refresh.clone(), (client, resource, scope.clone(), true));
    Json(json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": o.expires_in,
        "refresh_token": refresh,
        "scope": o.granted.clone().unwrap_or(scope),
        "id_token": id_token(&s.issuer, &o.email),
    }))
    .into_response()
}

async fn token(
    State(s): State<Arc<Mutex<Shared>>>,
    headers: HeaderMap,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    let mut s = s.lock().unwrap();
    let grant = f.get("grant_type").cloned().unwrap_or_default();
    s.log.push(format!("token:{grant}"));
    let Some(client) = client_of(&headers, &f, &s) else {
        return error(StatusCode::UNAUTHORIZED, "invalid_client");
    };
    match grant.as_str() {
        "authorization_code" => {
            let Some(code) = f.get("code").and_then(|c| s.codes.remove(c)) else {
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            };
            let verifier = f.get("code_verifier").cloned().unwrap_or_default();
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
            if code.client_id != client
                || f.get("redirect_uri") != Some(&code.redirect_uri)
                || challenge != code.challenge
                || f.get("resource") != code.resource.as_ref()
            {
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            }
            issue(&mut s, client, code.resource, code.scope)
        }
        "refresh_token" => {
            let rt = f.get("refresh_token").cloned().unwrap_or_default();
            let Some((owner, resource, scope, valid)) = s.refresh.get(&rt).cloned() else {
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            };
            if !valid || owner != client || f.get("resource") != resource.as_ref() {
                return error(StatusCode::BAD_REQUEST, "invalid_grant");
            }
            // Rotation: the used refresh token stops working.
            s.refresh
                .insert(rt, (owner, resource.clone(), scope.clone(), false));
            issue(&mut s, client, resource, scope)
        }
        _ => error(StatusCode::BAD_REQUEST, "unsupported_grant_type"),
    }
}

async fn revoke(
    State(s): State<Arc<Mutex<Shared>>>,
    headers: HeaderMap,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    let mut s = s.lock().unwrap();
    s.log.push("revoke".into());
    if client_of(&headers, &f, &s).is_none() {
        return error(StatusCode::UNAUTHORIZED, "invalid_client");
    }
    let t = f.get("token").cloned().unwrap_or_default();
    s.access.remove(&t);
    s.refresh.remove(&t);
    s.revoked.push(t);
    StatusCode::OK.into_response()
}

/// Starts the fake on a free loopback port.
pub async fn start(options: Options) -> FakeAuth {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}", listener.local_addr().unwrap());
    let shared = Arc::new(Mutex::new(Shared {
        options: Some(options),
        issuer: issuer.clone(),
        ..Shared::default()
    }));
    let app = Router::new()
        .route("/.well-known/oauth-authorization-server", get(metadata))
        .route("/.well-known/oauth-protected-resource", get(protected_resource))
        .route("/register", post(register))
        .route("/authorize", get(authorize))
        .route("/token", post(token))
        .route("/revoke", post(revoke))
        .with_state(shared.clone());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    FakeAuth { issuer, shared }
}
