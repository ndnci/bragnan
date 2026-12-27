// cspell:ignore Cthe
//! Linked notes and comments (ADR-0218) through the API, between two people of one space, and refused while the feature is off.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::{Envelope, Keyring};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const JSON: &str = "application/json";

struct Who {
    session: String,
    csrf: String,
}

impl Who {
    fn from(h: &HeaderMap) -> Self {
        let cookie = |name: &str| {
            h.get_all(header::SET_COOKIE)
                .iter()
                .find_map(|v| {
                    let pair = v.to_str().ok()?.split(';').next()?;
                    pair.strip_prefix(&format!("{name}=")).map(str::to_owned)
                })
                .unwrap()
        };
        Who {
            session: cookie("bragnan_session"),
            csrf: cookie("bragnan_csrf"),
        }
    }
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn send(app: &Router, w: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, JSON)
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
        )
        .header("x-csrf-token", &w.csrf)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let (s, _, v) = call(app, req).await;
    (s, v)
}

/// Ada, who set the instance up, Bob, whom she invited, and the space they share.
async fn instance(on: bool) -> (Router, Who, Who, String) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-notes-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_FEATURE_LINKED_NOTES" => Some(if on { "on" } else { "off" }.into()),
        _ => None,
    })
    .expect("config");
    let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let public = |uri: &str, body: Value| {
        Request::post(uri)
            .header(header::CONTENT_TYPE, JSON)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let setup = json!({ "token": token.expose(), "email": "ada@example.test",
                        "password": "correct horse battery staple", "display_name": "Ada", "locale": "en",
                        "timezone": "Europe/Paris" });
    let (_, h, _) = call(&app, public("/api/v1/setup/bootstrap", setup)).await;
    let ada = Who::from(&h);
    let home = json!({ "kind": "family", "name": "Home" });
    let (_, home) = send(&app, &ada, "POST", "/api/v1/workspaces", home).await;
    let bob = json!({ "email": "bob@example.test", "workspace_id": home["id"], "role": "member" });
    let (_, invited) = send(&app, &ada, "POST", "/api/v1/invitations", bob).await;
    let link = invited["link"].as_str().unwrap();
    let accept = json!({ "token": link.split("token=").nth(1).unwrap(), "display_name": "Bob",
                         "password": "another long passphrase", "locale": "en", "timezone": "UTC" });
    let (_, h, _) = call(&app, public("/api/v1/invitations/accept", accept)).await;
    let home = home["id"].as_str().unwrap().to_owned();
    (app, ada, Who::from(&h), home)
}

/// Writes a file of the space.
async fn write(app: &Router, w: &Who, space: &str, name: &str, text: &str) -> String {
    let req = Request::post(format!("/api/v1/files/upload?name={name}&workspace_id={space}"))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
        )
        .header("x-csrf-token", &w.csrf)
        .body(Body::from(text.to_owned()))
        .unwrap();
    let (s, _, v) = call(app, req).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn two_people_follow_the_links_and_comment() {
    let (app, ada, bob, home) = instance(true).await;
    let trip = write(&app, &ada, &home, "Trip.md", "See [[Budget]] and [[Hotel]]").await;
    let budget = write(&app, &ada, &home, "Budget.md", "300").await;

    let (s, v) = send(
        &app,
        &bob,
        "GET",
        &format!("/api/v1/files/{trip}/notes"),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (&v["names"][0]["file"]["id"], &v["names"][1]["file"]),
        (&json!(budget), &Value::Null),
        "{v}"
    );
    let (_, v) = send(
        &app,
        &bob,
        "GET",
        &format!("/api/v1/files/{budget}/notes"),
        Value::Null,
    )
    .await;
    assert_eq!(v["from"][0]["id"], json!(trip));
    let follow = format!("/api/v1/files/{trip}/notes/follow?name=budget%7Cthe%20money");
    let (_, v) = send(&app, &bob, "GET", &follow, Value::Null).await;
    assert_eq!(v["file"]["id"], json!(budget));

    let comments = format!("/api/v1/files/{trip}/comments");
    let new = json!({ "body": "Which hotel?", "quote": "Hotel" });
    let (s, first) = send(&app, &bob, "POST", &comments, new).await;
    assert_eq!(s, StatusCode::CREATED, "{first}");
    let answer = json!({ "body": "The one by the river", "parent_id": first["id"] });
    assert_eq!(
        send(&app, &ada, "POST", &comments, answer).await.0,
        StatusCode::CREATED
    );
    let (s, v) = send(&app, &ada, "POST", &comments, json!({ "body": " " })).await;
    assert_eq!(
        (s, &v["fields"][0]["field"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("body"))
    );
    let one = format!("/api/v1/files/comments/{}", first["id"].as_str().unwrap());
    let (s, v) = send(&app, &ada, "PATCH", &one, json!({ "resolved": true })).await;
    assert_eq!(
        (s, &v["resolved_by"], &v["mine"]),
        (StatusCode::OK, &json!("Ada"), &json!(false))
    );
    assert_eq!(
        send(&app, &ada, "DELETE", &one, Value::Null).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&app, &bob, "DELETE", &one, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(send(&app, &ada, "GET", &comments, Value::Null).await.1, json!([]));
}

#[tokio::test]
async fn nothing_is_shown_nor_written_while_it_is_off() {
    let (app, ada, _, home) = instance(false).await;
    let trip = write(&app, &ada, &home, "Trip.md", "See [[Budget]]").await;
    for what in ["notes", "notes/follow?name=Budget", "comments"] {
        let (s, v) = send(
            &app,
            &ada,
            "GET",
            &format!("/api/v1/files/{trip}/{what}"),
            Value::Null,
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{what} {v}");
    }
    let comments = format!("/api/v1/files/{trip}/comments");
    let (s, _) = send(&app, &ada, "POST", &comments, json!({ "body": "Hello" })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}
