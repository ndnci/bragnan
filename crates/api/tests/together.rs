// cspell:ignore AAAB
//! Writing together (ADR-0219) through the API: what one sends is heard by the other, and nobody enters while the feature is off.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::{Envelope, Keyring};
use futures_util::StreamExt;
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
    let storage = std::env::temp_dir().join(format!("bragnan-rooms-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_FEATURE_WRITE_TOGETHER" => Some(if on { "on" } else { "off" }.into()),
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

/// The events of a room as they come: each one's name and data.
struct Listening {
    body: axum::body::BodyDataStream,
    text: String,
}

impl Listening {
    async fn to(app: &Router, w: &Who, room: &str, after: i64) -> Listening {
        let req = Request::get(format!("/api/v1/files/together/{room}/events?after={after}"))
            .header(header::COOKIE, format!("bragnan_session={}", w.session))
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        Listening {
            body: res.into_body().into_data_stream(),
            text: String::new(),
        }
    }

    /// The one that comes, comments left out.
    async fn hears(&mut self) -> (String, Value) {
        loop {
            while let Some((one, rest)) = self.text.split_once("\n\n") {
                let (one, rest) = (one.to_owned(), rest.to_owned());
                self.text = rest;
                let field = |name: &str| {
                    one.lines()
                        .find_map(|l| l.strip_prefix(name))
                        .map(|v| v.trim().to_owned())
                };
                if let (Some(event), Some(data)) = (field("event:"), field("data:")) {
                    return (event, serde_json::from_str(&data).unwrap());
                }
            }
            let piece = tokio::time::timeout(std::time::Duration::from_secs(20), self.body.next())
                .await
                .expect("an event");
            let piece = piece.expect("the stream goes on").unwrap();
            self.text.push_str(std::str::from_utf8(&piece).unwrap());
        }
    }
}

#[tokio::test]
async fn what_one_sends_is_heard_by_the_other() {
    let (app, ada, bob, home) = instance(true).await;
    let trip = write(&app, &ada, &home, "Trip.md", "One").await;
    let enter = format!("/api/v1/files/{trip}/together");
    // "one" and "two" in base64: the server does not read them.
    let (s, room) = send(
        &app,
        &ada,
        "POST",
        &enter,
        json!({ "version": 1, "seed": "b25l" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{room}");
    let id = room["id"].as_str().unwrap();
    let (_, his) = send(
        &app,
        &bob,
        "POST",
        &enter,
        json!({ "version": 1, "seed": "eHh4" }),
    )
    .await;
    assert_eq!(his["id"], room["id"]);

    let mut bobs = Listening::to(&app, &bob, id, 0).await;
    assert_eq!(
        bobs.hears().await,
        ("change".into(), json!({ "seq": 1, "data": "b25l" }))
    );
    let at = |what: &str| format!("/api/v1/files/together/{id}/{what}");
    let (s, v) = send(&app, &ada, "POST", &at("changes"), json!({ "data": "dHdv" })).await;
    assert_eq!((s, &v["seq"]), (StatusCode::OK, &json!(2)));
    assert_eq!(
        bobs.hears().await,
        ("change".into(), json!({ "seq": 2, "data": "dHdv" }))
    );
    let here = json!({ "client": "tab-1", "at": "AAAB" });
    send(&app, &ada, "POST", &at("here"), here).await;
    let (event, who) = bobs.hears().await;
    assert_eq!(
        (event.as_str(), &who["name"], &who["at"], &who["gone"]),
        ("here", &json!("Ada"), &json!("AAAB"), &json!(false))
    );
    let saved = json!({ "version": 1, "seq": 2 });
    assert_eq!(
        send(&app, &ada, "POST", &at("saved"), saved.clone()).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(bobs.hears().await, ("saved".into(), saved));

    // Whoever comes back has only what they missed.
    let mut again = Listening::to(&app, &bob, id, 1).await;
    assert_eq!(again.hears().await.1["seq"], 2);

    // Somebody starts over: the room is over for everyone.
    let over = json!({ "version": 1, "seed": "b25l", "replaces": id });
    let (_, other) = send(&app, &ada, "POST", &enter, over).await;
    assert_ne!(other["id"], room["id"]);
    assert_eq!(bobs.hears().await.0, "over");
    assert_eq!(
        send(&app, &bob, "POST", &at("changes"), json!({ "data": "dHdv" }))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (s, _) = send(
        &app,
        &bob,
        "POST",
        &enter,
        json!({ "version": 1, "seed": "not base64" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn nobody_enters_while_it_is_off() {
    let (app, ada, _, home) = instance(false).await;
    let trip = write(&app, &ada, &home, "Trip.md", "One").await;
    let enter = format!("/api/v1/files/{trip}/together");
    let (s, _) = send(
        &app,
        &ada,
        "POST",
        &enter,
        json!({ "version": 1, "seed": "b25l" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}
