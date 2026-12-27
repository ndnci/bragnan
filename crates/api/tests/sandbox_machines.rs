//! Administration → Instance, the other machines of the sandbox (ADR-0209): added by their code once they answer,
//! listed without their secrets, removed, and what Health says of one that is off.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, live::Live};
use bragnan_core::redact::Secret;
use bragnan_core::sandbox_machines::Machine;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_sandbox::images::ImageState;
use bragnan_sandbox::testing::{TOKEN, elsewhere, stand_in};
use bragnan_settings::Environment;
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const MACHINES: &str = "/admin/sandbox/machines";

struct Instance {
    live: Arc<Live>,
    app: Router,
    db: Db,
    session: String,
    csrf: String,
}

impl Instance {
    async fn ask(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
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
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn add(&self, machine: &Machine, name: Option<&str>) -> (StatusCode, Value) {
        let body = json!({ "code": machine.code().expose(), "name": name });
        self.ask("POST", MACHINES, body).await
    }

    async fn sandbox_in_health(&self) -> Value {
        let (_, v) = self.ask("GET", "/health", Value::Null).await;
        let checks = v["checks"].as_array().unwrap();
        checks.iter().find(|c| c["id"] == "code_sandbox").unwrap().clone()
    }
}

/// An instance with this sandbox of its own, or none, and its owner signed in.
async fn instance(sandbox: Option<&str>, machines: Option<String>) -> Instance {
    let sandbox = sandbox.map(str::to_owned);
    let db = fresh_db().await;
    let environment = Environment::new(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_SANDBOX_URL" => sandbox.clone(),
        "BRAGNAN_SANDBOX_TOKEN" => sandbox.as_ref().map(|_| TOKEN.to_owned()),
        "BRAGNAN_SANDBOX_MACHINES" => machines.clone(),
        _ => None,
    });
    let envelope = || bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let cfg = environment.load(db.system(), &envelope()).await.expect("config");
    let live = Live::new(AppState {
        environment,
        ..AppState::new(cfg, db.clone(), envelope())
    });
    let app = live.service();
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let body = json!({ "token": token.expose(), "email": "ada@example.test",
                       "password": "correct horse battery staple",
                       "display_name": "Ada", "locale": "en", "timezone": "UTC" });
    let req = Request::post("/api/v1/setup/bootstrap")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let cookie = |name: &str| {
        res.headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next()?.split_once('='))
            .find(|(n, v)| *n == name && !v.is_empty())
            .map(|(_, v)| v.to_owned())
            .unwrap()
    };
    Instance {
        session: cookie("bragnan_session"),
        csrf: cookie("bragnan_csrf"),
        live,
        app,
        db,
    }
}

fn error(v: &Value) -> (&str, &str) {
    let f = &v["fields"][0];
    (
        f["field"].as_str().unwrap_or_default(),
        f["code"].as_str().unwrap_or_default(),
    )
}

