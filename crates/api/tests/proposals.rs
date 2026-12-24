//! Accepting, sending and declining what the assistant proposes (ADR-0140), through the API: the click does what
//! the screen of the setting does. What the assistant may propose is covered by crates/agent/tests/proposals.rs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_agent::proposals::{self, Thing};
use bragnan_api::{AppState, live::Live};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_sandbox::images::ImageState;
use bragnan_sandbox::testing::stand_in;
use bragnan_settings::Environment;
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

struct Instance {
    app: Router,
    /// Kept: a setting that is saved is taken up by it.
    _live: Arc<Live>,
    db: Db,
    session: String,
    csrf: String,
    scope: Scope,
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
}

/// An instance with this sandbox, and its administrator signed in.
async fn instance(sandbox: &str) -> Instance {
    let sandbox = sandbox.to_owned();
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-proposals-{}", Uuid::now_v7()));
    let environment = Environment::new(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_SANDBOX_URL" => Some(sandbox.clone()),
        "BRAGNAN_SANDBOX_TOKEN" => Some(bragnan_sandbox::testing::TOKEN.to_owned()),
        _ => None,
    });
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let cfg = environment.load(db.system(), &envelope).await.expect("config");
    let live = Live::new(AppState {
        environment,
        ..AppState::new(cfg, db.clone(), envelope)
    });
    let app = live.service();
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/setup/bootstrap")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "token": token.expose(), "email": "ada@example.test",
                            "password": "correct horse battery staple",
                            "display_name": "Ada", "locale": "en", "timezone": "UTC" })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = |name: &str| {
        res.headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next()?.split_once('='))
            .find(|(n, v)| *n == name && !v.is_empty())
            .map(|(_, v)| v.to_owned())
            .unwrap()
    };
    let (session, csrf) = (cookie("bragnan_session"), cookie("bragnan_csrf"));
    let (tenant_id, user_id) = sqlx::query_as("SELECT tenant_id, id FROM users")
        .fetch_one(db.system())
        .await
        .unwrap();
    Instance {
        app,
        _live: live,
        db,
        session,
        csrf,
        scope: Scope { tenant_id, user_id },
    }
}

/// A request, and what the assistant proposes in it.
async fn proposed(i: &Instance, id: &str, values: Value) -> Uuid {
    let run: Uuid = sqlx::query_scalar(
        "WITH a AS (SELECT id, workspace_id FROM agents WHERE owner_user_id = $1 LIMIT 1),
              c AS (INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id)
                    SELECT gen_random_uuid(), $2, a.workspace_id, $1, a.id FROM a RETURNING id, workspace_id, agent_id)
         INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id)
         SELECT gen_random_uuid(), $2, c.workspace_id, $1, c.agent_id, c.id FROM c RETURNING id",
    )
    .bind(i.scope.user_id)
    .bind(i.scope.tenant_id)
    .fetch_one(i.db.system())
    .await
    .unwrap();
    let thing = Thing::named(id).unwrap();
    let wanted = thing.check(values.as_object().unwrap()).unwrap();
    proposals::propose(&i.db, i.scope, run, thing, &wanted, "To send the film", false)
        .await
        .unwrap()
        .unwrap()
}

