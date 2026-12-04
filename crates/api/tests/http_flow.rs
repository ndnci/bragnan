#![allow(clippy::unwrap_used, clippy::expect_used)]
//! HTTP-level tests of the API router against a real PostgreSQL database.

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn app() -> (Router, bragnan_db::Db) {
    let db = fresh_db().await;
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(bragnan_vault::Keyring::from_key(
        1, [8u8; 32],
    )));
    (router(AppState::new(cfg, db.clone(), envelope)), db)
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, http::HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, headers, body)
}

fn json_req(method: &str, uri: &str, body: Value) -> http::request::Builder {
    let _ = body;
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
}

fn cookies(headers: &http::HeaderMap) -> (String, String) {
    let mut session = String::new();
    let mut csrf = String::new();
    for v in headers.get_all(header::SET_COOKIE) {
        let s = v.to_str().expect("cookie");
        let pair = s.split(';').next().expect("pair");
        if let Some(v) = pair.strip_prefix("bragnan_session=") {
            session = v.to_owned();
            assert!(s.contains("HttpOnly"), "session cookie must be HttpOnly");
            assert!(s.contains("SameSite=Lax"));
        }
        if let Some(v) = pair.strip_prefix("bragnan_csrf=") {
            csrf = v.to_owned();
        }
    }
    (session, csrf)
}

