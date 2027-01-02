#![recursion_limit = "256"]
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
    let storage = std::env::temp_dir().join(format!("bragnan-api-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(bragnan_vault::Keyring::from_key(
        1, [8u8; 32],
    )));
    let mut state = AppState::new(cfg, db.clone(), envelope);
    state.model_stand_in = Some(bragnan_providers::testing::serve().await);
    (router(state), db)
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
    assert_eq!(h["cache-control"], "no-store, no-transform");
    assert!(h.contains_key("x-request-id"));

    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .expect("token")
    else {
        panic!("token expected");
    };
    let body = json!({
        "token": token.expose(), "email": "ada@example.test", "password": "correct horse battery staple",
        "display_name": "Ada", "locale": "de", "timezone": "Europe/Berlin"
    });
    let (s, h, b) = call(
        &app,
        json_req("POST", "/api/v1/setup/bootstrap", body.clone())
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert!(b["agent"]["id"].is_string() && b["agent"].get("name").is_none());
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
    let patch = json!({"theme": "dark"});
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
    assert_eq!(b["user"]["theme"], "dark");
    assert_eq!(
        b["user"]["preferences"],
        json!({ "steps_open": false, "cards_open": true, "cards_hours": 0, "cards_private": true, "hologram": true, "right_click": true, "layout": "instance", "layout_phone": "same", "first_page": "", "accent": "instance", "sphere": "layout", "learning": "instance", "topics": "instance", "corrections": true, "corrections_topics": true, "corrections_files": true, "corrections_tasks": true, "corrections_approvals": true, "corrections_notifications": true, "corrections_drafts": true, "corrections_limits": true, "go_on_alone": 0, "tasks_alone": true, "urgent": "all", "together": true, "helpers_talk": true, "memory_tidy": "propose", "memory_tidy_every": "day", "memory_reread": "apply", "memory_daily": 0, "automation_care": true, "tested_code": true, "sort_files": true, "second_opinion": "free", "advice": true, "usual_thinking": "auto", "usual_research": false, "usual_check": false, "usual_accept_all": false, "usual_fast": false, "usual_budget_micros": 0, "usual_minutes": 0, "hide_personal": false, "hidden_features": ["home"], "hidden_words": [], "health_online": false, "header": [], "timezone_guessed": false, "timezone_kept": "" })
    );

    // The two names, and the whole one from a client that does not know them (ADR-0120).
    for (patch, whole, first, last) in [
        (
            json!({ "last_name": "Lovelace" }),
            "Ada Lovelace",
            "Ada",
            "Lovelace",
        ),
        (
            json!({ "first_name": "Ada Augusta" }),
            "Ada Augusta Lovelace",
            "Ada Augusta",
            "Lovelace",
        ),
        (
            json!({ "theme": "dark" }),
            "Ada Augusta Lovelace",
            "Ada Augusta",
            "Lovelace",
        ),
        (
            json!({ "display_name": "Grace van Hopper" }),
            "Grace van Hopper",
            "Grace",
            "van Hopper",
        ),
        (json!({ "first_name": "Ada", "last_name": "" }), "Ada", "Ada", ""),
    ] {
        let (s, _, b) = call(
            &app,
            json_req("PATCH", "/api/v1/me", patch.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::from(patch.to_string()))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{patch}");
        let u = &b["user"];
        assert_eq!(
            (&u["display_name"], &u["first_name"], &u["last_name"]),
            (&json!(whole), &json!(first), &json!(last))
        );
    }
    let nameless = json!({ "first_name": " " });
    let (s, _, b) = call(
        &app,
        json_req("PATCH", "/api/v1/me", nameless.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(nameless.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.to_string().contains("first_name"), "{b}");

    // How answers are shown is kept with the account, and other changes leave it alone.
    for (patch, open) in [
        (json!({ "preferences": { "steps_open": true } }), true),
        (json!({ "theme": "light" }), true),
        (json!({ "preferences": {} }), true),
        (json!({ "preferences": { "steps_open": false } }), false),
    ] {
        let (s, _, b) = call(
            &app,
            json_req("PATCH", "/api/v1/me", patch.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::from(patch.to_string()))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{patch}");
        assert_eq!(b["user"]["preferences"]["steps_open"], open, "{patch}");
    }

    // The shortcuts of the bar at the top are rows of the avatar's menu.
    for (items, status) in [
        (json!(["files", "theme"]), StatusCode::OK),
        (json!(["somewhere"]), StatusCode::UNPROCESSABLE_ENTITY),
        (json!([]), StatusCode::OK),
    ] {
        let patch = json!({ "preferences": { "header": items } });
        let (s, _, b) = call(
            &app,
            json_req("PATCH", "/api/v1/me", patch.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::from(patch.to_string()))
                .unwrap(),
        )
        .await;
        assert_eq!(s, status, "{b}");
        if status == StatusCode::OK {
            assert_eq!(b["user"]["preferences"]["header"], items);
        }
    }

    // How long a card stays is one of the durations offered.
    for (hours, status) in [(72, StatusCode::OK), (5, StatusCode::UNPROCESSABLE_ENTITY)] {
        let patch = json!({ "preferences": { "cards_hours": hours, "cards_open": false } });
        let (s, _, b) = call(
            &app,
            json_req("PATCH", "/api/v1/me", patch.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::from(patch.to_string()))
                .unwrap(),
        )
        .await;
        assert_eq!(s, status, "{b}");
        if status == StatusCode::OK {
            assert_eq!(
                b["user"]["preferences"],
                json!({ "steps_open": false, "cards_open": false, "cards_hours": 72, "cards_private": true, "hologram": true, "right_click": true, "layout": "instance", "layout_phone": "same", "first_page": "", "accent": "instance", "sphere": "layout", "learning": "instance", "topics": "instance", "corrections": true, "corrections_topics": true, "corrections_files": true, "corrections_tasks": true, "corrections_approvals": true, "corrections_notifications": true, "corrections_drafts": true, "corrections_limits": true, "go_on_alone": 0, "tasks_alone": true, "urgent": "all", "together": true, "helpers_talk": true, "memory_tidy": "propose", "memory_tidy_every": "day", "memory_reread": "apply", "memory_daily": 0, "automation_care": true, "tested_code": true, "sort_files": true, "second_opinion": "free", "advice": true, "usual_thinking": "auto", "usual_research": false, "usual_check": false, "usual_accept_all": false, "usual_fast": false, "usual_budget_micros": 0, "usual_minutes": 0, "hide_personal": false, "hidden_features": ["home"], "hidden_words": [], "health_online": false, "header": [], "timezone_guessed": false, "timezone_kept": "" })
            );
        } else {
            assert_eq!(b["fields"][0]["field"], "cards_hours", "{b}");
        }
    }

    // Validation errors are structured.
    let bad = json!({"locale": "xx"});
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
    let first_bearer = b["token"].as_str().expect("token").to_owned();
    let refresh = b["refresh_token"].as_str().expect("refresh token").to_owned();
    // The short access token is swapped with the single-use refresh token.
    let body = json!({ "refresh_token": refresh });
    let (s, _, b) = call(
        &app,
        json_req("POST", "/api/v1/auth/refresh", body.clone())
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let bearer = b["token"].as_str().expect("token").to_owned();
    assert_ne!(bearer, first_bearer);
    assert!(b["refresh_token"].as_str().unwrap().starts_with("bgr_"));
    let (s, _, _) = call(
        &app,
        Request::get("/api/v1/auth/sessions")
            .header(header::AUTHORIZATION, format!("Bearer {first_bearer}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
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
        "display_name": "Ada", "locale": "en", "timezone": "UTC"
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

/// Reads a stream of events until it says `until`.
async fn read_until(body: &mut Body, until: &str) -> String {
    let mut seen = String::new();
    while !seen.contains(until) {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(10), body.frame())
            .await
            .unwrap_or_else(|_| panic!("{until} never came: {seen}"))
            .unwrap_or_else(|| panic!("the stream ended before {until}: {seen}"))
            .unwrap();
        if let Some(data) = frame.data_ref() {
            seen.push_str(&String::from_utf8_lossy(data));
        }
    }
    seen
}

/// Somebody who opens a request in the middle of its answer, or comes back to it, gets what was written
/// so far, then each piece once.
#[tokio::test]
async fn the_answer_being_written_is_there_for_who_comes_back() {
    use bragnan_agent::events;
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let body = json!({ "text": "Summarize my week" });
    let (_, _, created) = call(
        &app,
        json_req("POST", "/api/v1/runs", body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    let run_id = created["run"]["id"].as_str().unwrap().to_string();
    let id: uuid::Uuid = run_id.parse().unwrap();
    let open = || async {
        let req = Request::get(format!("/api/v1/runs/{run_id}/events/stream"))
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap().into_body()
    };
    for piece in ["Your café 🌍", " was"] {
        events::publish_delta(db.system(), id, piece).await.unwrap();
    }
    let mut first = open().await;
    let seen = read_until(&mut first, "whole").await;
    assert!(
        seen.contains(r#""text":"Your café 🌍 was""#) && seen.contains(r#""whole":true"#),
        "{seen}"
    );
    events::publish_delta(db.system(), id, " calm.").await.unwrap();
    let seen = read_until(&mut first, "calm").await;
    assert!(!seen.contains("whole") && !seen.contains("café"), "{seen}");
    // Another page, later.
    let seen = read_until(&mut open().await, "whole").await;
    assert!(seen.contains("Your café 🌍 was calm."), "{seen}");

    // Nothing is kept once it ended.
    let (s, _, _) = call(
        &app,
        Request::post(format!("/api/v1/runs/{run_id}/cancel"))
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    read_until(&mut first, "cancelled").await;
    let kept: i64 = bragnan_db::sqlx::query_scalar("SELECT count(*) FROM run_writing")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(kept, 0);
}

/// A request with more events than one reading holds is given whole at once: what remains was waited for as if it
/// had not happened yet, and a request that was over seemed to be at work again.
#[tokio::test]
async fn a_long_request_is_given_whole_at_once() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let body = json!({ "text": "Summarize my week" });
    let (_, _, created) = call(
        &app,
        json_req("POST", "/api/v1/runs", body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    let run_id = created["run"]["id"].as_str().unwrap().to_string();
    let id: uuid::Uuid = run_id.parse().unwrap();
    bragnan_db::sqlx::query(
        "WITH added AS (
           INSERT INTO run_events (run_id, seq, tenant_id, type, payload)
           SELECT r.id, r.last_seq + n, r.tenant_id, 'usage', '{}' FROM runs r, generate_series(1, 1200) n
            WHERE r.id = $1)
         UPDATE runs SET last_seq = last_seq + 1200 WHERE id = $1",
    )
    .bind(id)
    .execute(db.system())
    .await
    .unwrap();
    let req = Request::get(format!("/api/v1/runs/{run_id}/events/stream"))
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let mut open = app.clone().oneshot(req).await.unwrap().into_body();
    let read = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        read_until(&mut open, r#"{"read":true}"#),
    )
    .await
    .expect("nothing is waited for before the end of what happened");
    assert!(
        read.starts_with("event: past\ndata: {\"read\":false}"),
        "{}",
        &read[..80]
    );
    assert_eq!(read.matches("event: usage").count(), 1200);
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
    assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store, no-transform");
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

    // Opened by its address: what was asked, to show it and to ask again.
    let (_, _, run) = call(&app, get(format!("/api/v1/runs/{run_id}"))).await;
    assert_eq!(run["question"], created["message"]["content"]);
    assert_eq!(run["attachments"], json!([]));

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
async fn recent_requests_and_moving_an_exchange_to_another_topic() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: String, body: Value| {
        json_req(method, &uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let get = |uri: String| {
        Request::get(uri)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    };
    let mut ids = Vec::new();
    for text in ["Plan the garden at 50%_off", "Book flights to Rome"] {
        let (s, _, created) = call(&app, send("POST", "/api/v1/runs".into(), json!({ "text": text }))).await;
        assert_eq!(s, StatusCode::CREATED, "{created}");
        ids.push(created["run"]["id"].as_str().unwrap().to_owned());
    }

    // Newest first; the search matches words literally (no wildcards).
    let (s, _, recent) = call(&app, get("/api/v1/runs/recent".into())).await;
    assert_eq!(s, StatusCode::OK);
    let questions: Vec<&str> = recent
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["question"].as_str().unwrap())
        .collect();
    assert_eq!(
        questions,
        vec!["Book flights to Rome", "Plan the garden at 50%_off"]
    );
    let (_, _, found) = call(&app, get("/api/v1/runs/recent?q=50%25_off".into())).await;
    assert_eq!(found.as_array().unwrap().len(), 1);
    let (_, _, none) = call(&app, get("/api/v1/runs/recent?q=%25".into())).await;
    assert_eq!(
        none.as_array().unwrap().len(),
        1,
        "only the request with a % sign"
    );
    let (_, _, none) = call(&app, get("/api/v1/runs/recent?q=gard_n".into())).await;
    assert_eq!(none.as_array().unwrap().len(), 0);

    // The second request goes to a new topic, the first one joins it.
    let (s, _, moved) = call(
        &app,
        send(
            "POST",
            format!("/api/v1/runs/{}/topic", ids[1]),
            json!({ "title": "Travel" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{moved}");
    assert_eq!(
        (moved["title"].as_str(), moved["created"].as_bool()),
        (Some("Travel"), Some(true))
    );
    let travel = moved["context_id"].as_str().unwrap().to_owned();
    let (s, _, moved) = call(
        &app,
        send(
            "POST",
            format!("/api/v1/runs/{}/topic", ids[0]),
            json!({ "context_id": travel }),
        ),
    )
    .await;
    assert_eq!((s, moved["created"].as_bool()), (StatusCode::OK, Some(false)));
    let (_, _, recent) = call(&app, get("/api/v1/runs/recent".into())).await;
    assert!(
        recent
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["context_title"] == "Travel")
    );
    let (_, _, topics) = call(&app, get("/api/v1/memory/contexts".into())).await;
    let topic = topics
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["title"] == "Travel")
        .unwrap();
    assert_eq!(topic["message_count"], 2);
    // The run's result shows the new topic, as the person's decision.
    let (_, _, page) = call(&app, get(format!("/api/v1/runs/{}/events?after=0", ids[0]))).await;
    let routed = page
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "context.routed")
        .unwrap_or_else(|| panic!("{page}"));
    assert_eq!(routed["payload"]["decision"], "user");

    // Both a topic and a title, neither, or an unknown run are refused.
    let (s, _, _) = call(
        &app,
        send(
            "POST",
            format!("/api/v1/runs/{}/topic", ids[0]),
            json!({ "context_id": travel, "title": "Other" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = call(
        &app,
        send("POST", format!("/api/v1/runs/{}/topic", ids[0]), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = call(
        &app,
        send(
            "POST",
            format!("/api/v1/runs/{}/topic", uuid::Uuid::now_v7()),
            json!({ "title": "Nowhere" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = call(
        &app,
        send(
            "POST",
            format!("/api/v1/runs/{}/topic", ids[0]),
            json!({ "context_id": uuid::Uuid::now_v7() }),
        ),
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

#[tokio::test]
async fn provider_keys_are_tested_before_they_are_saved() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let refused = |b: &Value| (b["fields"][0]["field"].clone(), b["fields"][0]["code"].clone());
    let good = json!({ "kind": "anthropic", "api_key": "sk-ant-0123456789GOOD" });
    let revoked = json!({ "kind": "anthropic", "api_key": "sk-ant-revoked-0123456789" });

    // Testing stores nothing and answers the provider's models.
    let (s, _, models) = call(&app, send("POST", "/api/v1/providers/test", good.clone())).await;
    assert_eq!(
        (s, &models[0]["id"]),
        (StatusCode::OK, &json!(bragnan_providers::testing::MODEL))
    );
    let (s, _, b) = call(&app, send("POST", "/api/v1/providers/test", revoked.clone())).await;
    assert_eq!(
        (s, refused(&b)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            (json!("api_key"), json!("key_rejected"))
        )
    );
    let (_, _, list) = call(&app, send("GET", "/api/v1/providers", Value::Null)).await;
    assert_eq!(list.as_array().map(Vec::len), Some(0), "{list}");

    // A refused key is never saved, and never replaces one that works.
    let (s, _, b) = call(&app, send("POST", "/api/v1/providers", revoked)).await;
    assert_eq!(
        (s, refused(&b)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            (json!("api_key"), json!("key_rejected"))
        )
    );
    let (s, _, created) = call(&app, send("POST", "/api/v1/providers", good)).await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    assert_eq!(
        created["models"][0]["id"],
        bragnan_providers::testing::MODEL,
        "the test's models are kept"
    );
    let uri = format!("/api/v1/providers/{}", created["id"].as_str().unwrap());
    let (s, _, b) = call(
        &app,
        send("PATCH", &uri, json!({ "api_key": "sk-ant-revoked-9876543210" })),
    )
    .await;
    assert_eq!(
        (s, refused(&b)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            (json!("api_key"), json!("key_rejected"))
        )
    );
    let (s, _, b) = call(
        &app,
        send("PATCH", &uri, json!({ "api_key": "sk-ant-9876543210NEW" })),
    )
    .await;
    assert_eq!((s, &b["key_hint"]), (StatusCode::OK, &json!("0NEW")), "{b}");
    // Only a server of one's own may skip the test.
    let (s, _, b) = call(
        &app,
        send(
            "PATCH",
            &uri,
            json!({ "api_key": "sk-ant-revoked-1", "skip_test": true }),
        ),
    )
    .await;
    assert_eq!(
        (s, refused(&b)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            (json!("skip_test"), json!("not_allowed"))
        )
    );

    // A server of one's own that is switched off: unreachable, saved anyway when asked.
    let off = json!({ "kind": "openai_compatible", "base_url": "http://127.0.0.1:9/v1", "shared": true, "allow_private": true });
    let (s, _, b) = call(&app, send("POST", "/api/v1/providers/test", off.clone())).await;
    assert_eq!(
        (s, refused(&b)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            (json!("base_url"), json!("provider_unreachable"))
        )
    );
    let mut anyway = off;
    anyway["skip_test"] = json!(true);
    let (s, _, b) = call(&app, send("POST", "/api/v1/providers", anyway)).await;
    assert_eq!((s, &b["models"]), (StatusCode::CREATED, &json!([])), "{b}");

    // One that wants a key says so, and answers with it, also when the address of a call was given.
    let guarded = Router::new().route(
        "/v1/models",
        axum::routing::get(|headers: axum::http::HeaderMap| async move {
            if headers
                .get(header::AUTHORIZATION)
                .is_some_and(|h| h == "Bearer own-0123456789")
            {
                Ok(axum::Json(json!({ "data": [{ "id": "own-model" }] })))
            } else {
                Err(StatusCode::UNAUTHORIZED)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/v1/chat/completions", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, guarded).await.unwrap() });
    let mut own =
        json!({ "kind": "openai_compatible", "base_url": address, "shared": true, "allow_private": true });
    let (s, _, b) = call(&app, send("POST", "/api/v1/providers", own.clone())).await;
    assert_eq!(
        (s, refused(&b)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            (json!("api_key"), json!("key_needed"))
        )
    );
    own["api_key"] = json!("own-0123456789");
    let (s, _, b) = call(&app, send("POST", "/api/v1/providers", own)).await;
    assert_eq!(
        (s, &b["models"][0]["id"], &b["has_key"]),
        (StatusCode::CREATED, &json!("own-model"), &json!(true)),
        "{b}"
    );
}

#[tokio::test]
async fn administrators_choose_memory_search() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let provider =
        |shared: bool| json!({ "kind": "openai", "api_key": "sk-test-0123456789", "shared": shared });
    let choose = |id: &Value| json!({ "mode": "provider", "provider_id": id, "model": "embed-1", "allow_remote": true });
    let (_, _, personal) = call(&app, send("POST", "/api/v1/providers", provider(false))).await;
    let (_, _, shared) = call(&app, send("POST", "/api/v1/providers", provider(true))).await;

    let uri = "/api/v1/admin/embeddings";
    let (s, _, v) = call(&app, send("PUT", uri, choose(&personal["id"]))).await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("shared_only"))
    );
    let (s, _, v) = call(&app, send("PUT", uri, choose(&shared["id"]))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (&v["mode"], &v["provider_id"], &v["model"], &v["allow_remote"]),
        (&json!("provider"), &shared["id"], &json!("embed-1"), &json!(true))
    );
}

#[tokio::test]
async fn permissions_kill_switches_and_run_controls() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: String, body: Option<Value>| {
        let b = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .header(header::CONTENT_TYPE, "application/json");
        b.body(body.map_or_else(Body::empty, |v| Body::from(v.to_string())))
            .unwrap()
    };
    let tool = |b: &Value, name: &str| {
        b["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .cloned()
            .unwrap_or(Value::Null)
    };

    // Defaults follow risk; internal tools are not listed.
    let (s, _, b) = call(&app, send("GET", "/api/v1/tools".into(), None)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(tool(&b, "get_current_time")["effective"], "allow");
    assert_eq!(tool(&b, "delete_task")["effective"], "ask");
    assert_eq!(tool(&b, "delete_task")["risk"], "sensitive");
    assert!(tool(&b, "update_plan").is_null());
    assert_eq!(b["halted"], false);

    // The user's rules.
    let (s, _, b) = call(
        &app,
        send(
            "PUT",
            "/api/v1/tools/delete_task/policy".into(),
            Some(json!({"decision": "allow"})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(tool(&b, "delete_task")["effective"], "allow");
    assert_eq!(tool(&b, "delete_task")["rule_origin"], "user");
    let (_, _, b) = call(
        &app,
        send(
            "PUT",
            "/api/v1/tools/get_current_time/policy".into(),
            Some(json!({"decision": "deny"})),
        ),
    )
    .await;
    assert_eq!(tool(&b, "get_current_time")["effective"], "deny");
    let (_, _, b) = call(
        &app,
        send("DELETE", "/api/v1/tools/delete_task/policy".into(), None),
    )
    .await;
    assert_eq!(tool(&b, "delete_task")["effective"], "ask");
    assert!(tool(&b, "delete_task")["rule"].is_null());
    let (s, _, _) = call(
        &app,
        send(
            "PUT",
            "/api/v1/tools/update_plan/policy".into(),
            Some(json!({"decision": "deny"})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = call(
        &app,
        send(
            "PUT",
            "/api/v1/tools/delete_task/policy".into(),
            Some(json!({"decision": "sudo"})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Run controls on a queued run (no worker here).
    let (_, _, created) = call(
        &app,
        send(
            "POST",
            "/api/v1/runs".into(),
            Some(json!({"text": "Plan my trip"})),
        ),
    )
    .await;
    let run_id = created["run"]["id"].as_str().unwrap().to_string();
    let (s, _, r) = call(&app, send("POST", format!("/api/v1/runs/{run_id}/pause"), None)).await;
    assert_eq!((s, r["status"].as_str()), (StatusCode::OK, Some("paused")), "{r}");
    let (s, _, _) = call(&app, send("POST", format!("/api/v1/runs/{run_id}/pause"), None)).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _, m) = call(
        &app,
        send(
            "POST",
            format!("/api/v1/runs/{run_id}/steer"),
            Some(json!({"text": "Only trains, please"})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{m}");
    assert_eq!(m["role"], "user");
    let (_, _, r) = call(&app, send("POST", format!("/api/v1/runs/{run_id}/resume"), None)).await;
    assert_eq!(r["status"], "queued");

    // No approvals yet; unknown ones are 404.
    let (_, _, a) = call(&app, send("GET", "/api/v1/approvals".into(), None)).await;
    assert_eq!(a, json!([]));
    let (s, _, _) = call(
        &app,
        send(
            "POST",
            format!("/api/v1/approvals/{}/decide", uuid::Uuid::new_v4()),
            Some(json!({"approve": true})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The user's kill switch stops the queued run at once and shows in /me.
    let (_, _, b) = call(
        &app,
        send("PUT", "/api/v1/agent/halt".into(), Some(json!({"halted": true}))),
    )
    .await;
    assert_eq!(b["halted"], true);
    let (_, _, r) = call(&app, send("GET", format!("/api/v1/runs/{run_id}"), None)).await;
    assert_eq!(r["status"], "cancelled");
    let (_, _, me) = call(&app, send("GET", "/api/v1/me".into(), None)).await;
    assert_eq!(me["agent"]["halted"], true);
    let (_, _, b) = call(
        &app,
        send("PUT", "/api/v1/agent/halt".into(), Some(json!({"halted": false}))),
    )
    .await;
    assert_eq!(b["halted"], false);

    // The first user is the instance administrator.
    let (s, _, b) = call(
        &app,
        send(
            "PUT",
            "/api/v1/admin/agents/halt".into(),
            Some(json!({"halted": true})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["instance_halted"], true);
    let (_, _, me) = call(&app, send("GET", "/api/v1/me".into(), None)).await;
    assert_eq!(me["instance_halted"], true);
    let (_, _, b) = call(
        &app,
        send(
            "PUT",
            "/api/v1/admin/agents/halt".into(),
            Some(json!({"halted": false})),
        ),
    )
    .await;
    assert_eq!(b["instance_halted"], false);
}

#[tokio::test]
async fn profiles_prices_budgets_and_usage() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, body: Option<Value>| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.map_or_else(Body::empty, |v| Body::from(v.to_string())))
            .unwrap()
    };

    let (s, _, p) = call(&app, send("GET", "/api/v1/models/profiles", None)).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(
        (p["profile"].clone(), p["effective"].clone()),
        (Value::Null, json!("balanced"))
    );
    let (s, _, p) = call(
        &app,
        send(
            "PUT",
            "/api/v1/models/profile",
            Some(json!({"profile": "economical"})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["effective"], "economical");
    // Following the workspace again would still mean its own profile, not the one just chosen.
    assert_eq!(p["workspace"], "balanced");
    let (s, _, _) = call(
        &app,
        send("PUT", "/api/v1/models/profile", Some(json!({"profile": "free"}))),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Prices need a provider the caller manages (the offline model is available in test mode).
    let (s, _, prov) = call(
        &app,
        send("POST", "/api/v1/providers", Some(json!({"kind": "fake"}))),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{prov}");
    let pid = prov["id"].as_str().unwrap();
    let (s, _, price) = call(
        &app,
        send(
            "POST",
            "/api/v1/models/prices",
            Some(json!({"provider_id": pid, "model": "bragnan-offline-echo", "input_per_mtok": 500000, "output_per_mtok": 1500000})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{price}");
    assert_eq!(price["currency"], "USD");
    let (s, _, _) = call(
        &app,
        send(
            "PUT",
            "/api/v1/models/profiles/balanced/routes",
            Some(json!({"models": [{"provider_id": pid, "model": "bragnan-offline-echo"}]})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // What it creates with, and a price by the image.
    let (s, _, uses) = call(&app, send("GET", "/api/v1/models/uses", None)).await;
    assert_eq!(s, StatusCode::OK, "{uses}");
    let names: Vec<&str> = uses
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["use"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["image", "video", "music", "sound", "speech"]);
    let set = |what: &str, model: &str| {
        send(
            "PUT",
            &format!("/api/v1/models/uses/{what}/routes"),
            Some(json!({"models": [{"provider_id": pid, "model": model}]})),
        )
    };
    let (s, _, uses) = call(&app, set("image", "offline-image")).await;
    assert_eq!(s, StatusCode::OK, "{uses}");
    assert_eq!(uses[0]["routes"][0]["model"], "offline-image");
    assert_eq!(uses[0]["current"]["model"], "offline-image");
    assert_eq!(uses[0]["kept_private"], false);
    let (s, _, _) = call(&app, set("chat", "offline-image")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let priced = |more: Value| {
        let mut body =
            json!({"provider_id": pid, "model": "offline-image", "input_per_mtok": 0, "output_per_mtok": 0});
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        send("POST", "/api/v1/models/prices", Some(body))
    };
    let (s, _, price) = call(&app, priced(json!({"unit": "image", "per_unit": 40000}))).await;
    assert_eq!(s, StatusCode::CREATED, "{price}");
    assert_eq!(
        (&price["unit"], &price["per_unit"]),
        (&json!("image"), &json!(40000))
    );
    for wrong in [
        json!({"unit": "image"}),
        json!({"per_unit": 1}),
        json!({"unit": "hour", "per_unit": 1}),
    ] {
        let (s, _, p) = call(&app, priced(wrong)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{p}");
    }

    let (s, _, b) = call(
        &app,
        send(
            "POST",
            "/api/v1/budgets",
            Some(
                json!({"scope": "user", "period": "month", "limit_micros": 10000000, "limit_tokens": 100000}),
            ),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    assert_eq!(b["currency"], "USD");
    let budget = &b["budgets"][0];
    assert_eq!(budget["applies_to_you"], json!(true));
    assert!(budget["subject"].is_null(), "your own limit needs no name");
    assert_eq!(budget["editable"], true);
    let id = budget["id"].as_str().unwrap();
    let (s, _, b) = call(
        &app,
        send(
            "PATCH",
            &format!("/api/v1/budgets/{id}"),
            Some(json!({"limit_tokens": null})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(b["budgets"][0]["limit_tokens"].is_null());
    let (s, _, _) = call(
        &app,
        send(
            "PATCH",
            &format!("/api/v1/budgets/{id}"),
            Some(json!({"limit_micros": null})),
        ),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a budget needs at least one limit"
    );

    let (s, _, u) = call(&app, send("GET", "/api/v1/usage?days=7", None)).await;
    assert_eq!((s, u), (StatusCode::OK, json!([])));
    let (s, _, b) = call(
        &app,
        send("PUT", "/api/v1/admin/currency", Some(json!({"currency": "eur"}))),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["currency"], "EUR");
    let (s, _, _) = call(&app, send("DELETE", &format!("/api/v1/budgets/{id}"), None)).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn notification_settings_devices_and_test() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let get = |uri: &str| {
        Request::get(uri)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    };

    let (s, _, view) = call(&app, get("/api/v1/notifications/settings")).await;
    assert_eq!(s, StatusCode::OK, "{view}");
    assert_eq!(view["settings"]["email_enabled"], false);
    assert_eq!(view["available"]["email"], false, "no SMTP configured");
    assert_eq!(
        view["push_public_key"].as_str().unwrap().len(),
        87,
        "65-byte key, base64url"
    );
    // The key is stable.
    let (_, _, again) = call(&app, get("/api/v1/notifications/settings")).await;
    assert_eq!(again["push_public_key"], view["push_public_key"]);

    let mut settings = view["settings"].clone();
    settings["quiet_start"] = json!(1320);
    settings["quiet_end"] = json!(420);
    settings["kinds"] = json!({ "task.assigned": { "push": false } });
    let (s, _, saved) = call(
        &app,
        send("PUT", "/api/v1/notifications/settings", settings.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{saved}");
    assert_eq!(saved["quiet_end"], 420);
    assert_eq!(saved["kinds"]["task.assigned"]["push"], false);
    settings["quiet_end"] = Value::Null;
    let (s, _, err) = call(&app, send("PUT", "/api/v1/notifications/settings", settings)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{err}");

    // A browser subscribes; only the push service host is shown back, never the endpoint.
    let key = format!("BA{}", "A".repeat(85));
    let sub = json!({
        "endpoint": "https://push.example.net/wpush/v2/secret-token",
        "p256dh": key, "auth": "AAAAAAAAAAAAAAAAAAAAAA", "label": "Firefox on Linux"
    });
    let (s, _, created) = call(&app, send("POST", "/api/v1/notifications/devices", sub.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    let (_, _, devices) = call(&app, get("/api/v1/notifications/devices")).await;
    assert_eq!(devices[0]["service"], "push.example.net");
    assert!(!devices.to_string().contains("secret-token"));
    let mut bad = sub.clone();
    bad["endpoint"] = json!("http://169.254.169.254/latest");
    let (s, _, _) = call(&app, send("POST", "/api/v1/notifications/devices", bad)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = call(
        &app,
        send(
            "POST",
            "/api/v1/notifications/devices/forget",
            json!({ "endpoint": sub["endpoint"] }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, devices) = call(&app, get("/api/v1/notifications/devices")).await;
    assert_eq!(devices, json!([]));

    // Nothing can reach the person any more: the test is refused, and the settings say why.
    let (_, _, view) = call(&app, get("/api/v1/notifications/settings")).await;
    assert_eq!(view["reach"]["push"], "no_device");
    assert_eq!(view["reach"]["email"], "not_configured");
    assert!(view["email_address"].as_str().unwrap().contains('@'));
    let (s, _, refused) = call(&app, send("POST", "/api/v1/notifications/test", json!({}))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["fields"][0]["code"], "no_channel");

    // With a browser it is sent at once, as often as asked, and lands in the inbox.
    call(&app, send("POST", "/api/v1/notifications/devices", sub)).await;
    let (s, _, sent) = call(&app, send("POST", "/api/v1/notifications/test", json!({}))).await;
    assert_eq!(s, StatusCode::CREATED, "{sent}");
    assert_eq!(sent["deliveries"][0]["channel"], "push");
    assert_eq!(sent["deliveries"][0]["status"], "pending");
    let (s, _, again) = call(&app, send("POST", "/api/v1/notifications/test", json!({}))).await;
    assert_eq!(s, StatusCode::CREATED, "{again}");
    assert_ne!(again["id"], sent["id"]);
    let uri = format!(
        "/api/v1/notifications/{}/deliveries",
        sent["id"].as_str().unwrap()
    );
    let (s, _, deliveries) = call(&app, get(&uri)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(deliveries, sent["deliveries"]);
    let woken: i64 =
        bragnan_db::sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'notify.deliver'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(woken, 2, "the worker does not wait for its next minute");
    let (_, _, inbox) = call(&app, get("/api/v1/notifications")).await;
    assert_eq!(inbox["items"][0]["kind"], "system.test");
    assert_eq!(inbox["items"][0]["priority"], "high");
}

#[tokio::test]
async fn automations_crud_preview_and_signed_webhooks() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let get = |uri: &str| {
        Request::get(uri)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    };

    let weekly = json!({
        "name": "Weekly review", "trigger": "schedule", "schedule_kind": "rrule",
        "schedule": "FREQ=WEEKLY;BYDAY=MO;BYHOUR=9;BYMINUTE=0", "timezone": "Europe/Paris",
        "action": "create_task", "action_config": { "title": "Review week of {date}" }
    });
    let (s, _, p) = call(&app, send("POST", "/api/v1/automations/preview", weekly.clone())).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["next_runs_local"].as_array().unwrap().len(), 5);
    assert!(p["next_runs_local"][0].as_str().unwrap().ends_with("T09:00"));
    assert!(
        p["action"]["title"]
            .as_str()
            .unwrap()
            .starts_with("Review week of ")
    );

    let mut bad = weekly.clone();
    bad["schedule"] = json!("FREQ=WEEKLY;BYSETPOS=1");
    let (s, _, err) = call(&app, send("POST", "/api/v1/automations/preview", bad)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
    assert!(err.to_string().contains("schedule"));

    let (s, _, a) = call(&app, send("POST", "/api/v1/automations", weekly.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{a}");
    let id = a["id"].as_str().unwrap().to_owned();
    assert_eq!(a["status"], "active");
    assert!(a["next_run_at"].is_string());

    let (_, _, all) = call(&app, get("/api/v1/automations")).await;
    assert_eq!(all.as_array().unwrap().len(), 1);

    // A change asked for from its screen is a request like any other (ADR-0187).
    let ask = |id: &str, text: &str| {
        send(
            "POST",
            &format!("/api/v1/automations/{id}/ask"),
            json!({ "text": text }),
        )
    };
    let (s, _, asked) = call(&app, ask(&id, "On Tuesdays rather")).await;
    assert_eq!(s, StatusCode::CREATED, "{asked}");
    assert_eq!(asked["message"]["content"], "On Tuesdays rather");
    assert_eq!(asked["run"]["status"], "queued");
    let (s, _, _) = call(&app, ask(&id, "  ")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = call(&app, ask("01a2b1dc-0000-7000-8000-000000000000", "Repair it")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // There is no program to compare the next ones with.
    let path = format!("/api/v1/automations/{id}/script/always");
    let (s, _, _) = call(&app, send("PUT", &path, json!({ "always": true }))).await;
    assert_eq!(s, StatusCode::CONFLICT);

    let mut renamed = weekly.clone();
    renamed["name"] = json!("Monday review");
    let (s, _, a) = call(&app, send("PUT", &format!("/api/v1/automations/{id}"), renamed)).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(a["name"], "Monday review");

    // The account changes its time zone: what is planned follows only when it is asked to (ADR-0227).
    let zones = "/api/v1/automations/time-zones";
    let (s, _, _) = call(
        &app,
        send("PATCH", "/api/v1/me", json!({ "timezone": "Asia/Tokyo" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, _, z) = call(&app, get(zones)).await;
    assert_eq!(z["others"], json!([{ "timezone": "Europe/Paris", "count": 1 }]));
    let (s, _, z) = call(&app, send("POST", zones, json!({ "from": "Europe/Paris" }))).await;
    assert_eq!((s, z), (StatusCode::OK, json!({ "moved": 1 })));
    let (_, _, z) = call(&app, get(zones)).await;
    assert_eq!(z["others"], json!([]));
    let (_, _, a) = call(&app, get(&format!("/api/v1/automations/{id}"))).await;
    assert_eq!(a["timezone"], "Asia/Tokyo");

    let (s, _, a) = call(
        &app,
        send(
            "PUT",
            &format!("/api/v1/automations/{id}/paused"),
            json!({ "paused": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (a["status"].as_str(), a["next_run_at"].is_null()),
        (Some("paused"), true)
    );
    let (s, _, _) = call(
        &app,
        send("POST", &format!("/api/v1/automations/{id}/run"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "paused");
    call(
        &app,
        send(
            "PUT",
            &format!("/api/v1/automations/{id}/paused"),
            json!({ "paused": false }),
        ),
    )
    .await;
    let (s, _, run) = call(
        &app,
        send("POST", &format!("/api/v1/automations/{id}/run"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{run}");
    assert_eq!(run["status"], "queued");
    let (s, _, run) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/automations/runs/{}/cancel", run["id"].as_str().unwrap()),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{run}");
    assert_eq!(run["status"], "cancelled");
    let (_, _, history) = call(&app, get(&format!("/api/v1/automations/{id}/runs"))).await;
    assert_eq!(history[0]["trigger"], "manual");

    // Not a webhook automation: no secret.
    let (s, _, _) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/automations/{id}/webhook-secret"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // A webhook automation: the secret is shown once, then only its existence.
    let hook = json!({
        "name": "Inbound", "trigger": "webhook", "action": "notify",
        "action_config": { "title": "Something arrived" }
    });
    let (_, _, h) = call(&app, send("POST", "/api/v1/automations", hook)).await;
    let hid = h["id"].as_str().unwrap().to_owned();
    assert_eq!(h["webhook_scheme"], Value::Null);
    let (s, _, secret) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/automations/{hid}/webhook-secret"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{secret}");
    assert_eq!(secret["url"], format!("http://localhost:3000/api/v1/hooks/{hid}"));
    let key = secret["secret"].as_str().unwrap().to_owned();
    let (_, _, h) = call(&app, get(&format!("/api/v1/automations/{hid}"))).await;
    assert_eq!(h["webhook_scheme"], "bragnan");
    assert!(!h.to_string().contains(&key));

    let body = r#"{"order":42}"#;
    let ts = time::OffsetDateTime::now_utc().unix_timestamp();
    let deliver = |sig: String, ts: i64| {
        Request::post(format!("/api/v1/hooks/{hid}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-bragnan-timestamp", ts.to_string())
            .header("x-bragnan-signature", sig)
            .body(Body::from(body))
            .unwrap()
    };
    let good = format!(
        "v1={}",
        bragnan_automations::webhook::sign(&key, ts, body.as_bytes())
    );
    let (s, _, r) = call(&app, deliver(good.clone(), ts)).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    let (s, _, _) = call(&app, deliver(good, ts)).await;
    assert_eq!(s, StatusCode::CONFLICT, "replay");
    let (s, _, _) = call(&app, deliver("v1=00".into(), ts)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (_, _, history) = call(&app, get(&format!("/api/v1/automations/{hid}/runs"))).await;
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(history[0]["trigger"], "webhook");

    // What arrived, and why the rest was refused.
    let (s, _, last) = call(&app, get(&format!("/api/v1/automations/{hid}/webhook-calls"))).await;
    assert_eq!(s, StatusCode::OK, "{last}");
    let outcomes: Vec<&str> = last["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["outcome"].as_str().unwrap())
        .collect();
    assert_eq!(outcomes, ["signature", "repeated", "started"]);

    // A service that signs nothing gets an address with its secret at the end, shown once.
    let (s, _, at) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/automations/{hid}/webhook-secret"),
            json!({ "scheme": "address" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{at}");
    assert_eq!(at["secret"], Value::Null);
    let path = at["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://localhost:3000")
        .unwrap();
    let bare = |uri: &str| Request::post(uri).body(Body::from("the door opened")).unwrap();
    let (s, _, r) = call(&app, bare(path)).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    let (s, _, _) = call(&app, bare(&format!("/api/v1/hooks/{hid}"))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (_, _, last) = call(&app, get(&format!("/api/v1/automations/{hid}/webhook-calls"))).await;
    assert!(!last.to_string().contains(path), "the secret is not shown again");

    // Tried from the screen.
    let (s, _, run) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/automations/{hid}/webhook-test"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{run}");
    assert_eq!(run["trigger"], "webhook");
    let (s, _, _) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/automations/{id}/webhook-test"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "not a webhook");

    let (s, _, _) = call(
        &app,
        send("DELETE", &format!("/api/v1/automations/{id}"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(&app, get(&format!("/api/v1/automations/{id}"))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn automation_programs_wait_for_approval_and_change_schedule() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let get = |uri: &str| {
        Request::get(uri)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    };
    let program = json!({
        "name": "PS5 in stock", "trigger": "schedule", "schedule_kind": "cron",
        "schedule": "*/15 * * * *", "action": "script", "action_config": {}
    });
    // A person cannot write a program by hand: the assistant writes it (ADR-0066).
    let (s, _, err) = call(&app, send("POST", "/api/v1/automations", program.clone())).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{err}");

    let (tenant, user): (uuid::Uuid, uuid::Uuid) =
        bragnan_db::sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = 'ada@example.test'")
            .fetch_one(db.system())
            .await
            .unwrap();
    let scope = bragnan_db::Scope {
        tenant_id: tenant,
        user_id: user,
    };
    let mut tx = db.scoped(scope).await.unwrap();
    let draft = bragnan_automations::script::Draft {
        language: "python".into(),
        code: "print('checked')\n".into(),
        tests: None,
        sites: vec!["shop.example".into()],
        summary: "Opens the PS5 page and tells you when it can be bought.".into(),
        wake_prompt: None,
        max_wakes_per_day: Some(0),
        permissions: vec![],
        uses: vec![],
        place: Default::default(),
        minutes: None,
    };
    let (a, v1) = bragnan_automations::script::create(
        &mut tx,
        &serde_json::from_value(program).unwrap(),
        &draft,
        time::OffsetDateTime::now_utc(),
        true,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let id = a.id;

    let (_, _, a) = call(&app, get(&format!("/api/v1/automations/{id}"))).await;
    assert_eq!(a["action"], "script");
    assert_eq!(a["script_pending"], true);
    assert!(a["script_version"].is_null());
    let (s, _, err) = call(
        &app,
        send("POST", &format!("/api/v1/automations/{id}/run"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "nothing runs before the approval: {err}");

    let (s, _, versions) = call(&app, get(&format!("/api/v1/automations/{id}/script"))).await;
    assert_eq!(s, StatusCode::OK, "{versions}");
    assert_eq!(versions[0]["status"], "pending");
    assert_eq!(versions[0]["sites"], json!(["shop.example"]));

    let approve = format!("/api/v1/automations/{id}/script/{}/approve", v1.id);
    let (s, _, a) = call(&app, send("POST", &approve, json!({}))).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(a["script_version"], 1);
    assert_eq!(a["script_pending"], false);
    assert!(a["next_run_at"].is_string());
    let (s, _, _) = call(&app, send("POST", &approve, json!({}))).await;
    assert_eq!(s, StatusCode::CONFLICT, "a version is approved once");
    let reject = format!("/api/v1/automations/{id}/script/{}/reject", v1.id);
    let (s, _, _) = call(&app, send("POST", &reject, json!({}))).await;
    assert_eq!(
        s,
        StatusCode::CONFLICT,
        "an approved version is no longer waiting"
    );

    let schedule = format!("/api/v1/automations/{id}/schedule");
    let (s, _, err) = call(
        &app,
        send(
            "PUT",
            &schedule,
            json!({ "schedule_kind": "cron", "schedule": "* * * * *" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{err}");
    assert!(err.to_string().contains("too_frequent"), "{err}");
    let (s, _, a) = call(
        &app,
        send(
            "PUT",
            &schedule,
            json!({ "schedule_kind": "cron", "schedule": "0 * * * *" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(a["schedule"], "0 * * * *");
    assert_eq!(a["script_version"], 1, "the approved program stays");

    let unknown = uuid::Uuid::now_v7();
    let (s, _, _) = call(&app, get(&format!("/api/v1/automations/{unknown}/script"))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_proposed_change_of_an_automation_waits_for_an_answer() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |uri: &str, body: Value| {
        json_req("POST", uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let new = json!({
        "name": "Price of the bike", "trigger": "schedule", "schedule_kind": "cron", "schedule": "0 * * * *",
        "action": "agent_run", "action_config": { "prompt": "What does the bike cost?" }
    });
    let (s, _, a) = call(&app, send("/api/v1/automations", new)).await;
    assert_eq!(s, StatusCode::CREATED, "{a}");
    assert_eq!((&a["proposal"], &a["gave_up"]), (&Value::Null, &json!(false)));
    let (tenant_id, user_id): (uuid::Uuid, uuid::Uuid) =
        bragnan_db::sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = 'ada@example.test'")
            .fetch_one(db.system())
            .await
            .unwrap();
    let mut tx = db.scoped(bragnan_db::Scope { tenant_id, user_id }).await.unwrap();
    let id = uuid::Uuid::parse_str(a["id"].as_str().unwrap()).unwrap();
    let now = time::OffsetDateTime::now_utc();
    let kept = bragnan_automations::get(&mut tx, id).await.unwrap();
    let change = bragnan_automations::care::Change {
        only_new: Some(true),
        ..Default::default()
    };
    let why = Some("It says the same each day.");
    let made = bragnan_automations::care::propose(&mut tx, &kept, "better", why, &change, now).await;
    assert!(made.unwrap());
    tx.commit().await.unwrap();

    let list = Request::get("/api/v1/automations")
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let (_, _, all) = call(&app, list).await;
    let p = &all[0]["proposal"];
    assert_eq!((&p["why"], &p["reason"]), (&json!("better"), &json!(why)));
    assert_eq!(
        (&p["before"], &p["after"]),
        (&json!({ "only_new": false }), &json!({ "only_new": true }))
    );
    let answer = format!("/api/v1/automations/{id}/proposals/{}", p["id"].as_str().unwrap());
    let (s, _, a) = call(&app, send(&answer, json!({ "accept": true }))).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(a["action_config"]["only_new"], json!(true));
    assert_eq!(a["proposal"], Value::Null);
    let (s, _, _) = call(&app, send(&answer, json!({ "accept": true }))).await;
    assert_eq!(s, StatusCode::CONFLICT, "answered once");
}

#[tokio::test]
async fn files_upload_download_share_and_storage_admin() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let get = |uri: &str| {
        Request::get(uri)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    };
    let raw = |uri: &str| {
        let req = get(uri);
        let app = app.clone();
        async move { raw_call(app, req).await }
    };
    async fn raw_call(app: Router, req: Request<Body>) -> (StatusCode, http::HeaderMap, axum::body::Bytes) {
        let res = app.oneshot(req).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        (
            status,
            headers,
            res.into_body().collect().await.unwrap().to_bytes(),
        )
    }
    let put_bytes = |uri: &str, bytes: &'static [u8]| {
        Request::post(uri)
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from(bytes))
            .unwrap()
    };

    // A folder, then an upload into it (streamed body, name in the query).
    let (s, _, folder) = call(
        &app,
        send("POST", "/api/v1/folders", json!({ "name": "Reports" })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{folder}");
    let fid = folder["id"].as_str().unwrap();
    let (s, _, f) = call(
        &app,
        put_bytes(
            &format!("/api/v1/files/upload?name=q3%20notes.txt&folder_id={fid}"),
            b"quarterly numbers",
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{f}");
    assert_eq!(
        (f["name"].as_str(), f["mime"].as_str(), f["size"].as_i64()),
        (Some("q3 notes.txt"), Some("text/plain"), Some(17))
    );
    let id = f["id"].as_str().unwrap().to_owned();

    // Inline for safe types; HTML is never rendered by the browser.
    let (s, h, body) = raw(&format!("/api/v1/files/{id}/content")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(&body[..], b"quarterly numbers");
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("inline")
    );
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    // A player asks for parts to move through a video.
    let part = |range: &str| {
        let req = Request::get(format!("/api/v1/files/{id}/content"))
            .header(header::COOKIE, &cookie)
            .header(header::RANGE, range)
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req)
    };
    let res = part("bytes=10-13").await.unwrap();
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(res.headers()[header::CONTENT_RANGE], "bytes 10-13/17");
    assert_eq!(res.headers()[header::CONTENT_LENGTH], "4");
    assert_eq!(&res.into_body().collect().await.unwrap().to_bytes()[..], b"numb");
    let res = part("bytes=17-").await.unwrap();
    assert_eq!(res.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(res.headers()[header::CONTENT_RANGE], "bytes */17");
    assert!(
        h[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    let (_, _, page) = call(
        &app,
        put_bytes(
            "/api/v1/files/upload?name=page.txt",
            b"<!DOCTYPE html><script>alert(1)</script>",
        ),
    )
    .await;
    let (_, h, _) = raw(&format!("/api/v1/files/{}/content", page["id"].as_str().unwrap())).await;
    assert_eq!(h[header::CONTENT_TYPE], "application/octet-stream");
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );

    // The small copy of a picture is made again from its pixels: what else the file held is gone. What only
    // calls itself a picture, or can carry a script, has none.
    let mut photo = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(1400, 700, image::Rgb([200, 40, 90]))
        .write_to(&mut photo, image::ImageFormat::Png)
        .unwrap();
    let mut photo = photo.into_inner();
    photo.extend_from_slice(b"<script>alert(1)</script>");
    let mut sent = Vec::new();
    for (name, bytes, expected) in [
        ("beach.png", photo.leak() as &'static [u8], StatusCode::OK),
        (
            "fake.png",
            b"<!DOCTYPE html><script>alert(1)</script>",
            StatusCode::NOT_FOUND,
        ),
        (
            "drawing.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
            StatusCode::NOT_FOUND,
        ),
        ("cut.png", b"\x89PNG\r\n\x1a\nnothing", StatusCode::NOT_FOUND),
    ] {
        let (_, _, f) = call(
            &app,
            put_bytes(&format!("/api/v1/files/upload?name={name}"), bytes),
        )
        .await;
        let id = f["id"].as_str().unwrap().to_owned();
        let (s, h, small) = raw(&format!("/api/v1/files/{id}/picture")).await;
        assert_eq!(s, expected, "{name}");
        if s == StatusCode::OK {
            assert_eq!(h[header::CONTENT_TYPE], "image/jpeg");
            assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert!(!small.windows(8).any(|w| w == b"<script>"));
            let small = image::load_from_memory(&small).unwrap();
            assert_eq!((small.width(), small.height()), (640, 320));
        }
        sent.push(id);
    }
    // They are shown with the request they were sent with, in their order, those deleted since included: only their name is left.
    let (s, _, created) = call(
        &app,
        send(
            "POST",
            "/api/v1/runs",
            json!({ "text": "Which beach is it?", "attachments": sent }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    for (way, expected) in [("", StatusCode::OK), ("/forever", StatusCode::NO_CONTENT)] {
        let delete = send("DELETE", &format!("/api/v1/files/{}{way}", sent[1]), json!({}));
        assert_eq!(call(&app, delete).await.0, expected);
    }
    let run = format!("/api/v1/runs/{}", created["run"]["id"].as_str().unwrap());
    let (_, _, run) = call(&app, get(&run)).await;
    let names: Vec<_> = run["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["name"].as_str().unwrap(), f["mime"].as_str().unwrap()))
        .collect();
    assert_eq!(
        names,
        [
            ("beach.png", "image/png"),
            ("fake.png", "text/html"),
            ("drawing.svg", "image/svg+xml"),
            ("cut.png", "image/png")
        ]
    );
    assert!(run["files"][1]["deleted_at"].is_string() && run["files"][0]["deleted_at"].is_null());

    // Listing, rename and a new version.
    let (_, _, l) = call(&app, get(&format!("/api/v1/files?folder_id={fid}"))).await;
    assert_eq!(l["files"].as_array().unwrap().len(), 1);
    assert_eq!(l["folder"]["name"], "Reports");
    let (s, _, f) = call(
        &app,
        send(
            "PATCH",
            &format!("/api/v1/files/{id}"),
            json!({ "name": "Q3.txt", "tags": ["Finance"] }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!(f["tags"], json!(["finance"]));
    let (s, _, f) = call(
        &app,
        put_bytes(
            &format!("/api/v1/files/upload?name=x&replace={id}"),
            b"quarterly numbers v2",
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{f}");
    // Edited from the version before: the save is refused, and says why (ADR-0110).
    let (s, _, e) = call(
        &app,
        put_bytes(
            &format!("/api/v1/files/upload?name=x&replace={id}&base=1"),
            b"mine",
        ),
    )
    .await;
    assert_eq!(
        (s, &e["fields"][0]["code"]),
        (StatusCode::CONFLICT, &json!("changed")),
        "{e}"
    );
    let (_, _, v) = call(&app, get(&format!("/api/v1/files/{id}/versions"))).await;
    assert_eq!(v.as_array().unwrap().len(), 2);

    // A signed URL works without credentials, once checked; a tampered one does not.
    let (s, _, u) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/files/{id}/url"),
            json!({ "download": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{u}");
    let url = u["url"].as_str().unwrap();
    let res = app
        .clone()
        .oneshot(Request::get(url).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        res.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );
    let tampered = url.replace("v=2", "v=1");
    let res = app
        .clone()
        .oneshot(Request::get(&tampered).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Share link: token once, public download, then revoked.
    let (s, _, link) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/files/{id}/links"),
            json!({ "expires_in_hours": 24, "max_downloads": 5 }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{link}");
    let token = link["token"].as_str().unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::get(format!("/api/v1/share/{token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        &res.into_body().collect().await.unwrap().to_bytes()[..],
        b"quarterly numbers v2"
    );
    let (_, _, ls) = call(&app, get(&format!("/api/v1/files/{id}/links"))).await;
    assert_eq!(ls[0]["downloads"], 1);
    assert!(ls[0].get("token").is_none(), "tokens are never listed");
    let (s, _, _) = call(
        &app,
        send(
            "DELETE",
            &format!("/api/v1/files/links/{}", link["link"]["id"].as_str().unwrap()),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let res = app
        .clone()
        .oneshot(
            Request::get(format!("/api/v1/share/{token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Trash, restore, usage, delete forever.
    let (s, _, _) = call(&app, send("DELETE", &format!("/api/v1/files/{id}"), json!({}))).await;
    assert_eq!(s, StatusCode::OK);
    let (_, _, t) = call(&app, get("/api/v1/files?trash=true")).await;
    assert_eq!(t["files"].as_array().unwrap().len(), 1);
    let (_, _, u) = call(&app, get("/api/v1/files/usage")).await;
    assert_eq!(u["in_trash"], 37);
    assert_eq!(u["quota"], 10240_i64 * 1024 * 1024);
    // Before it goes for good: where it is used, alone and with the trash.
    let nowhere = json!({ "conversations": 0, "rows": 0, "robots": 0, "places": [] });
    for uses in [
        format!("/api/v1/files/{id}/uses"),
        "/api/v1/files/trash/uses".into(),
    ] {
        let (s, _, u) = call(&app, get(&uses)).await;
        assert_eq!((s, &u), (StatusCode::OK, &nowhere), "{uses}");
    }
    let (s, _, _) = call(
        &app,
        send("DELETE", &format!("/api/v1/files/{id}/forever"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(&app, get(&format!("/api/v1/files/{id}/gone"))).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "no conversation had it");

    // What comes with a message goes to its own folder; the three attached before from Files can be put there too.
    let (s, _, f) = call(
        &app,
        put_bytes("/api/v1/files/upload?name=note.txt&for_message=true", b"note"),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{f}");
    let (_, _, places) = call(&app, get("/api/v1/files/places")).await;
    assert_eq!(places["sent"]["id"], f["folder_id"]);
    assert_eq!((&places["made"], &places["loose"]), (&json!(null), &json!(3)));
    for files in [3, 0] {
        let (s, _, tidied) = call(&app, send("POST", "/api/v1/files/tidy", json!({}))).await;
        assert_eq!((s, tidied), (StatusCode::OK, json!({ "files": files })));
    }

    // Storage backends: the local disk by default; an S3 store must pass a test before use.
    let (s, _, b) = call(&app, get("/api/v1/admin/storage")).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b.as_array().unwrap().len(), 1);
    assert_eq!(
        (b[0]["kind"].as_str(), b[0]["is_active"].as_bool()),
        (Some("local"), Some(true))
    );
    let s3 = json!({ "label": "Bucket", "endpoint": "https://127.0.0.1:9", "region": "us-east-1", "bucket": "bragnan",
                     "access_key": "AKIDEXAMPLE", "secret_key": "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY" });
    let (s, _, nb) = call(&app, send("POST", "/api/v1/admin/storage", s3)).await;
    assert_eq!(s, StatusCode::CREATED, "{nb}");
    assert!(
        !nb.to_string().contains("wJalrXUtnFEMI"),
        "secrets never come back"
    );
    assert_eq!(nb["key_hint"], "MPLE");
    let sid = nb["id"].as_str().unwrap();
    let (s, _, _) = call(
        &app,
        send("PUT", &format!("/api/v1/admin/storage/{sid}/active"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "untested stores are refused");
    let (s, _, tb) = call(
        &app,
        send("POST", &format!("/api/v1/admin/storage/{sid}/test"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{tb}");
    assert_eq!(
        tb["last_test_ok"], false,
        "a private endpoint is refused by the egress guard"
    );
    // Moving files there is refused until it passes its test.
    let (s, _, m) = call(&app, get("/api/v1/admin/storage/migrations")).await;
    assert_eq!((s, m), (StatusCode::OK, json!([])));
    let local = b[0]["id"].as_str().unwrap();
    let (s, _, p) = call(
        &app,
        send(
            "POST",
            "/api/v1/admin/storage/migrations/preview",
            json!({ "source_id": local, "target_id": sid }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{p}");
    let (s, _, _) = call(
        &app,
        send("DELETE", &format!("/api/v1/admin/storage/{sid}"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    // Sorting rules: opt-in, previewed, applied to new top-level files, undone.
    let (s, _, e) = call(
        &app,
        send(
            "POST",
            "/api/v1/files/rules",
            json!({ "name": "Empty", "target_folder_id": fid }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    let rule = json!({ "name": "Text", "mode": "move", "extensions": ["md"], "target_folder_id": fid, "add_tags": ["notes"] });
    let (s, _, p) = call(&app, send("POST", "/api/v1/files/rules/preview", rule.clone())).await;
    assert_eq!((s, p["total"].as_u64()), (StatusCode::OK, Some(0)), "{p}");
    let (s, _, r) = call(&app, send("POST", "/api/v1/files/rules", rule)).await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    let (_, _, rules) = call(&app, get("/api/v1/files/rules")).await;
    assert_eq!(rules.as_array().unwrap().len(), 1);
    let (_, _, md) = call(&app, put_bytes("/api/v1/files/upload?name=todo.md", b"- milk")).await;
    assert_eq!(md["folder_id"].as_str(), Some(fid), "{md}");
    assert_eq!(md["tags"], json!(["notes"]));
    let (_, _, sorted) = call(&app, get("/api/v1/files/sorting?status=applied")).await;
    let action = sorted[0]["id"].as_str().unwrap().to_owned();
    let (s, _, a) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/files/sorting/{action}"),
            json!({ "decision": "undo" }),
        ),
    )
    .await;
    assert_eq!((s, a["status"].as_str()), (StatusCode::OK, Some("undone")), "{a}");
    let (s, _, a) = call(
        &app,
        send(
            "POST",
            &format!("/api/v1/files/sorting/{action}"),
            json!({ "decision": "undo" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{a}");
    let (s, _, _) = call(
        &app,
        send(
            "DELETE",
            &format!("/api/v1/files/rules/{}", r["id"].as_str().unwrap()),
            json!({}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn vault_items_reveal_codes_and_history() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &'static str, uri: String, body: Value| {
        let app = app.clone();
        let (cookie, csrf) = (cookie.clone(), csrf.clone());
        async move {
            let req = json_req(method, &uri, body.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf);
            let req = if body.is_null() {
                req.body(Body::empty())
            } else {
                req.body(Body::from(body.to_string()))
            };
            call(&app, req.unwrap()).await
        }
    };
    // "12345678901234567890" in Base32 (RFC 6238 test key).
    let key = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
    let (s, _, item) = send(
        "POST",
        "/api/v1/vault/items".into(),
        json!({
            "kind": "login", "name": "Example", "url": "https://ada:pw@example.test/login?x=1",
            "tags": ["Work"], "fields": { "username": "ada", "password": "hunter2-hunter2", "totp": key }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{item}");
    assert_eq!(item["url"], "https://example.test/login");
    assert_eq!(item["has_totp"], true);
    assert_eq!(item["tags"], json!(["work"]));
    // Nothing secret in the item.
    assert!(!item.to_string().contains("hunter2"));
    let id = item["id"].as_str().unwrap().to_owned();

    // Invalid fields and managed kinds are refused.
    for bad in [
        json!({ "kind": "login", "name": "x", "fields": { "notes": "only" } }),
        json!({ "kind": "api_key", "name": "x", "fields": { "key": "k", "pin": "1" } }),
        json!({ "kind": "provider_key", "name": "x", "fields": { "api_key": "k" } }),
    ] {
        let (s, _, _) = send("POST", "/api/v1/vault/items".into(), bad).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    }

    let (s, _, list) = send("GET", "/api/v1/vault/items?q=exam&tag=work".into(), Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);
    let (_, _, none) = send("GET", "/api/v1/vault/items?kind=note".into(), Value::Null).await;
    assert_eq!(none, json!([]));

    let (s, _, revealed) = send(
        "POST",
        format!("/api/v1/vault/items/{id}/reveal"),
        json!({ "purpose": "copy" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(revealed["fields"]["password"], "hunter2-hunter2");

    let (s, _, code) = send("POST", format!("/api/v1/vault/items/{id}/code"), Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    let now = time::OffsetDateTime::now_utc().unix_timestamp() as u64;
    let expected = bragnan_vault::totp::Totp::parse(key).unwrap().code_at(now).0;
    let previous = bragnan_vault::totp::Totp::parse(key).unwrap().code_at(now - 30).0;
    let got = code["code"].as_str().unwrap();
    assert!(got == expected || got == previous, "{got}");
    assert_eq!(code["period"], 30);

    // Changing one field keeps the others; an empty value removes one.
    let (s, _, updated) = send(
        "PATCH",
        format!("/api/v1/vault/items/{id}"),
        json!({ "name": "Example account", "fields": { "password": "correct-horse-9", "totp": "" } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{updated}");
    assert_eq!(updated["has_totp"], false);
    assert_eq!(updated["url"], "https://example.test/login");
    let (_, _, revealed) = send(
        "POST",
        format!("/api/v1/vault/items/{id}/reveal"),
        json!({ "purpose": "reveal" }),
    )
    .await;
    assert_eq!(
        revealed["fields"],
        json!({ "username": "ada", "password": "correct-horse-9" })
    );

    let (s, _, detail) = send("GET", format!("/api/v1/vault/items/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    let reasons: Vec<&str> = detail["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|h| h["reason"].as_str())
        .collect();
    assert_eq!(
        reasons,
        vec!["user.reveal", "user.edit", "user.totp", "user.copy"]
    );
    assert!(!detail.to_string().contains("correct-horse"));
    // The personal workspace has nobody to share with.
    assert_eq!(detail["candidates"], json!([]));

    let (s, _, _) = send("DELETE", format!("/api/v1/vault/items/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = send("GET", format!("/api/v1/vault/items/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn vault_items_have_fields_of_the_persons_own_and_can_be_duplicated() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &'static str, uri: String, body: Value| {
        let app = app.clone();
        let (cookie, csrf) = (cookie.clone(), csrf.clone());
        async move {
            let req = json_req(method, &uri, body.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::from(body.to_string()));
            let (status, _, answer) = call(&app, req.unwrap()).await;
            (status, answer)
        }
    };
    let items = || "/api/v1/vault/items".to_owned();
    let of = |item: &Value| format!("/api/v1/vault/items/{}", item["id"].as_str().unwrap());
    let reveal = |item: &Value| send("POST", of(item) + "/reveal", json!({ "purpose": "reveal" }));

    // Two values of an application in one item, with no main key.
    let two = json!([
        { "label": "Client ID", "value": "client-1" },
        { "label": "Client secret", "value": "s3cret-value" },
    ]);
    let (s, item) = send(
        "POST",
        items(),
        json!({ "kind": "api_key", "name": "X API", "tags": ["Social"], "extra": two }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{item}");
    assert!(!item.to_string().contains("s3cret-value"));
    let (id, secret) = (item["extra"][0]["id"].clone(), item["extra"][1]["id"].clone());
    let (_, held) = reveal(&item).await;
    assert_eq!(held["fields"], json!({}));
    assert_eq!(held["extra"][secret.as_str().unwrap()], "s3cret-value");

    // What is wrong is said beside its field.
    for (list, field, code) in [
        (json!([{ "label": "New" }]), "extra.0.value", "required"),
        (
            json!([{ "label": "A", "value": "1" }, { "label": "a", "value": "2" }]),
            "extra.1.label",
            "duplicate",
        ),
    ] {
        let (s, v) = send("PATCH", of(&item), json!({ "extra": list })).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert_eq!(
            (&v["fields"][0]["field"], &v["fields"][0]["code"]),
            (&json!(field), &json!(code)),
            "{v}"
        );
    }

    // Renamed without its value, one keeps it; one that is no longer in the list is gone.
    let list = json!([{ "id": secret, "label": "Secret" }, { "label": "Tenant", "value": "t-1" }]);
    let (s, item) = send("PATCH", of(&item), json!({ "extra": list })).await;
    assert_eq!(s, StatusCode::OK, "{item}");
    assert_eq!(item["extra"][0], json!({ "id": secret, "label": "Secret" }));
    let (_, held) = reveal(&item).await;
    assert_eq!(held["extra"][secret.as_str().unwrap()], "s3cret-value");
    assert!(held["extra"].get(id.as_str().unwrap()).is_none(), "{held}");
    // A change of anything else leaves them alone.
    let (_, item) = send("PATCH", of(&item), json!({ "fields": { "key": "main-1" } })).await;
    assert_eq!(item["extra"].as_array().unwrap().len(), 2, "{item}");
    let (_, item) = send("PATCH", of(&item), json!({ "name": "X API, main" })).await;
    assert_eq!(item["extra"].as_array().unwrap().len(), 2, "{item}");

    // A copy takes from the original what it does not say, and the original stays as it is.
    let (s, copy) = send(
        "POST",
        items(),
        json!({ "kind": "api_key", "name": "X API (copy)", "copy_of": item["id"], "fields": { "key": "main-2" } }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{copy}");
    assert_eq!(copy["extra"], item["extra"]);
    let (_, held) = reveal(&copy).await;
    assert_eq!(held["fields"]["key"], "main-2");
    assert_eq!(held["extra"][secret.as_str().unwrap()], "s3cret-value");
    let (_, held) = reveal(&item).await;
    assert_eq!(held["fields"]["key"], "main-1");
    let (_, detail) = send("GET", of(&item), Value::Null).await;
    assert!(
        detail["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["reason"] == "user.duplicate"),
        "{detail}"
    );
    // Only of the same kind, and only of an item that is there.
    for (kind, from, status) in [
        ("login", item["id"].clone(), StatusCode::UNPROCESSABLE_ENTITY),
        ("api_key", json!(uuid::Uuid::now_v7()), StatusCode::NOT_FOUND),
    ] {
        let body = json!({ "kind": kind, "name": "x", "copy_of": from, "fields": { "password": "p" } });
        let body = if kind == "api_key" {
            json!({ "kind": kind, "name": "x", "copy_of": from })
        } else {
            body
        };
        let (s, v) = send("POST", items(), body).await;
        assert_eq!(s, status, "{v}");
    }
}

#[tokio::test]
async fn vault_import_preview_dedup_and_export() {
    use base64::Engine;
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let post = |uri: &'static str, body: Value| {
        let app = app.clone();
        let (cookie, csrf) = (cookie.clone(), csrf.clone());
        async move {
            let res = app
                .oneshot(
                    json_req("POST", uri, body.clone())
                        .header(header::COOKIE, &cookie)
                        .header("x-csrf-token", &csrf)
                        .body(Body::from(body.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = res.status();
            let headers = res.headers().clone();
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            (status, headers, String::from_utf8_lossy(&bytes).into_owned())
        }
    };
    let csv = "url,username,password,totp,extra,name,grouping,fav\n\
               https://bank.example.test,ada,pw-bank-123,,,Bank,Money,0\n\
               http://sn,,,,alarm code 4321,Alarm,,0\n";
    let data = base64::engine::general_purpose::STANDARD.encode(csv);

    let (s, _, body) = post("/api/v1/vault/import/preview", json!({ "data": data })).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let preview: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(preview["format"], "lastpass_csv");
    assert_eq!(preview["items"].as_array().unwrap().len(), 2);
    assert_eq!(preview["items"][0]["username"], "ada");
    assert_eq!(preview["items"][0]["has_password"], true);
    assert!(!body.contains("pw-bank-123"));

    let (s, _, body) = post("/api/v1/vault/import", json!({ "data": data, "indices": [0, 1] })).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["created"], 2);

    // A second preview knows both are already there.
    let (_, _, body) = post("/api/v1/vault/import/preview", json!({ "data": data })).await;
    let preview: Value = serde_json::from_str(&body).unwrap();
    assert!(
        preview["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["duplicate_of"].is_string())
    );

    // Encrypted exports and unknown files are explained, not guessed.
    let enc = base64::engine::general_purpose::STANDARD.encode(r#"{"encrypted":true,"items":[]}"#);
    let (s, _, body) = post("/api/v1/vault/import/preview", json!({ "data": enc })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("encrypted_export"));

    // Export needs the account password.
    let (s, _, _) = post(
        "/api/v1/vault/export",
        json!({ "format": "csv", "password": "wrong password" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, headers, body) = post(
        "/api/v1/vault/export",
        json!({ "format": "bitwarden_json", "password": "correct horse battery staple" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("bragnan-vault.json")
    );
    let doc: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(doc["encrypted"], false);
    assert_eq!(doc["items"].as_array().unwrap().len(), 2);
    assert!(body.contains("pw-bank-123"));
    assert_eq!(doc["folders"][0]["name"], "money");

    // The exported file imports again (round trip) and is recognised as Bitwarden.
    let again = base64::engine::general_purpose::STANDARD.encode(&body);
    let (_, _, body) = post("/api/v1/vault/import/preview", json!({ "data": again })).await;
    let preview: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(preview["format"], "bitwarden_json");
    assert!(
        preview["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["duplicate_of"].is_string())
    );
}

#[tokio::test]
async fn two_factor_setup_login_and_disable() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let authed = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let now = || time::OffsetDateTime::now_utc().unix_timestamp() as u64;

    // Setting up asks for the password again.
    let (s, _, body) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/two-factor/setup",
            json!({ "password": "nope" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"][0]["field"], "password");
    let (s, _, setup) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/two-factor/setup",
            json!({ "password": "correct horse battery staple" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{setup}");
    assert!(
        setup["uri"]
            .as_str()
            .unwrap()
            .starts_with("otpauth://totp/Bragnan:")
    );
    let totp = bragnan_vault::totp::Totp::parse(setup["secret"].as_str().unwrap()).unwrap();
    let first = totp.code_at(now()).0;
    let (s, _, codes) = call(
        &app,
        authed("POST", "/api/v1/me/two-factor/confirm", json!({ "code": first })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{codes}");
    assert_eq!(codes["codes"].as_array().unwrap().len(), 10);
    let (_, _, status) = call(&app, authed("GET", "/api/v1/me/two-factor", Value::Null)).await;
    assert_eq!(status["enabled"], true);
    assert_eq!(status["recovery_codes_left"], 10);
    let (_, _, me) = call(&app, authed("GET", "/api/v1/me", Value::Null)).await;
    assert_eq!(me["user"]["mfa_enabled"], true, "{me}");

    // The password alone gives a challenge, not a session.
    let login = json!({ "email": "ada@example.test", "password": "correct horse battery staple" });
    let (s, h, body) = call(
        &app,
        json_req("POST", "/api/v1/auth/login", login.clone())
            .body(Body::from(login.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body["status"], "second_factor_required");
    // This device is known to the account from now on (ADR-0278); that opens nothing.
    let set = h.get_all(header::SET_COOKIE).iter();
    let names: Vec<&str> = set.filter_map(|v| v.to_str().ok()?.split('=').next()).collect();
    assert!(names.iter().all(|n| n.starts_with("bragnan_known_")), "{names:?}");
    let challenge = body["challenge"].as_str().unwrap().to_owned();
    let second = |code: Value| {
        let b = json!({ "challenge": challenge, "code": code });
        json_req("POST", "/api/v1/auth/login/second-factor", b.clone())
            .body(Body::from(b.to_string()))
            .unwrap()
    };
    let (s, _, body) = call(&app, second(json!(first))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "replayed code: {body}");
    let (s, h, body) = call(&app, second(json!(totp.code_at(now() + 30).0))).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "authenticated");
    assert!(h.get(header::SET_COOKIE).is_some());
    let (s, _, _) = call(&app, second(json!("123456"))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "a used challenge is gone");

    // Turning it off needs the password and a factor.
    let recovery = codes["codes"][0].as_str().unwrap();
    let (s, _, _) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/two-factor/disable",
            json!({ "password": "correct horse battery staple" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, body) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/two-factor/disable",
            json!({ "password": "correct horse battery staple", "recovery_code": recovery }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    let (_, _, body) = call(
        &app,
        json_req("POST", "/api/v1/auth/login", login.clone())
            .body(Body::from(login.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(body["status"], "authenticated");
}

#[tokio::test]
async fn pairing_with_signed_discovery_and_one_time_codes() {
    use bragnan_identity::pairing::verify_discovery;
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let authed = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap()
    };
    let public = |method: &str, uri: &str, body: Value| {
        json_req(method, uri, body.clone())
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap()
    };

    let (s, _, bad) = call(
        &app,
        authed("POST", "/api/v1/me/pairings", json!({ "kind": "web" })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    let (s, _, created) = call(
        &app,
        authed(
            "POST",
            "/api/v1/me/pairings",
            json!({ "kind": "mobile", "label": "Ada's phone" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    let code = created["code"].as_str().unwrap().to_owned();
    let fingerprint = created["fingerprint"].as_str().unwrap().to_owned();
    let link = created["link"].as_str().unwrap();
    assert!(link.starts_with("bragnan://pair?url=http%3A%2F%2Flocalhost%3A3000&code=bgp_"));
    assert!(link.contains("&fp=SHA256%3A"));

    // The device checks who it is talking to before sending the code.
    let (s, h, disc) = call(&app, public("GET", "/.well-known/bragnan", Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h[header::CACHE_CONTROL].to_str().unwrap().contains("max-age"));
    let (document, signature) = (
        disc["document"].as_str().unwrap(),
        disc["signature"].as_str().unwrap(),
    );
    let doc = verify_discovery(document, signature, &fingerprint).unwrap();
    assert_eq!(doc.api, "http://localhost:3000/api/v1");
    assert!(verify_discovery(document, signature, "SHA256:someone-else").is_err());
    let forged = document.replace("localhost:3000", "evil.example.test");
    assert!(verify_discovery(&forged, signature, &fingerprint).is_err());

    let (s, _, paired) = call(
        &app,
        public(
            "POST",
            "/api/v1/auth/pair",
            json!({ "code": code, "device_name": "Pixel" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{paired}");
    assert_eq!(paired["kind"], "mobile");
    assert_eq!(paired["fingerprint"], fingerprint.as_str());
    assert!(paired["refresh_token"].as_str().unwrap().starts_with("bgr_"));
    let bearer = paired["token"].as_str().unwrap();
    let (s, _, sessions) = call(
        &app,
        Request::get("/api/v1/auth/sessions")
            .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        sessions
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["device_name"] == "Pixel" && d["kind"] == "mobile")
    );

    // A code works once; the web sees it was used.
    let (s, _, _) = call(&app, public("POST", "/api/v1/auth/pair", json!({ "code": code }))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let id = created["pairing"]["id"].as_str().unwrap();
    let (_, _, p) = call(
        &app,
        authed("GET", &format!("/api/v1/me/pairings/{id}"), Value::Null),
    )
    .await;
    assert!(p["consumed_at"].is_string());

    // A cancelled or expired code does nothing.
    let (_, _, other) = call(
        &app,
        authed("POST", "/api/v1/me/pairings", json!({ "kind": "cli" })),
    )
    .await;
    let other_id = other["pairing"]["id"].as_str().unwrap();
    let (s, _, _) = call(
        &app,
        authed("DELETE", &format!("/api/v1/me/pairings/{other_id}"), Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(
        &app,
        public("POST", "/api/v1/auth/pair", json!({ "code": other["code"] })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (_, _, late) = call(
        &app,
        authed("POST", "/api/v1/me/pairings", json!({ "kind": "extension" })),
    )
    .await;
    bragnan_db::sqlx::query("UPDATE device_pairings SET expires_at = now() - interval '1 second'")
        .execute(db.system())
        .await
        .unwrap();
    let (s, _, _) = call(
        &app,
        public("POST", "/api/v1/auth/pair", json!({ "code": late["code"] })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (_, _, list) = call(&app, authed("GET", "/api/v1/me/pairings", Value::Null)).await;
    assert_eq!(
        list.as_array().unwrap().len(),
        1,
        "only the used one is still listed: {list}"
    );
}

/// The value of a cookie set by an answer.
fn set_cookie(headers: &axum::http::HeaderMap, name: &str) -> String {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|c| c.to_str().ok()?.split(';').next()?.split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v.to_owned())
        .unwrap()
}

/// The desktop app (ADR-0143): paired from the browser with a secret of its own, and a window that lives and
/// ends with it.
#[tokio::test]
async fn the_desktop_app_is_paired_and_opens_a_window() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: &str, auth: Vec<(&str, String)>, body: Value| {
        let mut req = json_req(method, uri, body.clone());
        for (name, value) in auth {
            req = req.header(name, value);
        }
        let app = app.clone();
        async move { call(&app, req.body(Body::from(body.to_string())).unwrap()).await }
    };
    let browser = || vec![("cookie", cookie.clone()), ("x-csrf-token", csrf.clone())];
    let bearer = |token: &str| vec![("authorization", format!("Bearer {token}"))];
    let pair = |kind: &'static str| {
        let (send, browser) = (&send, browser());
        async move {
            // SHA-256 of "a secret of the app", in base64url.
            let challenge = "JjkUET1n8myv0QpSYoZKiry9CCgpEKYHGV8F7vnz00Y";
            let (s, _, made) = send(
                "POST",
                "/api/v1/me/pairings",
                browser,
                json!({ "kind": kind, "challenge": challenge }),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED, "{made}");
            for wrong in [json!({}), json!({ "verifier": "another" })] {
                let mut body = wrong;
                body["code"] = made["code"].clone();
                let (s, _, _) = send("POST", "/api/v1/auth/pair", vec![], body).await;
                assert_eq!(s, StatusCode::UNAUTHORIZED);
            }
            let body = json!({ "code": made["code"], "verifier": "a secret of the app" });
            let (s, _, paired) = send("POST", "/api/v1/auth/pair", vec![], body).await;
            assert_eq!((s, paired["kind"].as_str()), (StatusCode::OK, Some(kind)));
            paired["token"].as_str().unwrap().to_owned()
        }
    };

    let (s, _, _) = send(
        "POST",
        "/api/v1/me/pairings",
        browser(),
        json!({ "kind": "desktop", "challenge": "short" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Only the desktop app has a window: neither a phone nor a browser gets a session from another.
    let phone = pair("mobile").await;
    let (s, _, _) = send("POST", "/api/v1/auth/window", bearer(&phone), json!({})).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = send("POST", "/api/v1/auth/window", browser(), json!({})).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let device = pair("desktop").await;
    let open = |device: String| {
        let send = &send;
        async move {
            let auth = vec![("authorization", format!("Bearer {device}"))];
            let (s, headers, _) = send("POST", "/api/v1/auth/window", auth, json!({})).await;
            assert_eq!(s, StatusCode::NO_CONTENT);
            let (session, csrf) = (
                set_cookie(&headers, "bragnan_session"),
                set_cookie(&headers, "bragnan_csrf"),
            );
            vec![
                (
                    "cookie",
                    format!("bragnan_session={session}; bragnan_csrf={csrf}"),
                ),
                ("x-csrf-token", csrf),
            ]
        }
    };
    let first = open(device.clone()).await;
    let window = open(device.clone()).await;
    let (s, _, _) = send("GET", "/api/v1/auth/sessions", first, Value::Null).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "one window at a time");

    // Seen from the window, the device is the one in use, and the window is not one more.
    let (s, _, list) = send("GET", "/api/v1/auth/sessions", window.clone(), Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    let current: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["current"] == true)
        .collect();
    assert_eq!((current.len(), current[0]["kind"].as_str()), (1, Some("desktop")));
    assert_eq!(
        list.as_array().unwrap().len(),
        3,
        "the browser, the phone, the app: {list}"
    );

    // Signing out in the window signs the app out.
    let (s, _, _) = send("POST", "/api/v1/auth/logout", window.clone(), json!({})).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    for gone in [window, bearer(&device)] {
        let (s, _, _) = send("GET", "/api/v1/auth/sessions", gone, Value::Null).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }

    // Closed from another browser, the window closes too.
    let device = pair("desktop").await;
    let window = open(device).await;
    let (_, _, list) = send("GET", "/api/v1/auth/sessions", window.clone(), Value::Null).await;
    let id = list
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["current"] == true)
        .and_then(|d| d["id"].as_str())
        .unwrap()
        .to_owned();
    let (s, _, _) = send(
        "DELETE",
        &format!("/api/v1/auth/sessions/{id}"),
        browser(),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = send("GET", "/api/v1/auth/sessions", window, Value::Null).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn invitations_accounts_roles_and_leaving() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let as_user = |cookie: String, csrf: String| {
        let app = app.clone();
        move |method: &str, uri: &str, body: Value| {
            let req = json_req(method, uri, body.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .body(if body.is_null() {
                    Body::empty()
                } else {
                    Body::from(body.to_string())
                })
                .unwrap();
            let app = app.clone();
            async move { call(&app, req).await }
        }
    };
    let public = |uri: &str, body: Value| {
        json_req("POST", uri, body.clone())
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let ada = as_user(cookie.clone(), csrf.clone());
    let (_, _, ws) = ada(
        "POST",
        "/api/v1/workspaces",
        json!({ "kind": "family", "name": "Home" }),
    )
    .await;
    let home = ws["id"].as_str().unwrap().to_owned();

    // Ada invites Bob into the family workspace; Bob has no account yet.
    let (s, _, inv) = ada(
        "POST",
        "/api/v1/invitations",
        json!({ "email": "Bob@Example.test", "workspace_id": home, "role": "member" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{inv}");
    let link = inv["link"].as_str().unwrap();
    assert!(link.starts_with("http://localhost:3000/invite#token=bgi_"));
    let token = link.split("token=").nth(1).unwrap().to_owned();
    let (s, _, p) = call(
        &app,
        public("/api/v1/invitations/preview", json!({ "token": token })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["email"], "bob@example.test");
    assert_eq!(p["workspace_name"], "Home");
    assert_eq!(p["account_exists"], false);
    let (_, _, sent) = ada("GET", "/api/v1/invitations", Value::Null).await;
    assert_eq!(sent.as_array().unwrap().len(), 1);

    let accept = json!({
        "token": token, "display_name": "Bob", "password": "another long passphrase",
        "locale": "en", "timezone": "UTC"
    });
    let (s, h, body) = call(&app, public("/api/v1/invitations/accept", accept.clone())).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    let (bob_session, bob_csrf) = cookies(&h);
    let bob = as_user(
        format!("bragnan_session={bob_session}; bragnan_csrf={bob_csrf}"),
        bob_csrf.clone(),
    );
    let (_, _, me) = bob("GET", "/api/v1/me", Value::Null).await;
    assert_eq!(me["user"]["email"], "bob@example.test");
    assert!(
        me["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["name"] == "Home" && w["role"] == "member")
    );
    // The link worked once.
    let (s, _, _) = call(&app, public("/api/v1/invitations/accept", accept)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Members see each other; a plain member manages nothing.
    let (_, _, members) = bob("GET", &format!("/api/v1/workspaces/{home}/members"), Value::Null).await;
    assert_eq!(members.as_array().unwrap().len(), 2);
    let ada_id = members[0]["user_id"].as_str().unwrap().to_owned();
    let bob_id = members[1]["user_id"].as_str().unwrap().to_owned();
    let (s, _, _) = bob(
        "POST",
        "/api/v1/invitations",
        json!({ "email": "carol@example.test", "workspace_id": home }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = bob(
        "POST",
        "/api/v1/invitations",
        json!({ "email": "carol@example.test" }),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::FORBIDDEN,
        "only instance administrators invite without a workspace"
    );
    let (s, _, _) = bob(
        "PATCH",
        &format!("/api/v1/workspaces/{home}/members/{ada_id}"),
        json!({ "role": "viewer" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Ada keeps at least one owner and promotes Bob, who can then invite.
    let (s, _, body) = ada(
        "PATCH",
        &format!("/api/v1/workspaces/{home}/members/{ada_id}"),
        json!({ "role": "admin" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (s, _, _) = ada(
        "PATCH",
        &format!("/api/v1/workspaces/{home}/members/{bob_id}"),
        json!({ "role": "admin" }),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = bob(
        "POST",
        "/api/v1/invitations",
        json!({ "email": "carol@example.test", "workspace_id": home }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    // An admin does not touch owners.
    let (s, _, _) = bob(
        "DELETE",
        &format!("/api/v1/workspaces/{home}/members/{ada_id}"),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // An existing account accepts from inside the app; it is never added without accepting.
    let (_, _, team) = ada(
        "POST",
        "/api/v1/workspaces",
        json!({ "kind": "team", "name": "Studio" }),
    )
    .await;
    let studio = team["id"].as_str().unwrap().to_owned();
    let (s, _, inv) = ada(
        "POST",
        "/api/v1/invitations",
        json!({ "email": "bob@example.test", "workspace_id": studio, "role": "viewer" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (_, _, p) = call(
        &app,
        public("/api/v1/invitations/preview", json!({ "token": token })),
    )
    .await;
    assert_eq!(p["account_exists"], true);
    let (s, _, _) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Mallory", "password": "yet another passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "no second account for the same email");
    let (_, _, mine) = bob("GET", "/api/v1/me/invitations", Value::Null).await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["workspace_name"], "Studio");
    // Ada cannot accept Bob's invitation for him.
    let (s, _, _) = ada(
        "POST",
        "/api/v1/me/invitations/accept",
        json!({ "id": mine[0]["id"] }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = bob(
        "POST",
        "/api/v1/me/invitations/accept",
        json!({ "id": mine[0]["id"] }),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, members) = ada(
        "GET",
        &format!("/api/v1/workspaces/{studio}/members"),
        Value::Null,
    )
    .await;
    assert!(
        members
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["email"] == "bob@example.test" && m["role"] == "viewer")
    );

    // Anyone can leave; the last owner cannot.
    let (s, _, _) = bob(
        "DELETE",
        &format!("/api/v1/workspaces/{studio}/members/{bob_id}"),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = ada(
        "DELETE",
        &format!("/api/v1/workspaces/{studio}/members/{ada_id}"),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Revoked invitations stop working.
    let (_, _, inv) = ada(
        "POST",
        "/api/v1/invitations",
        json!({ "email": "dan@example.test" }),
    )
    .await;
    let id = inv["invitation"]["id"].as_str().unwrap();
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (s, _, _) = ada("DELETE", &format!("/api/v1/invitations/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(
        &app,
        public("/api/v1/invitations/preview", json!({ "token": token })),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn subjects_and_reminders_belong_to_their_person() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let as_user = |cookie: String, csrf: String| {
        let app = app.clone();
        move |method: &str, uri: &str, body: Value| {
            let req = json_req(method, uri, body.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .body(if body.is_null() {
                    Body::empty()
                } else {
                    Body::from(body.to_string())
                })
                .unwrap();
            let app = app.clone();
            async move { call(&app, req).await }
        }
    };
    let ada = as_user(cookie, csrf);

    // A message is filed under its subject; the inbox reads one subject at a time. The test goes
    // out only with somewhere to reach: a browser.
    let browser = json!({
        "endpoint": "https://push.example.net/wpush/v2/subjects-token",
        "p256dh": format!("BA{}", "A".repeat(85)), "auth": "AAAAAAAAAAAAAAAAAAAAAA", "label": "Firefox on Linux"
    });
    let (s, _, _) = ada("POST", "/api/v1/notifications/devices", browser).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _, sent) = ada("POST", "/api/v1/notifications/test", json!({})).await;
    assert_eq!(s, StatusCode::CREATED, "{sent}");
    let (s, _, subjects) = ada("GET", "/api/v1/subjects", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{subjects}");
    assert_eq!(subjects.as_array().unwrap().len(), 1);
    let subject = subjects[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(subjects[0]["key"], "general");
    assert_eq!(subjects[0]["unread"], 1);
    assert_eq!(subjects[0]["delivery"], "immediate");
    let (_, _, inbox) = ada(
        "GET",
        &format!("/api/v1/notifications?subject={subject}"),
        Value::Null,
    )
    .await;
    assert_eq!(inbox["items"][0]["subject_id"], subject.as_str());
    let (_, _, none) = ada(
        "GET",
        &format!("/api/v1/notifications?subject={}", uuid::Uuid::now_v7()),
        Value::Null,
    )
    .await;
    assert_eq!(none["items"], json!([]));
    let (s, _, changed) = ada(
        "PATCH",
        &format!("/api/v1/subjects/{subject}"),
        json!({ "delivery": "digest", "digest_hour": 7 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{changed}");
    assert_eq!(
        (changed["delivery"].as_str(), changed["digest_hour"].as_i64()),
        (Some("digest"), Some(7))
    );
    let (s, _, err) = ada(
        "PATCH",
        &format!("/api/v1/subjects/{subject}"),
        json!({ "delivery": "digest", "digest_hour": 24 }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["fields"][0]["code"], "invalid");
    let (s, _, read) = ada("POST", &format!("/api/v1/subjects/{subject}/read"), json!({})).await;
    assert_eq!((s, read["updated"].as_i64()), (StatusCode::OK, Some(1)));

    // A reminder in one sentence's worth of fields.
    let at = (time::OffsetDateTime::now_utc() + time::Duration::days(2))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let (s, _, reminder) = ada(
        "POST",
        "/api/v1/reminders",
        json!({ "text": "Call the bank", "at": at, "repeat": "weekdays" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{reminder}");
    assert_eq!(reminder["repeat"], "weekdays");
    assert!(reminder["next_at"].is_string());
    let reminder_id = reminder["id"].as_str().unwrap().to_owned();
    let (s, _, err) = ada(
        "POST",
        "/api/v1/reminders",
        json!({ "text": " ", "at": "Thursday" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let codes: Vec<(String, String)> = err["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["field"].as_str().unwrap().into(),
                e["code"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert_eq!(
        codes,
        [
            ("text".into(), "required".into()),
            ("at".into(), "invalid".into())
        ]
    );
    // A reminder is not listed with the automations' own fields changed: it keeps its purpose.
    let (_, _, automations) = ada("GET", "/api/v1/automations", Value::Null).await;
    assert_eq!(automations[0]["purpose"], "reminder");
    // The inbox shows where it is from the first reminder on, before it goes off.
    let (_, _, subjects) = ada("GET", "/api/v1/subjects", Value::Null).await;
    let keys: Vec<&str> = subjects
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["general", "reminders"]);

    // Another account sees none of it and cannot change it.
    let (_, _, ws) = ada(
        "POST",
        "/api/v1/workspaces",
        json!({ "kind": "family", "name": "Home" }),
    )
    .await;
    let (_, _, inv) = ada(
        "POST",
        "/api/v1/invitations",
        json!({ "email": "bob@example.test", "workspace_id": ws["id"], "role": "member" }),
    )
    .await;
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let accept = json!({
        "token": token, "display_name": "Bob", "password": "another long passphrase",
        "locale": "en", "timezone": "UTC"
    });
    let (s, h, body) = call(
        &app,
        json_req("POST", "/api/v1/invitations/accept", accept.clone())
            .body(Body::from(accept.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    let (bob_session, bob_csrf) = cookies(&h);
    let bob = as_user(
        format!("bragnan_session={bob_session}; bragnan_csrf={bob_csrf}"),
        bob_csrf.clone(),
    );
    let (_, _, theirs) = bob("GET", "/api/v1/subjects", Value::Null).await;
    assert_eq!(theirs, json!([]));
    let (s, _, _) = bob("GET", &format!("/api/v1/subjects/{subject}"), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = bob(
        "PATCH",
        &format!("/api/v1/subjects/{subject}"),
        json!({ "delivery": "silent" }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = bob("POST", &format!("/api/v1/subjects/{subject}/read"), json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, _, inbox) = bob(
        "GET",
        &format!("/api/v1/notifications?subject={subject}"),
        Value::Null,
    )
    .await;
    assert_eq!(inbox["items"], json!([]));
    let (_, _, reminders) = bob("GET", "/api/v1/reminders", Value::Null).await;
    assert_eq!(reminders, json!([]));
    let (s, _, _) = bob("DELETE", &format!("/api/v1/reminders/{reminder_id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, _, still) = ada("GET", &format!("/api/v1/subjects/{subject}"), Value::Null).await;
    assert_eq!(still["delivery"], "digest");

    let (s, _, _) = ada("DELETE", &format!("/api/v1/reminders/{reminder_id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, mine) = ada("GET", "/api/v1/reminders", Value::Null).await;
    assert_eq!(mine, json!([]));
}

/// The cards told by the next event of their stream.
async fn next_board(body: &mut Body) -> Vec<Value> {
    next_event(body, "board").await
}

/// The next event of this kind of the stream of the cards.
async fn next_event<T: serde::de::DeserializeOwned>(body: &mut Body, kind: &str) -> T {
    let read = async {
        let mut text = String::new();
        while let Some(frame) = body.frame().await {
            if let Ok(data) = frame.unwrap().into_data() {
                text.push_str(std::str::from_utf8(&data).unwrap());
            }
            if let Some(data) = text
                .lines()
                .find_map(|l| l.strip_prefix("data:"))
                .filter(|_| text.ends_with("\n\n"))
            {
                // Another kind, or a line that only keeps the connection open.
                if !text.contains(&format!("event: {kind}\n")) {
                    text.clear();
                    continue;
                }
                return serde_json::from_str(data.trim()).unwrap();
            }
        }
        panic!("the stream ended: {text}");
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), read)
        .await
        .expect("the cards in time")
}

#[tokio::test]
async fn what_changed_is_told_to_whom_it_concerns_and_to_nobody_else() {
    let (app, db) = app().await;
    let (cookie, _) = signed_in(&app, &db).await;
    let mut stream = app
        .clone()
        .oneshot(
            Request::get("/api/v1/runs/board/stream")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .into_body();
    assert_eq!(next_board(&mut stream).await, Vec::<Value>::new());

    let (tenant, me, space): (uuid::Uuid, uuid::Uuid, uuid::Uuid) = sqlx::query_as(
        "SELECT u.tenant_id, u.id, m.workspace_id FROM users u JOIN memberships m ON m.user_id = u.id LIMIT 1",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    let told = |kind: &'static str| {
        let pool = db.system().clone();
        async move {
            let table = uuid::Uuid::new_v4();
            let sql = match kind {
                "tables" => {
                    "INSERT INTO data_tables (id, tenant_id, workspace_id, name, created_by) VALUES ($1, $2, $4, 'Plants', $3)"
                }
                "comments" => {
                    "WITH f AS (INSERT INTO files (id, tenant_id, workspace_id, name, mime, size, sha256)
                       VALUES ($1, $2, $4, 'Trip.md', 'text/markdown', 1, repeat('0', 64)) RETURNING id)
                     INSERT INTO file_comments (id, tenant_id, file_id, author_id, body)
                       SELECT gen_random_uuid(), $2, id, $3, 'Which day?' FROM f"
                }
                "tasks" => {
                    "INSERT INTO tasks (id, tenant_id, workspace_id, title, created_by) VALUES ($1, $2, $4, 'Water them', $3)"
                }
                "health" => {
                    "INSERT INTO health_days (id, tenant_id, user_id, source, day, steps)
                       SELECT $1, $2, $3, 'android', '2027-05-01', 4000 WHERE $4::uuid IS NOT NULL"
                }
                "health again" => {
                    "UPDATE health_days SET steps = 5000 WHERE tenant_id = $2 AND user_id = $3 AND id <> $1 AND $4::uuid IS NOT NULL"
                }
                "goals" => {
                    "INSERT INTO goals (id, tenant_id, workspace_id, user_id, goal, max_turns) VALUES ($1, $2, $4, $3, 'A garden', 3)"
                }
                "memory" => {
                    "INSERT INTO memory_items (id, tenant_id, workspace_id, user_id, layer, content, status, author, content_hash)
                       VALUES ($1, $2, $4, $3, 'semantic', 'Has a garden', 'confirmed', 'user', 'h')"
                }
                // What Bragnan writes for itself: nobody is told.
                "memory read" => {
                    "UPDATE memory_items SET last_used_at = now()
                       WHERE tenant_id = $2 AND user_id = $3 AND workspace_id = $4 AND id <> $1"
                }
                _ => {
                    "INSERT INTO notifications (id, tenant_id, user_id, kind, title) SELECT $1, $2, $3, 'task.reminder', 'Water them' WHERE $4::uuid IS NOT NULL"
                }
            };
            sqlx::query(sql)
                .bind(table)
                .bind(tenant)
                .bind(me)
                .bind(space)
                .execute(&pool)
                .await
                .unwrap();
            table
        }
    };
    // Somebody else's, and a space the person is not in: not a word.
    sqlx::query("SELECT pg_notify('bragnan_changes', 'computers:p:' || gen_random_uuid()), pg_notify('bragnan_changes', 'people:s:' || gen_random_uuid())")
        .execute(db.system())
        .await
        .unwrap();
    told("inbox").await;
    let table = told("tables").await;
    let file = told("comments").await;
    let mut seen = serde_json::Map::new();
    while !["inbox", "tables", "comments", "files"]
        .iter()
        .all(|k| seen.contains_key(*k))
    {
        seen.extend(next_event::<serde_json::Map<String, Value>>(&mut stream, "changed").await);
    }
    // The stream says `all` once when the server has just begun to listen.
    seen.remove("all");
    // The comment came with its file.
    assert_eq!(
        json!(seen),
        json!({ "inbox": [], "tables": [table], "comments": [file], "files": [] })
    );

    for kind in ["tasks", "health", "goals", "memory"] {
        told(kind).await;
        let seen = next_event::<serde_json::Map<String, Value>>(&mut stream, "changed").await;
        assert_eq!(json!(seen), json!({ kind: [] }));
    }
    told("memory read").await;
    told("health again").await;
    let seen = next_event::<serde_json::Map<String, Value>>(&mut stream, "changed").await;
    assert_eq!(json!(seen), json!({ "health": [] }));
}

#[tokio::test]
async fn the_cards_of_the_requests_follow_them() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let send = |method: &str, uri: String, body: Value| {
        json_req(method, &uri, body.clone())
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let get = |uri: String| {
        Request::get(uri)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    };
    let (s, _, _) = call(
        &app,
        Request::get("/api/v1/runs/board").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let res = app
        .clone()
        .oneshot(get("/api/v1/runs/board/stream".into()))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let mut stream = res.into_body();
    assert_eq!(next_board(&mut stream).await, Vec::<Value>::new());

    // Sent from anywhere, it shows up by itself.
    let (_, _, created) = call(
        &app,
        send(
            "POST",
            "/api/v1/runs".into(),
            json!({ "text": "Plan the garden" }),
        ),
    )
    .await;
    let run = created["run"]["id"].as_str().unwrap().to_owned();
    let card = next_board(&mut stream).await.remove(0);
    assert_eq!(
        (&card["run_id"], &card["state"], &card["title"], &card["requests"]),
        (
            &json!(run),
            &json!("queued"),
            &json!("Plan the garden"),
            &json!(1)
        )
    );
    let id = card["id"].as_str().unwrap().to_owned();

    // Not over: it stays.
    let put_away = || send("DELETE", format!("/api/v1/runs/board/{id}"), json!({}));
    let (s, _, b) = call(&app, put_away()).await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    call(
        &app,
        send("POST", format!("/api/v1/runs/{run}/cancel"), json!({})),
    )
    .await;
    assert_eq!(next_board(&mut stream).await[0]["state"], "stopped");
    let (s, _, _) = call(&app, send("POST", format!("/api/v1/runs/{run}/seen"), json!({}))).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, topic) = call(&app, get(format!("/api/v1/runs/{run}/topic"))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(topic["requests"][0]["question"], "Plan the garden");
    let (s, _, _) = call(&app, put_away()).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(next_board(&mut stream).await, Vec::<Value>::new());

    let unknown = uuid::Uuid::new_v4();
    for (method, uri) in [
        ("POST", format!("/api/v1/runs/{unknown}/seen")),
        ("DELETE", format!("/api/v1/runs/board/{unknown}")),
    ] {
        let (s, _, _) = call(&app, send(method, uri.clone(), json!({}))).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{uri}");
    }
}

/// A private conversation is listed for its person only, and nobody else can delete it.
#[tokio::test]
async fn private_requests_belong_to_their_person() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let as_user = |cookie: String, csrf: String| {
        let app = app.clone();
        move |method: &str, uri: &str, body: Value| {
            let req = json_req(method, uri, body.clone())
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .body(if body.is_null() {
                    Body::empty()
                } else {
                    Body::from(body.to_string())
                })
                .unwrap();
            let app = app.clone();
            async move { call(&app, req).await }
        }
    };
    let ada = as_user(cookie, csrf);
    let list = "/api/v1/private-requests";
    let (s, _, _) = call(&app, Request::get(list).body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let mut kept = Vec::new();
    for (text, how) in [
        ("A surprise for Bob", "with_memory"),
        ("Which clinic?", "blank"),
        ("One more", "blank"),
    ] {
        let (s, _, made) = ada("POST", "/api/v1/runs", json!({ "text": text, "private": how })).await;
        assert_eq!(s, StatusCode::CREATED, "{made}");
        assert_eq!(made["run"]["private"], how);
        kept.push(made["run"]["conversation_id"].as_str().unwrap().to_owned());
    }
    let (s, _, mine) = ada("GET", list, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{mine}");
    assert_eq!(mine["conversations"].as_array().unwrap().len(), 3, "{mine}");
    assert_eq!(mine["hours"], 24);

    let (_, _, ws) = ada(
        "POST",
        "/api/v1/workspaces",
        json!({ "kind": "family", "name": "Home" }),
    )
    .await;
    let (_, _, inv) = ada(
        "POST",
        "/api/v1/invitations",
        json!({ "email": "bob@example.test", "workspace_id": ws["id"], "role": "member" }),
    )
    .await;
    let token = inv["link"].as_str().unwrap().split("token=").nth(1).unwrap();
    let accept = json!({
        "token": token, "display_name": "Bob", "password": "another long passphrase",
        "locale": "en", "timezone": "UTC"
    });
    let (s, h, body) = call(
        &app,
        json_req("POST", "/api/v1/invitations/accept", accept.clone())
            .body(Body::from(accept.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    let (session, csrf) = cookies(&h);
    let bob = as_user(format!("bragnan_session={session}; bragnan_csrf={csrf}"), csrf);
    let (_, _, theirs) = bob("GET", list, Value::Null).await;
    assert_eq!(theirs["conversations"], json!([]));
    let (s, _, _) = bob("DELETE", &format!("{list}/{}", kept[0]), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // "Delete all" of somebody else reaches nothing of Ada's either.
    let (s, _, _) = bob("DELETE", list, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, mine) = ada("GET", list, Value::Null).await;
    assert_eq!(mine["conversations"].as_array().unwrap().len(), 3, "{mine}");

    let (s, _, _) = ada("DELETE", &format!("{list}/{}", kept[0]), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, mine) = ada("GET", list, Value::Null).await;
    assert_eq!(mine["conversations"].as_array().unwrap().len(), 2, "{mine}");
    let (s, _, _) = ada("DELETE", list, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, mine) = ada("GET", list, Value::Null).await;
    assert_eq!(mine["conversations"], json!([]));
}

#[tokio::test]
async fn people_make_arrangements_of_their_own() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let ada = |method: &'static str, path: &str, body: Value| {
        let sent = json_req(method, path, body.clone())
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let app = app.clone();
        async move { call(&app, sent).await }
    };
    let mine = "/api/v1/me/layouts";
    let (s, _, one) = ada(
        "POST",
        mine,
        json!({ "name": " Evening  reading ", "settings": "list=left,flow=thread" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{one}");
    assert_eq!(one["name"], "Evening reading");
    let settings = one["settings"].as_str().unwrap();
    assert!(
        settings.starts_with("flow=thread,list=left,sphere=above,"),
        "{settings}"
    );

    // The same settings in another order: refused, and it says which one has them.
    let again = json!({ "name": "Another", "settings": "flow=thread,list=left,fit=whole" });
    let (s, _, refused) = ada("POST", mine, again).await;
    assert_eq!(s, StatusCode::CONFLICT, "{refused}");
    assert!(refused.to_string().contains("Evening reading"), "{refused}");
    for (name, settings) in [
        ("evening READING", "list=right"),
        ("Two", "list=nowhere"),
        (" ", "list=right"),
    ] {
        let (s, _, refused) = ada("POST", mine, json!({ "name": name, "settings": settings })).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    }

    let choice = format!("own:{}", one["id"].as_str().unwrap());
    let choose = |layout: &str| json!({ "preferences": { "layout": layout, "layout_phone": layout } });
    let (s, _, me) = ada("PATCH", "/api/v1/me", choose(&choice)).await;
    assert_eq!(s, StatusCode::OK, "{me}");
    assert_eq!(me["user"]["preferences"]["layout"], choice);
    assert_eq!(me["layouts"][0]["name"], "Evening reading");
    let nobody = format!("own:{}", uuid::Uuid::nil());
    for wrong in [nobody.as_str(), "own:1", "made:list=left"] {
        let (s, _, refused) = ada("PATCH", "/api/v1/me", choose(wrong)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{wrong}: {refused}");
    }

    let path = format!("{mine}/{}", one["id"].as_str().unwrap());
    let (s, _, changed) = ada(
        "PUT",
        &path,
        json!({ "name": "Morning", "settings": "list=right" }),
    )
    .await;
    assert_eq!(
        (s, &changed["name"]),
        (StatusCode::OK, &json!("Morning")),
        "{changed}"
    );

    // Deleted: where it was chosen, the one of the instance is back.
    let (s, _, _) = ada("DELETE", &path, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, me) = ada("GET", "/api/v1/me", Value::Null).await;
    assert_eq!(me["layouts"], json!([]));
    let chosen = &me["user"]["preferences"];
    assert_eq!(
        (&chosen["layout"], &chosen["layout_phone"]),
        (&json!("instance"), &json!("same"))
    );
    let (s, _, _) = ada("DELETE", &path, Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn people_arrange_pages_of_their_own() {
    let (app, db) = app().await;
    let (cookie, csrf) = signed_in(&app, &db).await;
    let ada = |method: &'static str, path: &str, body: Value| {
        let sent = json_req(method, path, body.clone())
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let app = app.clone();
        async move { call(&app, sent).await }
    };
    let all = "/api/v1/pages";
    let looks = json!({ "name": " My  day ", "icon": "home", "colour": "teal", "start": "day" });
    let (s, _, page) = ada("POST", all, looks).await;
    assert_eq!(s, StatusCode::CREATED, "{page}");
    assert_eq!(
        (&page["name"], &page["colour"]),
        (&json!("My day"), &json!("teal"))
    );
    // What the instance does not have is left out of it.
    let begun = page["tiles"].as_array().unwrap().len();
    assert!(begun >= 7, "{page}");
    for wrong in [
        json!({ "name": " " }),
        json!({ "name": "Two", "colour": "mud" }),
        json!({ "name": "Two", "start": "nowhere" }),
    ] {
        let (s, _, refused) = ada("POST", all, wrong).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    }

    let one = format!("{all}/{}", page["id"].as_str().unwrap());
    let tiles = format!("{one}/tiles");
    // Its inbox is there already, a table must exist, and words are needed where there is nothing else.
    for wrong in [
        json!({ "kind": "inbox" }),
        json!({ "kind": "nothing" }),
        json!({ "kind": "table", "config": { "table_id": uuid::Uuid::nil() } }),
        json!({ "kind": "answer", "config": { "text": " " } }),
        json!({ "kind": "clock", "config": { "zone": "Mars/Base" } }),
    ] {
        let (s, _, refused) = ada("POST", &tiles, wrong.clone()).await;
        assert!(s.is_client_error(), "{wrong}: {refused}");
    }
    // What each of the others needs is looked at, and only that is kept.
    for wrong in [
        json!({ "kind": "weather", "config": { "place": "Lyon" } }),
        json!({ "kind": "weather", "config": { "place": "Lyon", "lat": 95, "lon": 4 } }),
        json!({ "kind": "links", "config": { "links": [] } }),
        json!({ "kind": "links", "config": { "links": [{ "url": "javascript:alert(1)" }] } }),
        json!({ "kind": "links", "config": { "links": [{ "url": "https://ada:secret@example.com" }] } }),
        json!({ "kind": "countdown", "config": { "day": "2027-02-30" } }),
        json!({ "kind": "timer", "config": { "minutes": 0 } }),
        json!({ "kind": "clock", "config": { "symbol": "<svg>" } }),
        json!({ "kind": "tasks", "config": { "when": "yesterday" } }),
        json!({ "kind": "currencies", "config": { "currency": "EUR", "into": ["EUR"] } }),
        json!({ "kind": "currencies", "config": { "currency": "EUR", "into": ["XXX"] } }),
        json!({ "kind": "currencies", "config": { "into": ["USD"], "amount": -1 } }),
        json!({ "kind": "image", "config": { "file_id": uuid::Uuid::nil() } }),
        json!({ "kind": "file", "config": {} }),
        json!({ "kind": "file", "config": { "folder_id": uuid::Uuid::nil() } }),
        json!({ "kind": "folder", "config": { "folder_id": uuid::Uuid::nil() } }),
    ] {
        let (s, _, refused) = ada("POST", &tiles, wrong.clone()).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{wrong}: {refused}");
    }
    for (kind, said, kept) in [
        (
            "weather",
            json!({ "place": "Lyon", "lat": 45.74, "lon": 4.84, "other": 1 }),
            json!({ "place": "Lyon", "lat": 45.74, "lon": 4.84 }),
        ),
        (
            "links",
            json!({ "links": [{ "url": "https://example.com", "other": 1 }] }),
            json!({ "links": [{ "name": "example.com", "url": "https://example.com/" }] }),
        ),
        (
            "countdown",
            json!({ "day": "2027-07-14" }),
            json!({ "day": "2027-07-14" }),
        ),
        ("timer", json!({}), json!({ "minutes": 25 })),
        // A symbol before the figure, or none.
        (
            "timer",
            json!({ "minutes": 5, "symbol": "coffee" }),
            json!({ "minutes": 5, "symbol": "coffee" }),
        ),
        (
            "countdown",
            json!({ "day": "2027-07-14", "symbol": "usual" }),
            json!({ "day": "2027-07-14", "symbol": "usual" }),
        ),
        (
            "timer",
            json!({ "minutes": 5, "symbol": "" }),
            json!({ "minutes": 5 }),
        ),
        (
            "currencies",
            json!({ "currency": "USD", "into": ["EUR", "USD", "JPY", "EUR"], "amount": 40 }),
            json!({ "currency": "USD", "into": ["EUR", "JPY"], "amount": 40.0 }),
        ),
        ("folder", json!({ "last": true }), json!({ "last": true })),
        // Only what is for some days.
        (
            "tasks",
            json!({ "when": "today", "days": 3 }),
            json!({ "when": "today" }),
        ),
        (
            "agenda",
            json!({ "when": "tomorrow" }),
            json!({ "when": "tomorrow" }),
        ),
    ] {
        let (s, _, page) = ada("POST", &tiles, json!({ "kind": kind, "config": said })).await;
        assert_eq!(s, StatusCode::CREATED, "{page}");
        let made = page["tiles"]
            .as_array()
            .unwrap()
            .iter()
            .rfind(|t| t["kind"] == kind)
            .unwrap();
        assert_eq!(made["config"], kept);
        let made = format!("{tiles}/{}", made["id"].as_str().unwrap());
        let (s, _, _) = ada("DELETE", &made, Value::Null).await;
        assert_eq!(s, StatusCode::OK);
    }

    let long = "word ".repeat(200);
    let note = json!({ "kind": "note", "config": { "text": long, "other": 1 } });
    let (s, _, page) = ada("POST", &tiles, note).await;
    assert_eq!(s, StatusCode::CREATED, "{page}");
    let held = page["tiles"].as_array().unwrap().clone();
    let note = held.iter().find(|t| t["kind"] == "note").unwrap();
    assert_eq!(note["config"], json!({ "text": long.trim() }));
    // The list only has its first words.
    let (_, _, listed) = ada("GET", all, Value::Null).await;
    let listed = listed[0]["tiles"].as_array().unwrap();
    let short = listed.iter().find(|t| t["kind"] == "note").unwrap();
    assert_eq!(short["config"]["text"].as_str().unwrap().len(), 280);

    // Where they go is said for all of them, and none covers another.
    let place = |t: &Value, y: i64| json!({ "id": t["id"], "x": 0, "y": y, "w": 12, "h": 6 });
    let places: Vec<Value> = held.iter().zip(0..).map(|(t, i)| place(t, i * 6)).collect();
    let put = format!("{one}/places");
    let (s, _, page) = ada("PUT", &put, json!({ "places": places })).await;
    assert_eq!(s, StatusCode::OK, "{page}");
    assert_eq!(
        (&page["tiles"][1]["y"], &page["tiles"][1]["w"]),
        (&json!(6), &json!(12))
    );
    let (s, _, refused) = ada("PUT", &put, json!({ "places": places[1..] })).await;
    assert_eq!(s, StatusCode::CONFLICT, "{refused}");
    let over: Vec<Value> = held.iter().map(|t| place(t, 0)).collect();
    let (s, _, refused) = ada("PUT", &put, json!({ "places": over })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // A tile is changed, then taken away; so is the page.
    let tile = format!("{tiles}/{}", note["id"].as_str().unwrap());
    let (s, _, page) = ada("PATCH", &tile, json!({ "title": "Boxes", "colour": "red" })).await;
    assert_eq!(s, StatusCode::OK, "{page}");
    assert!(
        page["tiles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["title"] == "Boxes"),
        "{page}"
    );
    let (s, _, page) = ada("DELETE", &tile, Value::Null).await;
    assert_eq!(
        (s, page["tiles"].as_array().unwrap().len()),
        (StatusCode::OK, begun),
        "{page}"
    );
    let (s, _, _) = ada("DELETE", &one, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = ada("GET", &one, Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