#[tokio::test]
async fn a_machine_is_added_by_its_code_once_it_answers_and_removed() {
    let here = stand_in(ImageState::Ready).await;
    let i = instance(Some(&here.url), None).await;
    let (s, v) = i.ask("GET", MACHINES, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["here"], true);
    assert_eq!(v["machines"], json!([]));

    let (one, two) = (
        elsewhere("One", ImageState::Ready).await,
        elsewhere("Two", ImageState::Ready).await,
    );
    let (s, v) = i.add(&one.machine, None).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let m = &v["machines"][0];
    assert_eq!(m["name"], "One");
    assert_eq!(m["address"], one.machine.place());
    assert_eq!(
        (&m["state"], &m["main"], &m["isolation"]),
        (&json!("ready"), &json!(false), &json!("gvisor"))
    );
    // Nothing of its code comes back, here or in the settings.
    let (_, settings) = i.ask("GET", "/admin/settings", Value::Null).await;
    for said in [v.to_string(), settings.to_string()] {
        assert!(!said.contains(one.machine.token.expose()) && !said.contains("bgm_"));
    }
    // It is used at once, by this process too.
    let used = i.live.state().sandbox.clone().unwrap();
    assert_eq!(used.others().len(), 1);

    let (s, v) = i.add(&two.machine, Some("  Second  ")).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["machines"][1]["name"], "Second");

    let (s, v) = i
        .ask("DELETE", &format!("{MACHINES}/One"), json!({ "password": null }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["machines"].as_array().unwrap().len(), 1);
    let (s, _) = i
        .ask("DELETE", &format!("{MACHINES}/One"), json!({ "password": null }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = i
        .ask(
            "DELETE",
            &format!("{MACHINES}/Second"),
            json!({ "password": null }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["machines"], json!([]));
    // The audit log says who, and nothing of the codes.
    let logged: Vec<String> = sqlx::query_scalar("SELECT metadata::text FROM audit_log")
        .fetch_all(i.db.system())
        .await
        .unwrap();
    assert!(logged.iter().any(|m| m.contains("sandbox_machines")));
    assert!(!logged.iter().any(|m| m.contains("bgm_")));
}

#[tokio::test]
async fn what_is_wrong_with_a_code_is_said_and_nothing_is_saved() {
    let here = stand_in(ImageState::Ready).await;
    let i = instance(Some(&here.url), None).await;
    let one = elsewhere("One", ImageState::Ready).await;

    let (s, v) = i.ask("POST", MACHINES, json!({ "code": "bgm_nothing" })).await;
    assert_eq!(
        (s, error(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("code", "not_a_machine"))
    );
    let long = "a".repeat(41);
    let (_, v) = i.add(&one.machine, Some(&long)).await;
    assert_eq!(error(&v), ("name", "invalid"));
    // A code from before another one was made there.
    let old = Machine::new(
        "One",
        &one.machine.url,
        Secret::new("x".repeat(43)),
        one.machine.certificate.clone(),
    )
    .unwrap();
    let (_, v) = i.add(&old, None).await;
    assert_eq!(error(&v), ("code", "machine_refused"));
    let off = Machine::new(
        "Off",
        "https://127.0.0.1:9",
        one.machine.token.clone(),
        one.machine.certificate.clone(),
    )
    .unwrap();
    let (_, v) = i.add(&off, None).await;
    assert_eq!(error(&v), ("code", "machine_silent"));
    let (_, v) = i.ask("GET", MACHINES, Value::Null).await;
    assert_eq!(v["machines"], json!([]));

    assert_eq!(i.add(&one.machine, None).await.0, StatusCode::CREATED);
    let (_, v) = i.add(&one.machine, Some("Again")).await;
    assert_eq!(error(&v), ("code", "machine_known"));
    let two = elsewhere("ONE", ImageState::Ready).await;
    let (_, v) = i.add(&two.machine, None).await;
    assert_eq!(error(&v), ("name", "taken"));
}

#[tokio::test]
async fn health_names_a_machine_that_is_off_while_the_others_work() {
    let here = stand_in(ImageState::Ready).await;
    let i = instance(Some(&here.url), None).await;
    let one = elsewhere("Garage", ImageState::Ready).await;
    assert_eq!(i.add(&one.machine, None).await.0, StatusCode::CREATED);
    let c = i.sandbox_in_health().await;
    assert_eq!(c["status"], "ok", "{c}");
    one.stop();
    let c = i.sandbox_in_health().await;
    assert_eq!(
        (&c["status"], &c["facts"]["machines"]),
        (&json!("warning"), &json!("Garage"))
    );
    let (_, v) = i.ask("GET", MACHINES, Value::Null).await;
    assert_eq!(v["machines"][0]["state"], "unreachable");
}

#[tokio::test]
async fn an_instance_without_a_sandbox_gets_one_from_its_first_machine() {
    let i = instance(None, None).await;
    let (_, v) = i.ask("GET", "/admin/sandbox", Value::Null).await;
    assert_eq!(v["configured"], false);
    let one = elsewhere("One", ImageState::Ready).await;
    let (s, v) = i.add(&one.machine, None).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["here"], false);
    assert_eq!(v["machines"][0]["main"], true);
    let (_, v) = i.ask("GET", "/admin/sandbox", Value::Null).await;
    assert_eq!(v["configured"], true);
    assert_eq!(v["controller"]["isolation"], "gvisor");
}

#[tokio::test]
async fn a_list_the_server_sets_is_shown_and_not_changed() {
    let one = elsewhere("One", ImageState::Ready).await;
    let code = one.machine.code().expose().clone();
    let i = instance(None, Some(code)).await;
    let (_, v) = i.ask("GET", MACHINES, Value::Null).await;
    assert_eq!(v["locked"], "managed");
    assert_eq!(v["machines"][0]["name"], "One");
    let two = elsewhere("Two", ImageState::Ready).await;
    let (_, v) = i.add(&two.machine, None).await;
    assert_eq!(error(&v), ("setting", "managed"));
}
