//! A terminal of the server (ADR-0263): only administrators of the server, only from a window in front of them, only when
//! the feature is on; the manager alone decides on the code; what is opened is recorded and told.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::extract::Path;
use axum::response::IntoResponse;
use axum::{Json, Router, body::Body, routing::get as get_route, routing::post as post_route};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const MANAGER_TOKEN: &str = "a-manager-token-of-at-least-thirty-two-characters";
const AT: &str = "/api/v1/admin/terminal";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

fn cookies(headers: &HeaderMap) -> (String, String) {
    let get = |name: &str| {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|v| {
                let pair = v.to_str().ok()?.split(';').next()?;
                pair.strip_prefix(&format!("{name}="))
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            })
            .unwrap()
    };
    (get("bragnan_session"), get("bragnan_csrf"))
}

fn req(method: &str, uri: &str, who: &(String, String), body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap()
}

async fn json_of(app: &Router, r: Request<Body>) -> (StatusCode, Value) {
    let (s, _, body) = call(app, r).await;
    (s, serde_json::from_str(&body).unwrap_or(Value::Null))
}

/// What reached the manager: the way, the session that asks and what was given.
type Heard = Arc<Mutex<Vec<(String, String, String)>>>;

/// A manager whose only code is 123456, and whose terminal shows one line and ends.
async fn stand_in_manager() -> (String, Heard, Uuid) {
    let heard: Heard = Arc::default();
    let id = Uuid::now_v7();
    let owner = |h: &HeaderMap| {
        h.get("x-bragnan-session")
            .map_or("", |v| v.to_str().unwrap())
            .to_owned()
    };
    let (opened, typed, sized, closed) = (heard.clone(), heard.clone(), heard.clone(), heard.clone());
    let (asked, sent) = (heard.clone(), heard.clone());
    let app = Router::new()
        .route(
            "/v1/terminal",
            get_route(move |h: HeaderMap, uri: http::Uri| async move {
                // Good once it was given, for who gave it.
                let given =
                    asked.lock().unwrap().iter().any(|(way, who, what)| {
                        way == "open" && *who == owner(&h) && what.contains("123456")
                    });
                let keep: u64 = uri
                    .query()
                    .unwrap()
                    .strip_prefix("keep=")
                    .unwrap()
                    .parse()
                    .unwrap();
                let trusted = if given { keep } else { 0 };
                Json(json!({ "can": "ready", "wait": 0, "trusted": trusted, "folder": "/opt/bragnan" }))
            })
            .post(move |Json(asked): Json<Value>| async move {
                let owner = asked["owner"].as_str().unwrap().to_owned();
                opened
                    .lock()
                    .unwrap()
                    .push(("open".into(), owner, asked.to_string()));
                if asked["code"] == "123456" {
                    (StatusCode::CREATED, Json(json!({ "id": id })))
                } else if asked["code"] == "" {
                    (StatusCode::CONFLICT, Json(json!({ "why": "code_needed" })))
                } else {
                    (StatusCode::CONFLICT, Json(json!({ "why": "wrong_code" })))
                }
            }),
        )
        .route(
            "/v1/terminal/{id}",
            get_route(|| async {
                (
                    [(header::CONTENT_TYPE, "text/event-stream")],
                    "id: 5\nevent: text\ndata: aGVsbG8=\n\nevent: end\ndata: left\n\n",
                )
                    .into_response()
            })
            .delete(move |h: HeaderMap| async move {
                closed
                    .lock()
                    .unwrap()
                    .push(("close".into(), owner(&h), String::new()));
                StatusCode::NO_CONTENT
            }),
        )
        .route(
            "/v1/terminal/{id}/typed",
            post_route(
                move |Path(_): Path<Uuid>, h: HeaderMap, text: String| async move {
                    typed.lock().unwrap().push(("typed".into(), owner(&h), text));
                    StatusCode::NO_CONTENT
                },
            ),
        )
        .route(
            "/v1/terminal/{id}/files",
            post_route(move |h: HeaderMap, uri: http::Uri, text: String| async move {
                let what = uri.query().unwrap().to_owned();
                sent.lock()
                    .unwrap()
                    .push(("file".into(), owner(&h), format!("{what} {text}")));
                if what.contains("full") {
                    (StatusCode::CONFLICT, Json(json!({ "lost": "no_room" })))
                } else {
                    let got = json!({ "path": "/root/my notes.txt", "landed": "here" });
                    (StatusCode::CREATED, Json(got))
                }
            }),
        )
        .route(
            "/v1/terminal/{id}/size",
            post_route(move |h: HeaderMap, Json(to): Json<Value>| async move {
                sized
                    .lock()
                    .unwrap()
                    .push(("size".into(), owner(&h), to.to_string()));
                StatusCode::NO_CONTENT
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), heard, id)
}

async fn instance(manager: Option<String>, on: bool) -> (bragnan_db::Db, Router, (String, String)) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-terminal-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_FEATURE_SERVER_TERMINAL" => on.then(|| "on".into()),
        "BRAGNAN_MANAGER_URL" => manager.clone(),
        "BRAGNAN_MANAGER_TOKEN" if manager.is_some() => Some(MANAGER_TOKEN.into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let first = json!({ "token": token.expose(), "email": "ada@example.test", "password": "correct horse battery staple",
                        "display_name": "Ada", "locale": "en", "timezone": "UTC" });
    let made = Request::post("/api/v1/setup/bootstrap")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(first.to_string()))
        .unwrap();
    let (_, h, _) = call(&app, made).await;
    let ada = cookies(&h);
    (db, app, ada)
}

