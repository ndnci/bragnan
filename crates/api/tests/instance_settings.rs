//! The settings of the instance changed in the app (ADR-0083), through the API: administrators
//! only, checked before they are saved and against the service they name, secrets sealed and never
//! returned, the environment first, the password again for what is sensitive, and a change taken up
//! at once by every process, without a restart.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::{Form, Json, Router, body::Body, extract::Path, routing};
use bragnan_api::{AppState, live::Live};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, sqlx};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_settings::Environment;
use bragnan_vault::{Envelope, Keyring};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

const ALL: &str = "/api/v1/admin/settings";

struct Who {
    session: String,
    csrf: String,
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, http::HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or_default(),
    )
}

fn public(uri: &str, body: &Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn ask(app: &Router, who: &Who, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.session, who.csrf),
        )
        .header("x-csrf-token", &who.csrf)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let (status, _, body) = call(app, req).await;
    (status, body)
}

fn signed_in(headers: &http::HeaderMap) -> Who {
    let get = |name: &str| {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next()?.split_once('='))
            .find(|(n, v)| *n == name && !v.is_empty())
            .map(|(_, v)| v.to_owned())
            .unwrap()
    };
    Who {
        session: get("bragnan_session"),
        csrf: get("bragnan_csrf"),
    }
}

fn envelope() -> Envelope {
    Envelope::new(Arc::new(Keyring::from_key(1, [8u8; 32])))
}

fn environment(extra: &[(&str, &str)]) -> Environment {
    let mut vars: HashMap<String, String> = HashMap::from([
        ("BRAGNAN_MODE".into(), "test".into()),
        ("BRAGNAN_PUBLIC_URL".into(), "http://localhost:3000".into()),
        ("DATABASE_URL".into(), "postgres://unused".into()),
    ]);
    vars.extend(extra.iter().map(|(k, v)| ((*k).into(), (*v).into())));
    Environment::new(move |k| vars.get(k).cloned())
}

/// A process as `bragnan-api` starts it.
async fn server(db: &Db, environment: Environment) -> Arc<Live> {
    let cfg = environment.load(db.system(), &envelope()).await.expect("config");
    let state = AppState {
        environment,
        ..AppState::new(cfg, db.clone(), envelope())
    };
    Live::new(state)
}

async fn administrator(app: &Router, db: &Db, email: &str) -> Who {
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let body = json!({ "token": token.expose(), "email": email, "password": "correct horse battery staple",
                       "display_name": "Ada", "locale": "en", "timezone": "UTC" });
    let (_, headers, _) = call(app, public("/api/v1/setup/bootstrap", &body)).await;
    signed_in(&headers)
}

fn of<'a>(all: &'a Value, id: &str) -> &'a Value {
    all["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["settings"].as_array().unwrap())
        .find(|s| s["id"] == id)
        .unwrap()
}

fn set(values: Value) -> Value {
    json!({ "values": values })
}

/// Field and code of a refusal.
fn refused((status, body): (StatusCode, Value)) -> (String, String) {
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let e = &body["fields"][0];
    (
        e["field"].as_str().unwrap().into(),
        e["code"].as_str().unwrap().into(),
    )
}

fn pair(field: &str, code: &str) -> (String, String) {
    (field.into(), code.into())
}