impl Instance {
    async fn card(&self, id: Uuid) -> Value {
        let (s, v) = self.ask("GET", &format!("/proposals/{id}"), Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    async fn answer(&self, id: Uuid, how: &str, body: Value) -> (StatusCode, Value) {
        self.ask("POST", &format!("/proposals/{id}/{how}"), body).await
    }

    async fn setting(&self, unit: &str) -> Value {
        let (_, v) = self.ask("GET", "/admin/settings", Value::Null).await;
        v["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["settings"].as_array().unwrap())
            .find(|s| s["id"] == unit)
            .unwrap()["fields"][0]["value"]
            .clone()
    }

    /// The sign-in is no longer recent.
    async fn later(&self) {
        sqlx::query("UPDATE sessions SET created_at = now() - interval '1 hour'")
            .execute(self.db.system())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn accepting_does_what_the_screen_does() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;

    let id = proposed(&i, "max_upload", json!({ "value": 1024 })).await;
    let p = i.card(id).await;
    assert_eq!((&p["step"], &p["mine"]), (&json!("apply"), &json!(true)));
    assert_eq!(p["changes"][0]["after"], "1024");
    assert!(p["changes"][0]["before"].is_string(), "{p}");
    let (s, v) = i.answer(id, "accept", json!({})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (&v["step"], &v["status"]),
        (&json!("answered"), &json!("accepted"))
    );
    assert_eq!(i.setting("max_upload").await, "1024");
    // One answer only.
    assert_eq!(i.answer(id, "accept", json!({})).await.0, StatusCode::CONFLICT);
    assert_eq!(i.answer(id, "decline", Value::Null).await.0, StatusCode::CONFLICT);

    // Her own setting.
    let id = proposed(&i, "theme", json!({ "value": "dark" })).await;
    let (s, v) = i.answer(id, "accept", json!({})).await;
    assert_eq!((s, &v["status"]), (StatusCode::OK, &json!("accepted")), "{v}");
    let theme: String = sqlx::query_scalar("SELECT theme FROM users")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(theme, "dark");

    // Declined: nothing changes.
    let id = proposed(&i, "max_upload", json!({ "value": 2048 })).await;
    let (s, v) = i.answer(id, "decline", Value::Null).await;
    assert_eq!((s, &v["status"]), (StatusCode::OK, &json!("declined")));
    assert_eq!(i.setting("max_upload").await, "1024");
}

#[tokio::test]
async fn what_needs_a_password_a_key_or_a_command_says_so() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    i.later().await;

    // What can be reached asks for the password.
    let id = proposed(&i, "private_mail", json!({ "value": "mail.home:993" })).await;
    let p = i.card(id).await;
    assert_eq!(
        (&p["step"], &p["needs_password"]),
        (&json!("password"), &json!(true))
    );
    for wrong in [json!({}), json!({ "password": "not this one" })] {
        let (s, _) = i.answer(id, "accept", wrong).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(i.card(id).await["status"], "open");
    let right = json!({ "password": "correct horse battery staple" });
    let (s, v) = i.answer(id, "accept", right).await;
    assert_eq!((s, &v["status"]), (StatusCode::OK, &json!("accepted")), "{v}");
    assert_eq!(i.setting("private_mail").await, "mail.home:993");
    // Another server is added: the first one stays, on the card as in what is saved.
    let id = proposed(&i, "private_mail", json!({ "value": "post.home:993" })).await;
    assert_eq!(
        i.card(id).await["changes"][0]["after"],
        "mail.home:993, post.home:993"
    );
    let right = json!({ "password": "correct horse battery staple" });
    assert_eq!(i.answer(id, "accept", right).await.0, StatusCode::OK);
    assert_eq!(i.setting("private_mail").await, "mail.home:993,post.home:993");

    // A key is typed on the screen, whose form has the rest; saving it there answers.
    let id = proposed(&i, "web_search", json!({ "service": "searxng" })).await;
    let p = i.card(id).await;
    assert_eq!(
        (&p["step"], &p["wanted"]["service"]),
        (&json!("screen"), &json!("searxng"))
    );
    assert_eq!(i.answer(id, "accept", json!({})).await.0, StatusCode::CONFLICT);
    let typed = json!({ "values": { "service": "searxng", "searxng_url": "http://search:8080" },
                        "password": "correct horse battery staple" });
    let (s, v) = i.ask("PUT", "/admin/settings/web_search", typed).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(i.card(id).await["status"], "accepted");

    // No manager here: the command to run.
    let id = proposed(&i, "part.voice", json!({})).await;
    let p = i.card(id).await;
    assert_eq!(p["command"], "./install.sh component add voice");
    assert_eq!(i.answer(id, "accept", json!({})).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn someone_whose_role_does_not_cover_it_asks_and_never_accepts() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    let role = |r: &'static str| bragnan_db::testing::give_role(&i.db, i.scope.user_id, r);
    role("member").await;

    let id = proposed(&i, "max_upload", json!({ "value": 1024 })).await;
    let p = i.card(id).await;
    assert_eq!(p["step"], "ask");
    // What it is now is not theirs to know.
    assert!(p["changes"][0]["before"].is_null(), "{p}");
    assert_eq!(i.answer(id, "accept", json!({})).await.0, StatusCode::FORBIDDEN);
    let (s, v) = i.answer(id, "ask", Value::Null).await;
    assert_eq!((s, &v["step"]), (StatusCode::OK, &json!("wait")));
    assert_eq!(i.answer(id, "accept", json!({})).await.0, StatusCode::FORBIDDEN);
    assert_eq!(i.answer(id, "ask", Value::Null).await.0, StatusCode::CONFLICT);
    let (_, v) = i.ask("GET", "/proposals", Value::Null).await;
    assert_eq!(v, json!([]));

    // Theirs to decide now: listed, counted, and accepted.
    role("owner").await;
    let (_, v) = i.ask("GET", "/proposals", Value::Null).await;
    assert_eq!(
        (v[0]["id"].as_str(), v[0]["step"].as_str()),
        (Some(id.to_string().as_str()), Some("apply"))
    );
    let (_, v) = i.ask("GET", "/notifications/count", Value::Null).await;
    assert_eq!(v["pending_proposals"], 1);
    assert_eq!(i.answer(id, "accept", json!({})).await.0, StatusCode::OK);
    assert_eq!(i.setting("max_upload").await, "1024");
    let (_, v) = i.ask("GET", "/notifications/count", Value::Null).await;
    assert_eq!(v["pending_proposals"], 0);
}