fn with(code: &str) -> Value {
    json!({ "code": code, "cols": 100, "rows": 30 })
}

#[tokio::test]
async fn it_is_off_until_it_is_turned_on_and_says_what_is_missing() {
    let (url, heard, id) = stand_in_manager().await;
    let (_, app, ada) = instance(Some(url), false).await;
    let (s, v) = json_of(&app, req("GET", AT, &ada, Value::Null)).await;
    assert_eq!((s, &v["state"]), (StatusCode::OK, &json!("off")), "{v}");
    let (s, _) = json_of(&app, req("POST", AT, &ada, with("123456"))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let typed = json!({ "text": "ls\r" });
    let (s, _) = json_of(&app, req("POST", &format!("{AT}/{id}/typed"), &ada, typed)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(heard.lock().unwrap().is_empty(), "the manager hears of nothing");

    let (_, app, ada) = instance(None, true).await;
    let (_, v) = json_of(&app, req("GET", AT, &ada, Value::Null)).await;
    assert_eq!(v["state"], "no_manager");
    // Nothing listens there any more.
    let (_, app, ada) = instance(Some("http://127.0.0.1:9".into()), true).await;
    let (_, v) = json_of(&app, req("GET", AT, &ada, Value::Null)).await;
    assert_eq!(v["state"], "silent");
}

#[tokio::test]
async fn the_manager_decides_on_the_code_and_what_is_opened_is_told() {
    let (url, heard, id) = stand_in_manager().await;
    let (db, app, ada) = instance(Some(url), true).await;
    let (_, v0) = json_of(&app, req("GET", AT, &ada, Value::Null)).await;
    assert_eq!(
        (&v0["state"], &v0["folder"]),
        (&json!("ready"), &json!("/opt/bragnan"))
    );

    let (s, v) = json_of(&app, req("POST", AT, &ada, with("000000"))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["field"], "code");
    assert_eq!((&v0["trusted"], &v0["code_minutes"]), (&json!(0), &json!(60)));
    let none = json!({ "cols": 100, "rows": 30 });
    let (s, v) = json_of(&app, req("POST", AT, &ada, none)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "required");
    let (s, v) = json_of(&app, req("POST", AT, &ada, with("123456"))).await;
    assert_eq!((s, &v["id"]), (StatusCode::CREATED, &json!(id)), "{v}");

    let (_, v) = json_of(&app, req("GET", AT, &ada, Value::Null)).await;
    assert_eq!(v["trusted"], 3600, "no other code for an hour: {v}");

    let one = format!("{AT}/{id}");
    let typed = json!({ "text": "ls -l\r" });
    let (s, _) = json_of(&app, req("POST", &format!("{one}/typed"), &ada, typed)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let long = json!({ "text": "a".repeat(64 * 1024 + 1) });
    let (s, _) = json_of(&app, req("POST", &format!("{one}/typed"), &ada, long)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let size = json!({ "cols": 80, "rows": 20 });
    let (s, _) = json_of(&app, req("POST", &format!("{one}/size"), &ada, size)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let file = |name: &str| {
        let mut r = req(
            "POST",
            &format!("{one}/files?name={name}&size=5&place=here"),
            &ada,
            Value::Null,
        );
        *r.body_mut() = Body::from("hello");
        r
    };
    let (s, v) = json_of(&app, file("my%20notes.txt")).await;
    assert_eq!(
        (s, &v["path"]),
        (StatusCode::CREATED, &json!("/root/my notes.txt")),
        "{v}"
    );
    let (s, v) = json_of(&app, file("full.iso")).await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::CONFLICT, &json!("no_room")),
        "{v}"
    );
    let (s, _, shown) = call(&app, req("GET", &format!("{one}/shown"), &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        shown.contains("data: aGVsbG8=") && shown.contains("id: 5"),
        "{shown}"
    );
    assert!(shown.contains("event: end\ndata: left"), "{shown}");
    let (s, _) = json_of(&app, req("DELETE", &one, &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    let heard = heard.lock().unwrap().clone();
    let ways: Vec<&str> = heard.iter().map(|(way, _, _)| way.as_str()).collect();
    assert_eq!(
        ways,
        ["open", "open", "open", "typed", "size", "file", "file", "close"]
    );
    assert_eq!(heard[3].2, "ls -l\r");
    assert_eq!(
        heard[5].2,
        "who=ada%40example.test&name=my+notes.txt&size=5&place=here hello"
    );
    let session: Uuid = sqlx::query_scalar("SELECT id FROM sessions")
        .fetch_one(db.system())
        .await
        .unwrap();
    for (way, owner, _) in &heard {
        assert_eq!(owner, &session.to_string(), "{way}");
    }

    let kept: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT action, outcome, metadata::text FROM audit_log WHERE action LIKE 'admin.terminal.%' ORDER BY id",
    )
    .fetch_all(db.system())
    .await
    .unwrap();
    let said: Vec<(&str, &str)> = kept.iter().map(|(a, o, _)| (a.as_str(), o.as_str())).collect();
    assert_eq!(
        said,
        [
            ("admin.terminal.open", "failure"),
            ("admin.terminal.open", "success"),
            ("admin.terminal.file", "success"),
            ("admin.terminal.close", "success"),
        ]
    );
    assert!(
        kept.iter()
            .all(|(_, _, m)| !m.contains("ls -l") && !m.contains("123456")),
        "neither what was typed nor a code: {kept:?}"
    );
    let told: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications WHERE kind = 'instance.terminal'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(told, 1);
}

#[tokio::test]
async fn a_program_with_a_token_never_opens_one() {
    let (url, heard, _) = stand_in_manager().await;
    let (db, app, ada) = instance(Some(url), true).await;
    // The same person, from a terminal client: nothing shows that they are there.
    sqlx::query("UPDATE sessions SET kind = 'cli'")
        .execute(db.system())
        .await
        .unwrap();
    let (s, _) = json_of(&app, req("POST", AT, &ada, with("123456"))).await;
    assert_ne!(s, StatusCode::CREATED);
    assert!(heard.lock().unwrap().is_empty());
}