/// Telegram (one bot) and an OAuth token endpoint (one client).
async fn services() -> String {
    let app = Router::new()
        .route(
            "/{bot}/getMe",
            routing::post(async |Path(bot): Path<String>| {
                if bot == "bot42:good" {
                    (
                        StatusCode::OK,
                        Json(json!({ "ok": true, "result": { "id": 42, "username": "ada_bot" } })),
                    )
                } else {
                    (StatusCode::UNAUTHORIZED, Json(json!({ "ok": false })))
                }
            }),
        )
        .route(
            "/token",
            routing::post(async |Form(f): Form<HashMap<String, String>>| {
                let known = f["client_id"] == "bragnan" && f["client_secret"] == "right";
                let error = if known { "invalid_grant" } else { "invalid_client" };
                (StatusCode::BAD_REQUEST, Json(json!({ "error": error })))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

#[tokio::test]
async fn a_limit_applies_at_once_and_goes_back_to_its_default() {
    let db = fresh_db().await;
    let live = server(&db, environment(&[])).await;
    let app = live.service();
    let ada = administrator(&app, &db, "ada@example.org").await;

    let (status, all) = ask(&app, &ada, "GET", ALL, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    let trash = of(&all, "trash");
    assert_eq!(
        (&trash["source"], &trash["fields"][0]["value"]),
        (&json!("default"), &json!("30"))
    );
    assert_eq!(
        all["oauth_callback"],
        "http://localhost:3000/api/v1/oauth/callback"
    );

    let uri = format!("{ALL}/trash");
    let (status, all) = ask(&app, &ada, "PUT", &uri, set(json!({ "value": "7" }))).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    let trash = of(&all, "trash");
    assert_eq!(
        (&trash["source"], &trash["fields"][0]["value"]),
        (&json!("app"), &json!("7"))
    );
    assert!(trash["updated_at"].is_string());
    assert_eq!(live.state().cfg.files.trash_days, 7);

    assert_eq!(
        refused(ask(&app, &ada, "PUT", &uri, set(json!({ "value": "0" }))).await),
        pair("value", "out_of_range")
    );
    assert_eq!(live.state().cfg.files.trash_days, 7);

    let (status, all) = ask(&app, &ada, "DELETE", &uri, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(of(&all, "trash")["source"], "default");
    assert_eq!(live.state().cfg.files.trash_days, 30);

    let (status, _) = ask(&app, &ada, "PUT", &format!("{ALL}/database"), set(json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let log: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_log WHERE action LIKE 'instance.settings.%' ORDER BY created_at",
    )
    .fetch_all(db.system())
    .await
    .unwrap();
    assert_eq!(log, ["instance.settings.set", "instance.settings.cleared"]);
}

/// ADR-0156: an instance starts everyone with an arrangement; each person can have another.
#[tokio::test]
async fn who_chose_no_arrangement_has_the_one_of_the_instance() {
    let db = fresh_db().await;
    let live = server(&db, environment(&[])).await;
    let app = live.service();
    let ada = administrator(&app, &db, "ada@example.org").await;
    let me = async || {
        let (status, me) = ask(&app, &ada, "GET", "/api/v1/me", Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{me}");
        let own = &me["user"]["preferences"]["layout"];
        (
            me["home_layout"].as_str().unwrap().to_owned(),
            own.as_str().unwrap().to_owned(),
        )
    };
    assert_eq!(me().await, pair("presence", "instance"));

    let uri = format!("{ALL}/home_layout");
    let (status, all) = ask(
        &app,
        &ada,
        "PUT",
        &uri,
        set(json!({ "value": "presence-thread" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(me().await, pair("presence-thread", "instance"));
    let (status, _) = ask(&app, &ada, "PUT", &uri, set(json!({ "value": "instance" }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let own = json!({ "preferences": { "layout": "presence" } });
    let (status, _) = ask(&app, &ada, "PATCH", "/api/v1/me", own).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me().await, pair("presence-thread", "presence"));

    // Those who set what the app offers set it: the table and the database say the same.
    let needed: String = sqlx::query_scalar("SELECT instance_option_capability('home_layout')")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(needed, "features");
}

#[tokio::test]
async fn the_colour_of_the_interface_is_for_who_chose_none() {
    let db = fresh_db().await;
    let live = server(&db, environment(&[])).await;
    let app = live.service();
    let ada = administrator(&app, &db, "ada@example.org").await;
    let me = async || {
        let (status, me) = ask(&app, &ada, "GET", "/api/v1/me", Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{me}");
        let own = &me["user"]["preferences"]["accent"];
        (
            me["accent"].as_str().unwrap().to_owned(),
            own.as_str().unwrap().to_owned(),
        )
    };
    assert_eq!(me().await, pair(bragnan_core::accents::FIRST, "instance"));
    let uri = format!("{ALL}/instance_accent");
    let (status, all) = ask(&app, &ada, "PUT", &uri, set(json!({ "value": "orange" }))).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(me().await, pair("orange", "instance"));
    let (status, _) = ask(&app, &ada, "PUT", &uri, set(json!({ "value": "#ff0000" }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let own = json!({ "preferences": { "accent": "pink" } });
    let (status, _) = ask(&app, &ada, "PATCH", "/api/v1/me", own).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me().await, pair("orange", "pink"));
    let needed: String = sqlx::query_scalar("SELECT instance_option_capability('instance_accent')")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(needed, "features");
}

#[tokio::test]
async fn a_service_is_asked_before_it_is_saved_and_its_secret_never_comes_back() {
    let db = fresh_db().await;
    let url = services().await;
    let token = format!("{url}/token");
    let live = server(
        &db,
        environment(&[
            ("BRAGNAN_TELEGRAM_API_URL", &url),
            ("BRAGNAN_OAUTH_GOOGLE_TOKEN_URL", &token),
        ]),
    )
    .await;
    let app = live.service();
    let ada = administrator(&app, &db, "ada@example.org").await;

    let google = format!("{ALL}/google");
    let put = async |values: Value| ask(&app, &ada, "PUT", &google, set(values)).await;
    assert_eq!(
        refused(put(json!({ "client_id": "bragnan" })).await),
        pair("client_secret", "required")
    );
    assert_eq!(
        refused(put(json!({ "client_id": "bragnan", "client_secret": "wrong" })).await),
        pair("client_id", "refused")
    );
    assert!(live.state().oauth.app(bragnan_oauth::Provider::Google).is_none());
    let (status, all) = put(json!({ "client_id": "bragnan", "client_secret": "right" })).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert!(!all.to_string().contains("right"));
    let secret = &of(&all, "google")["fields"][1];
    assert_eq!((&secret["set"], &secret["value"]), (&json!(true), &Value::Null));
    assert!(live.state().oauth.app(bragnan_oauth::Provider::Google).is_some());
    // Kept when it is not typed again, asked again for another app.
    let (status, all) = put(json!({ "client_id": "bragnan", "drive_access": "full" })).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert!(live.state().cfg.google_drive_full);
    assert_eq!(
        refused(put(json!({ "client_id": "other" })).await),
        pair("client_secret", "required")
    );
    // Sealed at rest.
    let plain: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM instance_options WHERE name = 'client_secret' AND value IS NOT NULL",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(plain, 0);

    let telegram = format!("{ALL}/telegram");
    let put = async |values: Value| ask(&app, &ada, "PUT", &telegram, set(values)).await;
    assert_eq!(
        refused(put(json!({ "bot_token": "not a token" })).await),
        pair("bot_token", "invalid")
    );
    assert_eq!(
        refused(put(json!({ "bot_token": "41:bad" })).await),
        pair("bot_token", "refused")
    );
    let (status, all) = put(json!({ "bot_token": "42:good" })).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert!(live.state().chats.has(bragnan_channels::Channel::TELEGRAM));
}

#[tokio::test]
async fn only_the_checks_of_a_service_are_counted() {
    let db = fresh_db().await;
    let url = services().await;
    let live = server(&db, environment(&[("BRAGNAN_TELEGRAM_API_URL", &url)])).await;
    let app = live.service();
    let ada = administrator(&app, &db, "ada@example.org").await;

    // An administrator who sets everything up in one go is not stopped halfway.
    let trash = format!("{ALL}/trash");
    for days in 1..=12 {
        let (status, all) = ask(
            &app,
            &ada,
            "PUT",
            &trash,
            set(json!({ "value": days.to_string() })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{all}");
    }
    // Guessing the key of a service is.
    let telegram = format!("{ALL}/telegram");
    let mut last = StatusCode::OK;
    for _ in 0..11 {
        assert_ne!(last, StatusCode::TOO_MANY_REQUESTS);
        (last, _) = ask(
            &app,
            &ada,
            "PUT",
            &telegram,
            set(json!({ "bot_token": "41:bad" })),
        )
        .await;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn the_environment_and_the_host_come_first() {
    let db = fresh_db().await;
    let live = server(&db, environment(&[("BRAGNAN_TRASH_DAYS", "90")])).await;
    let app = live.service();
    let ada = administrator(&app, &db, "ada@example.org").await;
    let (_, all) = ask(&app, &ada, "GET", ALL, Value::Null).await;
    let trash = of(&all, "trash");
    assert_eq!(trash["source"], "environment");
    assert_eq!(trash["variables"], json!(["BRAGNAN_TRASH_DAYS"]));
    assert_eq!(trash["fields"][0]["value"], "90");
    let uri = format!("{ALL}/trash");
    assert_eq!(
        refused(ask(&app, &ada, "PUT", &uri, set(json!({ "value": "7" }))).await),
        pair("setting", "managed")
    );

    let hosted = server(&db, environment(&[("BRAGNAN_BACKUPS_BY_HOST", "true")])).await;
    let app = hosted.service();
    let (_, all) = ask(&app, &ada, "GET", ALL, Value::Null).await;
    let by_host: Vec<&Value> = all["groups"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["by_host"] == true)
        .map(|g| &g["id"])
        .collect();
    assert_eq!(by_host, ["sign_in", "limits", "network"]);
    let uri = format!("{ALL}/private_mcp");
    let open = set(json!({ "value": "http://10.0.0.1" }));
    assert_eq!(
        refused(ask(&app, &ada, "PUT", &uri, open).await),
        pair("setting", "by_host")
    );
}

#[tokio::test]
async fn opening_the_network_asks_for_the_password_and_members_see_nothing() {
    let db = fresh_db().await;
    let live = server(&db, environment(&[])).await;
    let app = live.service();
    let ada = administrator(&app, &db, "ada@example.org").await;
    sqlx::query("UPDATE sessions SET created_at = now() - interval '1 hour'")
        .execute(db.system())
        .await
        .unwrap();
    let uri = format!("{ALL}/private_calendars");
    let put = async |password: Option<&str>| {
        let body = json!({ "values": { "value": "http://nas.lan:5232" }, "password": password });
        ask(&app, &ada, "PUT", &uri, body).await
    };
    assert_eq!(refused(put(None).await), pair("password", "required"));
    assert_eq!(refused(put(Some("guess")).await), pair("password", "incorrect"));
    let (status, all) = put(Some("correct horse battery staple")).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(live.state().cfg.calendar_private, ["http://nas.lan:5232"]);

    sqlx::query("UPDATE users SET role_id = provided_role(tenant_id, 'member')")
        .execute(db.system())
        .await
        .unwrap();
    for (method, uri, body) in [
        ("GET", ALL.to_owned(), Value::Null),
        ("PUT", format!("{ALL}/trash"), set(json!({ "value": "7" }))),
        ("DELETE", format!("{ALL}/trash"), json!({})),
    ] {
        let (status, _) = ask(&app, &ada, method, &uri, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method}");
    }
}

#[tokio::test]
async fn every_process_hears_of_a_change_and_a_restart_keeps_it() {
    let db = fresh_db().await;
    let (one, other) = (
        server(&db, environment(&[])).await,
        server(&db, environment(&[])).await,
    );
    let stop = CancellationToken::new();
    let seen = bragnan_settings::version(db.system()).await.unwrap();
    let following = tokio::spawn(other.clone().follow(seen, stop.clone()));
    let app = one.service();
    let ada = administrator(&app, &db, "ada@example.org").await;
    // A smaller upload limit is part of the routes themselves, not only of the state.
    let body = set(json!({ "value": "1" }));
    let (status, all) = ask(&app, &ada, "PUT", &format!("{ALL}/max_upload"), body).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    for _ in 0..100 {
        if other.state().cfg.files.max_upload_bytes == 1 << 20 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let upload = Request::post("/api/v1/files/upload?name=big.bin")
        .header(header::CONTENT_LENGTH, (2usize << 20).to_string())
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", ada.session, ada.csrf),
        )
        .header("x-csrf-token", &ada.csrf)
        .body(Body::from(vec![0u8; 2 << 20]))
        .unwrap();
    let (status, _, _) = call(&other.service(), upload).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    stop.cancel();
    following.await.unwrap();

    let again = server(&db, environment(&[])).await;
    assert_eq!(again.state().cfg.files.max_upload_bytes, 1 << 20);
}
