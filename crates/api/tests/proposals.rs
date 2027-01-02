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
    let run = request(i).await;
    let thing = Thing::named(id).unwrap();
    let wanted = thing.check(values.as_object().unwrap()).unwrap();
    proposals::propose(
        &i.db,
        i.scope,
        Some(run),
        thing,
        &wanted,
        "To send the film",
        false,
    )
    .await
    .unwrap()
    .unwrap()
}

async fn request(i: &Instance) -> Uuid {
    sqlx::query_scalar(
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
    .unwrap()
}

/// Requests that a limit of the instance stopped, after as many steps as this.
async fn stopped(i: &Instance, how_many: usize, steps: i32) {
    for _ in 0..how_many {
        let run = request(i).await;
        sqlx::query(
            "WITH r AS (UPDATE runs SET limits_met = '{max_steps}', status = 'succeeded' WHERE id = $1
                        RETURNING id, tenant_id)
             INSERT INTO run_turns (run_id, seq, tenant_id, message)
             SELECT r.id, n, r.tenant_id, '{\"role\": \"assistant\", \"parts\": []}' FROM r, generate_series(1, $2) n",
        )
        .bind(run)
        .bind(steps)
        .execute(i.db.system())
        .await
        .unwrap();
    }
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

    // What she hid comes back to her menus, and the rest stays hidden.
    sqlx::query("UPDATE users SET preferences = preferences || $1")
        .bind(json!({ "hidden_features": ["tables", "contacts"] }))
        .execute(i.db.system())
        .await
        .unwrap();
    let id = proposed(&i, "show.tables", json!({})).await;
    let p = i.card(id).await;
    assert_eq!((&p["kind"], &p["step"]), (&json!("show"), &json!("apply")), "{p}");
    let (s, v) = i.answer(id, "accept", json!({})).await;
    assert_eq!((s, &v["status"]), (StatusCode::OK, &json!("accepted")), "{v}");
    let hidden: Value = sqlx::query_scalar("SELECT preferences->'hidden_features' FROM users")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(hidden, json!(["contacts"]));
    // Shown by herself meanwhile: there is nothing left to do.
    let id = proposed(&i, "show.tables", json!({})).await;
    assert_eq!(i.card(id).await["step"], "done");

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

#[tokio::test]
async fn everybody_has_the_list_of_features_and_asks_for_what_is_off_or_on() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    let role = |r: &'static str| bragnan_db::testing::give_role(&i.db, i.scope.user_id, r);
    let feature = async |id: &str| -> Value {
        let (s, all) = i.ask("GET", "/features", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{all}");
        let mut all = all.as_array().unwrap().iter();
        all.find(|f| f["id"] == id).unwrap().clone()
    };
    role("member").await;
    let training = feature("training").await;
    assert_eq!(
        (&training["on"], &training["askable"]),
        (&json!(false), &json!(true))
    );
    assert!(training["asked_at"].is_null());
    // Their role does not cover the switches.
    let (s, _) = i.ask("GET", "/admin/features", Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let wish = json!({ "note": "For my robotics class" });
    let (s, all) = i.ask("POST", "/features/training/ask", wish).await;
    assert_eq!(s, StatusCode::OK, "{all}");
    assert!(feature("training").await["asked_at"].is_string());
    // Again: it waits already, and stays one request.
    let (s, _) = i.ask("POST", "/features/training/ask", json!({})).await;
    assert_eq!(s, StatusCode::OK);
    // What is on is asked to be turned off, when it has a switch of its own.
    let (s, _) = i.ask("POST", "/features/chats/ask", json!({})).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = i.ask("POST", "/features/teleport/ask", json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let long = json!({ "note": "x".repeat(501) });
    let (s, _) = i.ask("POST", "/features/github/ask", long).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    role("owner").await;
    let (_, asked) = i.ask("GET", "/proposals", Value::Null).await;
    let asked: Vec<(&str, &str)> = asked
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["target"].as_str().unwrap(), p["note"].as_str().unwrap()))
        .collect();
    assert_eq!(
        asked,
        [
            ("feature_training", "For my robotics class"),
            ("feature_chats", "")
        ]
    );
    // The switch answers everybody who asked.
    let (s, v) = i
        .ask("PUT", "/admin/features/training", json!({ "on": true }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let training = feature("training").await;
    assert_eq!(training["on"], true);
    assert!(training["asked_at"].is_null(), "{training}");
}

#[tokio::test]
async fn nothing_is_added_to_what_is_off_and_what_is_left_is_still_there() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    let role = json!({ "name": "Guests", "capabilities": [] });
    let (s, v) = i.ask("POST", "/admin/roles", role.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    let (s, _) = i
        .ask("PUT", "/admin/features/custom_roles", json!({ "on": true }))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = i.ask("POST", "/admin/roles", role).await;
    assert!(s.is_success(), "{s} {v}");
    let (s, _) = i
        .ask("PUT", "/admin/features/custom_roles", json!({ "on": false }))
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, all) = i.ask("GET", "/admin/roles", Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    let made = all["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Guests")
        .unwrap();
    let at = format!("/admin/roles/{}", made["id"].as_str().unwrap());
    let (s, _) = i.ask("DELETE", &at, Value::Null).await;
    assert!(s.is_success(), "{s}");
}

#[tokio::test]
async fn better_limits_are_saved_or_asked_for() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    let role = |r: &'static str| bragnan_db::testing::give_role(&i.db, i.scope.user_id, r);
    let limits = async || {
        let (s, v) = i.ask("GET", "/habits", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["proposals"].clone()
    };
    let answer = async |key: &str, accept: bool, values: Value| {
        let body = json!({ "kind": "limit", "key": key, "accept": accept, "values": values });
        i.ask("POST", "/habits/proposals", body).await.0
    };

    // A member asks: nothing changes, and those who may change it have it to answer.
    role("member").await;
    stopped(&i, 3, 24).await;
    let v = limits().await;
    assert_eq!(
        (
            &v[0]["kind"],
            &v[0]["limit"]["asks"],
            &v[0]["limit"]["changes"][0]["then"]
        ),
        (&json!("limit"), &json!(true), &json!(30)),
        "{v}"
    );
    let first = "request_limits.turns:12";
    assert_eq!(
        answer("request_limits.turns:9", true, json!({})).await,
        StatusCode::NOT_FOUND
    );
    for wrong in [json!({ "turns": 5000 }), json!({ "helpers": 3 })] {
        assert_eq!(answer(first, true, wrong).await, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(
        answer(first, true, json!({ "turns": 25 })).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(limits().await, json!([]), "it is asked once");
    role("owner").await;
    assert_eq!(i.setting("request_limits").await, "12");
    let (_, asked) = i.ask("GET", "/proposals", Value::Null).await;
    assert_eq!(
        (&asked[0]["target"], &asked[0]["wanted"]["turns"]),
        (&json!("request_limits"), &json!("25"))
    );
    assert!(asked[0]["note"].as_str().unwrap().contains('3'), "{asked}");
    let id = Uuid::parse_str(asked[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(i.answer(id, "accept", json!({})).await.0, StatusCode::OK);
    assert_eq!(i.setting("request_limits").await, "25");
}

#[tokio::test]
async fn who_sets_the_limits_accepts_better_ones_at_once() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    stopped(&i, 3, 24).await;
    let (_, v) = i.ask("GET", "/habits", Value::Null).await;
    assert_eq!(v["proposals"][0]["limit"]["asks"], false);
    let yes = json!({ "kind": "limit", "key": "request_limits.turns:12", "accept": true });
    let (s, _) = i.ask("POST", "/habits/proposals", yes).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(i.setting("request_limits").await, "30");
}