#[tokio::test]
async fn full_web_and_mobile_flow() {
    let (app, db) = app().await;

    let (s, h, b) = call(
        &app,
        Request::get("/api/v1/setup/status").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["initialized"], false);
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["cache-control"], "no-store");
    assert!(h.contains_key("x-request-id"));

    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .expect("token")
    else {
        panic!("token expected");
    };
    let body = json!({
        "token": token.expose(), "email": "ada@example.test", "password": "correct horse battery staple",
        "display_name": "Ada", "agent_name": "Nova", "locale": "de", "timezone": "Europe/Berlin"
    });
    let (s, h, b) = call(
        &app,
        json_req("POST", "/api/v1/setup/bootstrap", body.clone())
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert_eq!(b["agent"]["name"], "Nova");
    assert_eq!(b["user"]["locale"], "de");
    let (session, csrf) = cookies(&h);
    assert!(session.starts_with("bgs_") && !csrf.is_empty());
    let cookie = format!("bragnan_session={session}; bragnan_csrf={csrf}");

    // Replay of the bootstrap token fails.
    let (s, _, b) = call(
        &app,
        json_req("POST", "/api/v1/setup/bootstrap", body.clone())
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(b["code"], "unauthenticated");

    let (s, _, b) = call(
        &app,
        Request::get("/api/v1/me")
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["user"]["email"], "ada@example.test");
    assert_eq!(b["workspaces"][0]["kind"], "personal");

    // Unsafe method with cookie auth but without CSRF header is rejected.
    let patch = json!({"agent_name": "Orion"});
    let (s, _, b) = call(
        &app,
        json_req("PATCH", "/api/v1/me", patch.clone())
            .header(header::COOKIE, &cookie)
            .body(Body::from(patch.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(b["code"], "forbidden");

    let (s, _, b) = call(
        &app,
        json_req("PATCH", "/api/v1/me", patch.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(patch.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["agent"]["name"], "Orion");

    // Validation errors are structured.
    let bad = json!({"locale": "pt"});
    let (s, h, b) = call(
        &app,
        json_req("PATCH", "/api/v1/me", bad.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(bad.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(h[header::CONTENT_TYPE], "application/problem+json");
    assert_eq!(b["fields"][0]["field"], "locale");

    // Mobile login returns a bearer token.
    let login =
        json!({"email": "ADA@example.test", "password": "correct horse battery staple", "client": "mobile"});
    let (s, _, b) = call(
        &app,
        json_req("POST", "/api/v1/auth/login", login.clone())
            .body(Body::from(login.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let bearer = b["token"].as_str().expect("token").to_owned();
    let (s, _, b) = call(
        &app,
        Request::get("/api/v1/auth/sessions")
            .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b.as_array().map(Vec::len), Some(2));

    // Logout (web) invalidates the cookie session only.
    let (s, _, _) = call(
        &app,
        Request::post("/api/v1/auth/logout")
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(
        &app,
        Request::get("/api/v1/me")
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = call(
        &app,
        Request::get("/api/v1/me")
            .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn wrong_password_is_rate_limited() {
    let (app, _db) = app().await;
    let login = json!({"email": "nobody@example.test", "password": "whatever whatever"});
    let mut statuses = Vec::new();
    for _ in 0..12 {
        let (s, _, _) = call(
            &app,
            json_req("POST", "/api/v1/auth/login", login.clone())
                .body(Body::from(login.to_string()))
                .unwrap(),
        )
        .await;
        statuses.push(s);
    }
    assert!(statuses[..10].iter().all(|s| *s == StatusCode::UNAUTHORIZED));
    assert_eq!(statuses[11], StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn health_and_openapi() {
    let (app, _db) = app().await;
    let (s, _, b) = call(&app, Request::get("/readyz").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["database"], "ok");
    let (s, _, b) = call(
        &app,
        Request::get("/api/openapi.json").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(b["paths"]["/api/v1/me"]["get"].is_object());
    assert!(b["paths"]["/api/v1/setup/bootstrap"]["post"].is_object());
    let (s, _, b) = call(&app, Request::get("/api/v1/me").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(b["code"], "unauthenticated");
}

/// Bootstraps an instance and returns (cookie header, csrf token).
async fn signed_in(app: &Router, db: &bragnan_db::Db) -> (String, String) {
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let body = json!({
        "token": token.expose(), "email": "ada@example.test", "password": "correct horse battery staple",
        "display_name": "Ada", "agent_name": "Nova", "locale": "en", "timezone": "UTC"
    });
    let (s, h, _) = call(
        app,
        json_req("POST", "/api/v1/setup/bootstrap", body.clone())
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (session, csrf) = cookies(&h);
    (format!("bragnan_session={session}; bragnan_csrf={csrf}"), csrf)
}

#[tokio::test]
async fn runs_conversations_and_event_stream() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;

    let body = json!({ "text": "Summarize my week" });
    let (s, _, created) = call(
        &app,
        json_req("POST", "/api/v1/runs", body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    assert_eq!(created["run"]["status"], "queued");
    assert_eq!(created["message"]["role"], "user");
    let run_id = created["run"]["id"].as_str().unwrap().to_string();
    let conv_id = created["run"]["conversation_id"].as_str().unwrap().to_string();

    // Empty text is a validation problem.
    let empty = json!({ "text": "  " });
    let (s, _, b) = call(
        &app,
        json_req("POST", "/api/v1/runs", empty.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(empty.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(b["fields"][0]["field"], "text");

    let get = |uri: String| {
        Request::get(uri)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    };
    let (_, _, convs) = call(&app, get("/api/v1/conversations".into())).await;
    assert_eq!(convs[0]["title"], "Summarize my week");
    let (_, _, msgs) = call(&app, get(format!("/api/v1/conversations/{conv_id}/messages"))).await;
    assert_eq!(msgs.as_array().unwrap().len(), 1);
    let (_, _, list) = call(&app, get("/api/v1/runs".into())).await;
    assert_eq!(list[0]["id"], run_id.as_str());

    // Cancel the queued run (no worker in this test): the stream then replays and terminates.
    let (s, _, cancelled) = call(
        &app,
        Request::post(format!("/api/v1/runs/{run_id}/cancel"))
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(cancelled["status"], "cancelled");

    let res = app
        .clone()
        .oneshot(get(format!("/api/v1/runs/{run_id}/events/stream")))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        res.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let text = tokio::time::timeout(std::time::Duration::from_secs(10), res.into_body().collect())
        .await
        .expect("stream ends after the terminal event")
        .unwrap()
        .to_bytes();
    let text = String::from_utf8(text.to_vec()).unwrap();
    assert!(text.contains("id: 1\n") && text.contains("id: 2\n"), "{text}");
    assert!(
        text.contains("event: run.status") && text.contains("\"cancelled\""),
        "{text}"
    );

    // Resume after seq 1 with Last-Event-ID only returns later events.
    let res = app
        .clone()
        .oneshot(
            Request::get(format!("/api/v1/runs/{run_id}/events/stream"))
                .header(header::COOKIE, &cookie)
                .header("last-event-id", "1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let text = String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    assert!(!text.contains("id: 1\n") && text.contains("id: 2\n"), "{text}");

    // JSON page of events and unknown runs.
    let (_, _, page) = call(&app, get(format!("/api/v1/runs/{run_id}/events?after=0"))).await;
    assert_eq!(page.as_array().unwrap().len(), 2);
    let (s, _, _) = call(
        &app,
        get(format!("/api/v1/runs/{}/events/stream", uuid::Uuid::new_v4())),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn provider_settings_never_return_keys() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };

    let (s, _, cat) = call(
        &app,
        Request::get("/api/v1/providers/catalog")
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let kinds: Vec<&str> = cat
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kind"].as_str().unwrap())
        .collect();
    assert!(
        kinds.contains(&"anthropic") && kinds.contains(&"ollama") && kinds.contains(&"fake"),
        "test mode lists the offline model"
    );

    // The bootstrap user is the instance administrator: shared providers allowed.
    let (s, _, created) = call(
        &app,
        send(
            "POST",
            "/api/v1/providers",
            json!({ "kind": "openai", "api_key": "sk-test-0123456789SECRET", "shared": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    let text = created.to_string();
    assert!(!text.contains("SECRET") && created["key_hint"] == "CRET" && created["has_key"] == true);
    assert_eq!(
        (
            created["shared"].as_bool(),
            created["is_default"].as_bool(),
            created["editable"].as_bool()
        ),
        (Some(true), Some(true), Some(true))
    );
    let id = created["id"].as_str().unwrap().to_string();

    let (s, _, b) = call(
        &app,
        send("POST", "/api/v1/providers", json!({ "kind": "anthropic" })),
    )
    .await;
    assert_eq!(
        (s, b["fields"][0]["field"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("api_key"))
    );

    let (s, _, fake) = call(
        &app,
        send(
            "POST",
            "/api/v1/providers",
            json!({ "kind": "fake", "label": "Offline" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let fake_id = fake["id"].as_str().unwrap().to_string();
    let (s, _, models) = call(
        &app,
        send("POST", &format!("/api/v1/providers/{fake_id}/models"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{models}");
    assert_eq!(models[0]["id"], "bragnan-offline-echo");

    let (s, _, up) = call(
        &app,
        send(
            "PATCH",
            &format!("/api/v1/providers/{fake_id}"),
            json!({ "default_model": "bragnan-offline-echo", "is_default": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{up}");
    assert_eq!(
        (up["is_default"].as_bool(), up["default_model"].as_str()),
        (Some(true), Some("bragnan-offline-echo"))
    );

    let (_, _, list) = call(
        &app,
        Request::get("/api/v1/providers")
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(!list.to_string().contains("SECRET"));
    let defaults: Vec<&Value> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["is_default"] == true)
        .collect();
    // One default per scope: the shared one and the user's personal one.
    assert_eq!(defaults.len(), 2);
    let personal: Vec<&&Value> = defaults.iter().filter(|p| p["shared"] == false).collect();
    assert_eq!(personal.len(), 1);
    assert_eq!(personal[0]["id"], fake_id.as_str());

    let (s, _, _) = call(
        &app,
        send("DELETE", &format!("/api/v1/providers/{id}"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(
        &app,
        send("DELETE", &format!("/api/v1/providers/{id}"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
