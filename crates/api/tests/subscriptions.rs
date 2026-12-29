#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Using a subscription a person already pays for (ADR-0070): a ChatGPT plan through OpenAI's
//! sign-in for open-source apps, and OpenRouter in one click. Both run against a local stand-in
//! of the services (`bragnan_oauth::stand_in`), which checks PKCE, the nonce, the loopback redirect
//! and the dynamic registration as the real services do.

use std::collections::HashMap;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_oauth::stand_in::{self, Options, StandIn};
use bragnan_providers::{ChatEvent, ChatMessage, ChatRequest, Role};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.expect("body").to_bytes();
    (
        parts.status,
        parts.headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn cookie(headers: &HeaderMap, name: &str) -> String {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .find_map(|v| v.to_str().ok()?.split(';').next()?.strip_prefix(name))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn query(pairs: &HashMap<String, String>) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter())
        .finish()
}

fn params(url: &str) -> HashMap<String, String> {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

struct Person {
    app: Router,
    session: String,
    csrf: String,
    scope: Scope,
}

impl Person {
    async fn send(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{uri}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf),
            )
            .header("x-csrf-token", &self.csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let (status, _, v) = call(&self.app, req).await;
        (status, v)
    }

    /// A browser visit with this person's session: where it is sent next.
    async fn visit(&self, uri: &str) -> String {
        let req = Request::get(uri)
            .header(header::COOKIE, format!("bragnan_session={}", self.session))
            .body(Body::empty())
            .unwrap();
        let (status, headers, _) = call(&self.app, req).await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{uri}");
        headers[header::LOCATION].to_str().unwrap().to_owned()
    }

    /// Starts a ChatGPT sign-in: the URL of OpenAI's page.
    async fn start_chatgpt(&self, account: Option<&str>) -> String {
        let (s, v) = self
            .send(
                "POST",
                "/providers/chatgpt/sign-in",
                json!({ "account_id": account }),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["url"].as_str().unwrap().to_owned()
    }

    async fn providers(&self) -> Vec<Value> {
        let (s, list) = self.send("GET", "/providers", Value::Null).await;
        assert_eq!(s, StatusCode::OK);
        list.as_array().unwrap().clone()
    }

    async fn of_kind(&self, kind: &str) -> Vec<Value> {
        self.providers()
            .await
            .into_iter()
            .filter(|p| p["kind"] == kind)
            .collect()
    }
}

/// Plays OpenAI's redirect to `127.0.0.1` (forwarded by the web app to the API), then the hop to
/// the public URL in the browser of `who`: the web app address the person lands on.
async fn come_back(who: &Person, answer: &HashMap<String, String>) -> String {
    let req = Request::get(format!("/api/v1/providers/chatgpt/callback?{}", query(answer)))
        .body(Body::empty())
        .unwrap();
    let (status, headers, _) = call(&who.app, req).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let finish = headers[header::LOCATION].to_str().unwrap().to_owned();
    let path = finish
        .strip_prefix("http://localhost:3000")
        .expect("the hop goes to the public URL");
    assert!(path.starts_with("/api/v1/providers/chatgpt/finish?"), "{finish}");
    who.visit(path).await
}

fn outcome(location: &str) -> &str {
    location
        .split("#models=")
        .nth(1)
        .and_then(|f| f.split('&').next())
        .unwrap_or("none")
}

async fn person(db: &Db, app: &Router, headers: &HeaderMap, email: &str) -> Person {
    let (tenant_id, user_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = $1::citext")
            .bind(email)
            .fetch_one(db.system())
            .await
            .unwrap();
    Person {
        app: app.clone(),
        session: cookie(headers, "bragnan_session="),
        csrf: cookie(headers, "bragnan_csrf="),
        scope: Scope { tenant_id, user_id },
    }
}

struct Instance {
    db: Db,
    state: AppState,
    stand: StandIn,
    ada: Person,
    bob: Person,
}

/// An instance opened at `public_url`, with an administrator, Ada, and a member, Bob, and the
/// subscription services moved to the stand-in.
async fn instance(public_url: &str) -> Instance {
    let stand = stand_in::start(Options::default()).await;
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-subs-{}", Uuid::now_v7()));
    let (public, base) = (public_url.to_owned(), stand.base.clone());
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some(public.clone()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_CHATGPT_ISSUER" | "BRAGNAN_OPENROUTER_URL" => Some(base.clone()),
        "BRAGNAN_CHATGPT_API_URL" => Some(format!("{base}/v1")),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let state = AppState::new(cfg, db.clone(), envelope);
    let app = router(state.clone());
    let public = |uri: &str, body: Value| {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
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
            json!({ "token": token.expose(), "email": "ada@example.test", "password": "correct horse battery staple",
                    "display_name": "Ada", "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let ada = person(&db, &app, &h, "ada@example.test").await;
    let (_, inv) = ada
        .send("POST", "/invitations", json!({ "email": "bob@example.test" }))
        .await;
    let token = inv["link"].as_str().unwrap().split("token=").nth(1).unwrap();
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let bob = person(&db, &app, &h, "bob@example.test").await;
    Instance {
        db,
        state,
        stand,
        ada,
        bob,
    }
}

/// Everything stored about sign-ins, as text.
async fn stored(db: &Db) -> String {
    let mut all = String::new();
    for table in [
        "oauth_connections",
        "oauth_attempts",
        "chatgpt_registrations",
        "model_providers",
        "audit_log",
    ] {
        let rows: Vec<Value> =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT to_jsonb(t) FROM {table} t")))
                .fetch_all(db.system())
                .await
                .unwrap();
        for r in rows {
            all.push_str(&r.to_string());
        }
    }
    all
}

fn field(v: &Value) -> (&str, &str) {
    (
        v["fields"][0]["field"].as_str().unwrap_or_default(),
        v["fields"][0]["code"].as_str().unwrap_or_default(),
    )
}

#[tokio::test]
async fn a_chatgpt_plan_is_signed_in_used_renewed_and_disconnected() {
    let i = instance("http://localhost:3000").await;
    let (ada, stand) = (&i.ada, &i.stand);

    let (s, info) = ada.send("GET", "/providers/subscriptions", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{info}");
    assert!(info["chatgpt"]["unavailable"].is_null(), "{info}");
    assert_eq!(info["chatgpt"]["accounts"], json!([]));
    assert_eq!(info["openrouter"]["back"], "redirect");

    // The first sign-in registers Bragnan dynamically: no client ID or secret of its own.
    let url = ada.start_chatgpt(None).await;
    let asked = params(&url);
    assert!(url.starts_with(&format!("{}/api/accounts/authorize?", stand.base)));
    assert_eq!(asked["client_id"], "dynamic_agent_client");
    assert_eq!(asked["agent_name_hint"], "Bragnan");
    assert!(asked["ext_agent_host_id"].starts_with("urn:uuid:"));
    assert_eq!(asked["redirect_uri"], "http://127.0.0.1:3000/auth/callback");
    assert_eq!(asked["code_challenge_method"], "S256");
    assert_eq!(
        asked["resource"],
        "https://api.openai.com/v1".replace("https://api.openai.com", &stand.base)
    );
    for scope in [
        "openid",
        "offline_access",
        "resource.invoke",
        "chatgpt.tokens.use.direct",
    ] {
        assert!(asked["scope"].split(' ').any(|s| s == scope), "{scope}");
    }
    assert!(!asked.contains_key("prompt"));
    assert!(!url.contains("code_verifier"));

    let answer = stand.consent(&url).await;
    assert!(answer["client_id"].starts_with("oaiapp_"));
    let landed = come_back(ada, &answer).await;
    assert_eq!(
        landed,
        "http://localhost:3000/account/models#models=welcome&provider=chatgpt"
    );
    // The same answer cannot be used twice.
    assert_eq!(outcome(&come_back(ada, &answer).await), "expired");

    let mine = ada.of_kind("chatgpt").await;
    assert_eq!(mine.len(), 1, "{mine:?}");
    let p = &mine[0];
    assert_eq!(p["shared"], false);
    assert_eq!(p["has_key"], false);
    assert_eq!(p["connection"]["account"], "ada@example.org");
    assert_eq!(p["connection"]["status"], "active");
    // Only the models OpenAI lists for pickers.
    assert_eq!(p["default_model"], "gpt-test-sol");
    let id = p["id"].as_str().unwrap().to_owned();
    let names = p["models"].to_string();
    assert!(
        names.contains("gpt-test-mini") && !names.contains("gpt-test-internal"),
        "{names}"
    );

    // Tokens are sealed: none is stored, logged in the audit trail or returned.
    let tokens = stand.tokens();
    assert!(tokens.len() >= 2);
    let db_text = stored(&i.db).await;
    let (_, listed) = ada.send("GET", "/providers", Value::Null).await;
    for t in &tokens {
        assert!(!db_text.contains(t.as_str()), "a token is stored in clear");
        assert!(!listed.to_string().contains(t.as_str()));
    }

    // A chat runs on the plan, with a fresh token per request.
    let chat = |text: &str| ChatRequest {
        model: "gpt-test-sol".into(),
        system: Some("You are Nova.".into()),
        context: None,
        reuse_history: false,
        brief: false,
        thinking: None,
        show_thoughts: false,
        session: None,
        messages: vec![ChatMessage::text(Role::User, text)],
        max_tokens: 256,
        temperature: None,
        tools: vec![],
    };
    let provider = {
        let pid: Uuid = id.parse().unwrap();
        let mut tx = i.db.scoped(ada.scope).await.unwrap();
        let (row, mut cfg) = bragnan_agent::providers::config(&mut tx, &i.state.envelope, ada.scope, pid)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        bragnan_agent::providers::attach_token(
            &mut cfg,
            &row,
            &i.db,
            &i.state.envelope,
            &i.state.oauth,
            ada.scope,
        );
        bragnan_providers::build(cfg, bragnan_core::config::Mode::Test).unwrap()
    };
    let mut stream = provider.chat(chat("Hi")).await.unwrap();
    let mut said = String::new();
    while let Some(e) = std::future::poll_fn(|cx| futures_core::Stream::poll_next(stream.as_mut(), cx)).await
    {
        if let ChatEvent::Delta(t) = e.unwrap() {
            said.push_str(&t);
        }
    }
    assert_eq!(said, "Hello from your plan.");
    let sent = stand.responses().pop().unwrap();
    assert_eq!(sent["store"], false);
    assert_eq!(sent["instructions"], "You are Nova.");

    // The plan's usage limit is said as such, with where to see it.
    let mut stream = provider.chat(chat("limit please")).await.unwrap();
    let mut failure = None;
    while let Some(e) = std::future::poll_fn(|cx| futures_core::Stream::poll_next(stream.as_mut(), cx)).await
    {
        if let Err(e) = e {
            failure = Some(e);
        }
    }
    let failure = failure.expect("the limit is an error");
    assert!(
        failure.message.contains("chatgpt.com/settings/usage"),
        "{}",
        failure.message
    );

    // An hour later the access token has expired: it is renewed with the refresh token.
    stand.expire_access_tokens();
    sqlx::query("UPDATE oauth_connections SET access_expires_at = now() - interval '1 minute'")
        .execute(i.db.system())
        .await
        .unwrap();
    let (s, v) = ada
        .send("POST", &format!("/providers/{id}/models"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(
        stand.log().iter().any(|l| l == "token:refresh_token"),
        "{:?}",
        stand.log()
    );
    let mut stream = provider.chat(chat("Hi again")).await.unwrap();
    while let Some(e) = std::future::poll_fn(|cx| futures_core::Stream::poll_next(stream.as_mut(), cx)).await
    {
        e.unwrap();
    }

    // Signing in again reuses the issued client and asks for the same account.
    let (_, info) = ada.send("GET", "/providers/subscriptions", Value::Null).await;
    let account = info["chatgpt"]["accounts"][0].clone();
    assert_eq!(account["email"], "ada@example.org");
    assert_eq!(account["connected"], true);
    let url = ada.start_chatgpt(account["id"].as_str()).await;
    let asked = params(&url);
    assert_eq!(asked["client_id"], answer["client_id"]);
    assert_eq!(asked["login_hint"], "ada@example.org");
    assert!(!asked.contains_key("agent_name_hint"));
    let again = stand.consent(&url).await;
    assert_eq!(outcome(&come_back(ada, &again).await), "connected");
    assert_eq!(ada.of_kind("chatgpt").await.len(), 1);

    // Disconnecting revokes the refresh token at OpenAI; the account stays for the next sign-in.
    let (s, _) = ada.send("DELETE", &format!("/providers/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(stand.revoked().len(), 1, "{:?}", stand.log());
    assert!(ada.of_kind("chatgpt").await.is_empty());
    let (_, info) = ada.send("GET", "/providers/subscriptions", Value::Null).await;
    assert_eq!(info["chatgpt"]["accounts"][0]["connected"], false);
}

#[tokio::test]
async fn a_chatgpt_sign_in_is_finished_only_by_who_started_it() {
    let i = instance("http://localhost:3000").await;
    let (ada, bob, stand) = (&i.ada, &i.bob, &i.stand);

    let answer = stand.consent(&ada.start_chatgpt(None).await).await;
    // Bob, given Ada's answer, finds no sign-in of his.
    assert_eq!(outcome(&come_back(bob, &answer).await), "expired");
    assert!(bob.of_kind("chatgpt").await.is_empty());
    // A state nobody started.
    let mut forged = answer.clone();
    forged.insert("state".into(), "not-a-state".into());
    assert_eq!(outcome(&come_back(ada, &forged).await), "expired");
    // Without a session, the person signs in first.
    let req = Request::get(format!("/api/v1/providers/chatgpt/finish?{}", query(&answer)))
        .body(Body::empty())
        .unwrap();
    let (s, h, _) = call(&ada.app, req).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "http://localhost:3000/login");
    // Ada's own answer still works.
    assert_eq!(outcome(&come_back(ada, &answer).await), "welcome");
    assert!(bob.of_kind("chatgpt").await.is_empty());
}

#[tokio::test]
async fn a_chatgpt_code_works_only_with_its_own_verifier() {
    let i = instance("http://localhost:3000").await;
    let (ada, stand) = (&i.ada, &i.stand);
    let first = stand.consent(&ada.start_chatgpt(None).await).await;
    let second = stand.consent(&ada.start_chatgpt(None).await).await;
    // The first attempt's state with the second one's code: the verifier does not match.
    let mut swapped = first.clone();
    swapped.insert("code".into(), second["code"].clone());
    swapped.insert("client_id".into(), second["client_id"].clone());
    let landed = come_back(ada, &swapped).await;
    assert_eq!(outcome(&landed), "refused", "{landed}");
    assert!(
        stand.log().iter().any(|l| l.contains("pkce")),
        "{:?}",
        stand.log()
    );
    assert!(ada.of_kind("chatgpt").await.is_empty());
}

#[tokio::test]
async fn refused_and_wrong_chatgpt_answers_make_no_provider() {
    let i = instance("http://localhost:3000").await;
    let (ada, stand) = (&i.ada, &i.stand);
    let try_with = |o: Options| async move {
        stand.set_options(o);
        let answer = stand.consent(&ada.start_chatgpt(None).await).await;
        outcome(&come_back(ada, &answer).await).to_owned()
    };
    let base = Options::default();
    assert_eq!(
        try_with(Options {
            deny: true,
            ..base.clone()
        })
        .await,
        "denied"
    );
    assert_eq!(
        try_with(Options {
            wrong_nonce: true,
            ..base.clone()
        })
        .await,
        "invalid_response"
    );
    assert_eq!(
        try_with(Options {
            omit_client_id: true,
            ..base.clone()
        })
        .await,
        "invalid_response"
    );
    assert!(ada.of_kind("chatgpt").await.is_empty());

    // Signed in, but the plan was not allowed: nothing to use, and the next try asks again.
    assert_eq!(
        try_with(Options {
            plan: false,
            ..base.clone()
        })
        .await,
        "plan_off"
    );
    assert!(ada.of_kind("chatgpt").await.is_empty());
    let (_, info) = ada.send("GET", "/providers/subscriptions", Value::Null).await;
    let account = info["chatgpt"]["accounts"][0]["id"].as_str().unwrap().to_owned();
    stand.set_options(base.clone());
    let url = ada.start_chatgpt(Some(&account)).await;
    assert_eq!(params(&url)["prompt"], "consent");

    // Another ChatGPT account behind a saved one is refused.
    stand.set_options(Options {
        subject: "user-someone-else".into(),
        email: "else@example.org".into(),
        ..base.clone()
    });
    let answer = stand.consent(&url).await;
    assert_eq!(outcome(&come_back(ada, &answer).await), "account_mismatch");
    // So is an answer for another client than the saved one.
    stand.set_options(base);
    let mut answer = stand.consent(&ada.start_chatgpt(Some(&account)).await).await;
    answer.insert("client_id".into(), "oaiapp_someone_else".into());
    assert_eq!(outcome(&come_back(ada, &answer).await), "account_mismatch");
    assert!(ada.of_kind("chatgpt").await.is_empty());
}

#[tokio::test]
async fn chatgpt_needs_bragnan_opened_on_its_own_computer_and_is_never_a_plain_provider() {
    let i = instance("https://bragnan.example.org").await;
    let ada = &i.ada;
    let (_, info) = ada.send("GET", "/providers/subscriptions", Value::Null).await;
    assert_eq!(info["chatgpt"]["unavailable"], "loopback_only");
    let (_, catalog) = ada.send("GET", "/providers/catalog", Value::Null).await;
    let entry = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "chatgpt")
        .cloned()
        .unwrap();
    assert_eq!(entry["sign_in"], "chatgpt");
    assert_eq!(entry["unavailable"], "loopback_only");
    let (s, v) = ada.send("POST", "/providers/chatgpt/sign-in", json!({})).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(field(&v), ("provider", "loopback_only"));
    // A key cannot stand in for the sign-in.
    let (s, v) = ada
        .send(
            "POST",
            "/providers",
            json!({ "kind": "chatgpt", "api_key": "sk-0123456789abcdef" }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(field(&v), ("kind", "sign_in_required"));
}

#[tokio::test]
async fn a_chatgpt_plan_stays_personal() {
    let i = instance("http://localhost:3000").await;
    let (ada, stand) = (&i.ada, &i.stand);
    let answer = stand.consent(&ada.start_chatgpt(None).await).await;
    assert_eq!(outcome(&come_back(ada, &answer).await), "welcome");
    let id = ada.of_kind("chatgpt").await[0]["id"].as_str().unwrap().to_owned();
    let (s, v) = ada
        .send("PATCH", &format!("/providers/{id}"), json!({ "shared": true }))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(field(&v), ("shared", "personal_only"));
    let (s, v) = ada
        .send(
            "PATCH",
            &format!("/providers/{id}"),
            json!({ "api_key": "sk-0123456789abcdef" }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(field(&v), ("api_key", "not_allowed"));
}

#[tokio::test]
async fn openrouter_connects_in_one_click_and_the_key_is_sealed() {
    let i = instance("http://localhost:3000").await;
    let (ada, bob, stand) = (&i.ada, &i.bob, &i.stand);
    let (s, v) = ada.send("POST", "/providers/openrouter/connect", json!({})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["back"], "redirect");
    assert!(
        v["state"].is_null(),
        "the state stays out of the browser's hands: {v}"
    );
    let url = v["url"].as_str().unwrap();
    let asked = params(url);
    assert!(url.starts_with(&format!("{}/auth?", stand.base)));
    assert_eq!(
        asked["callback_url"],
        "http://localhost:3000/api/v1/providers/openrouter/callback"
    );
    assert_eq!(asked["code_challenge_method"], "S256");
    assert_eq!(asked["key_label"], "Bragnan");
    assert!(asked.contains_key("state"));

    let answer = stand.consent(url).await;
    let uri = format!("/api/v1/providers/openrouter/callback?{}", query(&answer));
    // Bob cannot finish Ada's connection.
    assert_eq!(outcome(&bob.visit(&uri).await), "expired");
    assert_eq!(
        ada.visit(&uri).await,
        "http://localhost:3000/account/models#models=connected&provider=openrouter"
    );
    assert_eq!(outcome(&ada.visit(&uri).await), "expired");

    let mine = ada.of_kind("openrouter").await;
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0]["has_key"], true);
    assert_eq!(mine[0]["default_model"], "openrouter/test-model");
    let key = stand.openrouter_keys().pop().unwrap();
    assert!(!stored(&i.db).await.contains(&key));
    assert!(bob.of_kind("openrouter").await.is_empty());

    // Members cannot share what they connect.
    let (s, _) = bob
        .send("POST", "/providers/openrouter/connect", json!({ "shared": true }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn openrouter_on_a_local_network_address_takes_the_code_it_shows() {
    let i = instance("http://192.168.1.20:3000").await;
    let (ada, stand) = (&i.ada, &i.stand);
    let (_, info) = ada.send("GET", "/providers/subscriptions", Value::Null).await;
    assert_eq!(info["openrouter"]["back"], "paste");
    assert_eq!(info["chatgpt"]["unavailable"], "loopback_only");

    let (s, v) = ada
        .send(
            "POST",
            "/providers/openrouter/connect",
            json!({ "label": "Home" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["back"], "paste");
    let url = v["url"].as_str().unwrap();
    assert!(!params(url).contains_key("callback_url"));
    let state = v["state"].as_str().unwrap();

    let (s, e) = ada
        .send(
            "POST",
            "/providers/openrouter/finish",
            json!({ "state": state, "code": "wrong-code" }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    assert_eq!(field(&e).0, "code");

    // A wrong code used the attempt up: start again.
    let (_, v) = ada
        .send(
            "POST",
            "/providers/openrouter/connect",
            json!({ "label": "Home" }),
        )
        .await;
    let state = v["state"].as_str().unwrap();
    let code = stand.openrouter_code(v["url"].as_str().unwrap()).await;
    let (s, p) = ada
        .send(
            "POST",
            "/providers/openrouter/finish",
            json!({ "state": state, "code": code }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    assert_eq!(p["label"], "Home");
    assert_eq!(p["kind"], "openrouter");
    let (s, e) = ada
        .send(
            "POST",
            "/providers/openrouter/finish",
            json!({ "state": state, "code": code }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(field(&e), ("code", "expired"));
}
