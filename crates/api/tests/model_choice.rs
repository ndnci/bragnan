#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Choosing a model per message (ADR-0076): who may choose, the choice sent with a message, the
//! choice kept for every message, and that only the right people change the settings.

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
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

    /// Sends a message; the run is only queued (no worker here).
    async fn ask(&self, body: Value) -> (StatusCode, Value) {
        let mut body = body;
        body["text"] = json!("hello");
        self.send("POST", "/runs", body).await
    }

    async fn choice(&self, place: Option<&str>) -> Value {
        let uri = match place {
            Some(ws) => format!("/models/choice?workspace_id={ws}"),
            None => "/models/choice".into(),
        };
        let (s, v) = self.send("GET", &uri, Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }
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

/// An instance with an administrator, Ada, and a member, Bob; two shared providers.
async fn instance() -> (Db, Person, Person, String, String) {
    instance_with(&[]).await
}

/// The same, with other variables.
async fn instance_with(vars: &'static [(&str, &str)]) -> (Db, Person, Person, String, String) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-choice-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        k => vars
            .iter()
            .find(|(name, _)| *name == k)
            .map(|(_, v)| (*v).to_owned()),
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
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
    let key = "sk-0123456789abcdef";
    let mut ids = Vec::new();
    // Servers of the instance's own, saved without reaching them (no network in these tests).
    for (base, model) in [
        ("https://1.1.1.1/v1", "team-model"),
        ("https://1.0.0.1/v1", "other-model"),
    ] {
        let (s, v) = ada
            .send(
                "POST",
                "/providers",
                json!({ "kind": "openai_compatible", "base_url": base, "api_key": key,
                        "default_model": model, "shared": true, "skip_test": true }),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        ids.push(v["id"].as_str().unwrap().to_owned());
    }
    (db, ada, bob, ids[0].clone(), ids[1].clone())
}

/// Queued runs are let go, so that the limit on runs in progress never gets in the way.
async fn settle(db: &Db) {
    sqlx::query("UPDATE runs SET status = 'cancelled' WHERE status = 'queued'")
        .execute(db.system())
        .await
        .unwrap();
}

fn field(v: &Value) -> (&str, &str) {
    (
        v["fields"][0]["field"].as_str().unwrap_or_default(),
        v["fields"][0]["code"].as_str().unwrap_or_default(),
    )
}

fn pick(provider: &str, model: &str) -> Value {
    json!({ "model": { "provider_id": provider, "model": model } })
}

#[tokio::test]
async fn the_instance_setting_decides_who_chooses_and_which_models() {
    let (db, ada, bob, team, other) = instance().await;

    // By default anyone chooses any model they may use, for one message.
    let v = bob.choice(None).await;
    assert_eq!(v["allowed"], true);
    let listed: Vec<&str> = v["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["model"].as_str().unwrap())
        .collect();
    assert_eq!(listed, ["team-model", "other-model"]);
    let (s, v) = bob.ask(pick(&team, "team-model")).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["run"]["model_chosen_by"], "message");
    // Once: the next message follows the settings.
    let (_, v) = bob.ask(json!({})).await;
    assert_eq!(v["run"]["model_chosen_by"], Value::Null);
    settle(&db).await;

    // A model the provider does not offer, or a provider that does not exist, is refused.
    let (s, v) = bob.ask(pick(&team, "made-up")).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("model", "model_unknown"))
    );
    let (s, v) = bob.ask(pick(&Uuid::now_v7().to_string(), "team-model")).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("model", "model_unavailable"))
    );

    // Another person's own provider is out of reach, for a message and for every message: it is
    // refused exactly like one that does not exist, so its existence is not revealed either.
    let (s, v) = ada
        .send(
            "POST",
            "/providers",
            json!({ "kind": "openai_compatible", "base_url": "https://8.8.8.8/v1", "api_key": "sk-0123456789abcdef",
                    "default_model": "ada-model", "skip_test": true }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let adas = v["id"].as_str().unwrap().to_owned();
    let (s, v) = bob.ask(pick(&adas, "ada-model")).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("model", "model_unavailable"))
    );
    let (s, v) = bob
        .send(
            "PUT",
            "/models/choice",
            json!({ "provider_id": adas, "model": "ada-model" }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("model", "model_unavailable"))
    );
    assert!(
        bob.choice(None).await["models"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["model"] != "ada-model"),
        "another person's models are not offered"
    );

    // Only administrators read and change the instance's setting.
    for (method, uri, body) in [
        ("GET", "/admin/models/settings", Value::Null),
        ("PUT", "/admin/models/choice", json!({ "mode": "off" })),
        ("PUT", "/admin/models/code", json!({ "enabled": false })),
    ] {
        let (s, _) = bob.send(method, uri, body).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    let (s, v) = ada.send("GET", "/admin/models/settings", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v,
        json!({ "choice": { "mode": "all", "models": [] }, "code_on_performance": true,
                "performance_configured": false })
    );
    let (s, v) = ada
        .send(
            "PUT",
            "/admin/models/choice",
            json!({ "mode": "list", "models": [] }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("models", "required"))
    );

    // A list: only the models it names.
    let (s, v) = ada
        .send(
            "PUT",
            "/admin/models/choice",
            json!({ "mode": "list", "models": ["team-model"] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let v = bob.choice(None).await;
    assert_eq!(v["models"].as_array().unwrap().len(), 1);
    let (s, v) = bob.ask(pick(&other, "other-model")).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::FORBIDDEN, ("model", "model_not_allowed"))
    );
    let (s, _) = bob.ask(pick(&team, "team-model")).await;
    assert_eq!(s, StatusCode::CREATED);
    settle(&db).await;

    // Off: nobody chooses, and the list of models is empty.
    let (s, _) = ada
        .send("PUT", "/admin/models/choice", json!({ "mode": "off" }))
        .await;
    assert_eq!(s, StatusCode::OK);
    let v = bob.choice(None).await;
    assert_eq!(
        v["failover"],
        json!(true),
        "on unless an administrator turned it off"
    );
    assert_eq!(
        (v["allowed"].clone(), v["off_by"].clone()),
        (json!(false), json!("instance"))
    );
    assert!(v["models"].as_array().unwrap().is_empty());
    let (s, v) = bob.ask(pick(&team, "team-model")).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::FORBIDDEN, ("model", "model_choice_off"))
    );
    let (s, v) = bob
        .send(
            "PUT",
            "/models/choice",
            json!({ "provider_id": team, "model": "team-model" }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::FORBIDDEN, ("model", "model_choice_off"))
    );
}

#[tokio::test]
async fn a_kept_choice_lasts_and_goes_when_it_is_no_longer_allowed() {
    let (db, ada, bob, team, other) = instance().await;

    let (s, v) = bob
        .send(
            "PUT",
            "/models/choice",
            json!({ "provider_id": team, "model": "team-model" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["kept"]["model"], "team-model");
    assert_eq!(v["kept"]["refused"], Value::Null);
    for _ in 0..2 {
        let (s, v) = bob.ask(json!({})).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        assert_eq!(v["run"]["model_chosen_by"], "kept");
    }
    // One message may still name another model.
    let (_, v) = bob.ask(pick(&other, "other-model")).await;
    assert_eq!(v["run"]["model_chosen_by"], "message");
    settle(&db).await;

    // Kept choices are each person's own (row-level security).
    assert_eq!(ada.choice(None).await["kept"], Value::Null);
    let mut tx = db.scoped(ada.scope).await.unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM model_choices")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 0);
    let written = sqlx::query(
        "INSERT INTO model_choices (user_id, tenant_id, provider_id, model) VALUES ($1, $2, $3, 'x')",
    )
    .bind(bob.scope.user_id)
    .bind(bob.scope.tenant_id)
    .bind(Uuid::parse_str(&team).unwrap())
    .execute(&mut *tx)
    .await;
    assert!(written.is_err(), "nobody writes another person's choice");
    drop(tx);
    let (_, v) = ada.ask(json!({})).await;
    assert_eq!(v["run"]["model_chosen_by"], Value::Null);
    settle(&db).await;

    // The administrator leaves it out: the choice shows as refused, the next message is refused
    // once saying it was removed, and the one after follows the settings.
    let (s, _) = ada
        .send(
            "PUT",
            "/admin/models/choice",
            json!({ "mode": "list", "models": ["other-model"] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let v = bob.choice(None).await;
    assert_eq!(v["kept"]["refused"], "model_not_allowed");
    assert_eq!(v["kept"]["refused_here_only"], false);
    let (s, v) = bob.ask(json!({})).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::CONFLICT, ("kept_model", "model_not_allowed"))
    );
    assert_eq!(bob.choice(None).await["kept"], Value::Null);
    let (s, v) = bob.ask(json!({})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["run"]["model_chosen_by"], Value::Null);

    // Cleared by the person.
    let (s, _) = bob
        .send(
            "PUT",
            "/models/choice",
            json!({ "provider_id": other, "model": "other-model" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = bob.send("DELETE", "/models/choice", Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(bob.choice(None).await["kept"], Value::Null);
}

#[tokio::test]
async fn a_shared_space_decides_for_work_in_it() {
    let (db, ada, bob, team, _) = instance().await;
    let (s, v) = bob
        .send("POST", "/workspaces", json!({ "kind": "team", "name": "Studio" }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let studio = v["id"].as_str().unwrap().to_owned();
    // Ada joins as a plain member.
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'member')",
    )
    .bind(ada.scope.tenant_id)
    .bind(Uuid::parse_str(&studio).unwrap())
    .bind(ada.scope.user_id)
    .execute(db.system())
    .await
    .unwrap();

    // Off by default in a shared space; the personal space follows the instance.
    let (s, v) = bob
        .send("GET", &format!("/workspaces/{studio}/model-choice"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v,
        json!({ "choice": { "mode": "off", "models": [] }, "can_manage": true })
    );
    let v = bob.choice(Some(&studio)).await;
    assert_eq!(
        (v["allowed"].clone(), v["off_by"].clone()),
        (json!(false), json!("workspace"))
    );
    let mut here = pick(&team, "team-model");
    here["workspace_id"] = json!(studio);
    let (s, v) = bob.ask(here.clone()).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::FORBIDDEN, ("model", "model_choice_off"))
    );
    let (s, v) = bob.ask(pick(&team, "team-model")).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");

    // A kept choice is not used there, and stays for elsewhere.
    let (s, _) = bob
        .send(
            "PUT",
            "/models/choice",
            json!({ "provider_id": team, "model": "team-model" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let v = bob.choice(Some(&studio)).await;
    assert_eq!(v["kept"]["refused_here_only"], true);
    let (s, v) = bob.ask(json!({ "workspace_id": studio })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["run"]["model_chosen_by"], Value::Null);
    assert_eq!(bob.choice(None).await["kept"]["model"], "team-model");
    settle(&db).await;

    // A member who is not an administrator of the space cannot change it; its owner can.
    let (s, v) = ada
        .send("GET", &format!("/workspaces/{studio}/model-choice"), Value::Null)
        .await;
    assert_eq!((s, v["can_manage"].clone()), (StatusCode::OK, json!(false)));
    let (s, _) = ada
        .send(
            "PUT",
            &format!("/workspaces/{studio}/model-choice"),
            json!({ "mode": "all" }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = bob
        .send(
            "PUT",
            &format!("/workspaces/{studio}/model-choice"),
            json!({ "mode": "all" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = bob.ask(here).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["run"]["model_chosen_by"], "message");

    // A personal space has no setting of its own; a space one is not in is refused.
    let personal: Uuid = sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = $1")
        .bind(bob.scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let (s, v) = bob
        .send(
            "PUT",
            &format!("/workspaces/{personal}/model-choice"),
            json!({ "mode": "all" }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("workspace_id", "personal"))
    );
    let (s, v) = ada
        .send(
            "GET",
            &format!("/models/choice?workspace_id={personal}"),
            Value::Null,
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("workspace_id", "invalid"))
    );
}

/// What the lists of the providers say of their models, as a test of the provider keeps it.
async fn lists(db: &Db, provider: &str, kind: &str, models: Value) {
    sqlx::query("UPDATE model_providers SET kind = $2, models = $3 WHERE id = $1::uuid")
        .bind(provider)
        .bind(kind)
        .bind(models)
        .execute(db.system())
        .await
        .unwrap();
}

#[tokio::test]
async fn how_much_to_think_is_offered_as_the_model_allows_and_kept_with_the_request() {
    let (db, _, bob, team, other) = instance().await;

    // Nothing is known of the models of these servers.
    let v = bob.choice(None).await;
    assert_eq!(v["thinking"], json!({ "allowed": true, "usual": null }));
    assert_eq!(v["models"][0]["thinking"], Value::Null);

    let some = |levels: Value, usual: &str| json!({ "levels": levels, "usual": usual });
    lists(
        &db,
        &team,
        "openrouter",
        json!([{ "id": "team-model", "thinking": some(json!(["none", "high", "max"]), "high") }]),
    )
    .await;
    // A list kept from before thinking was read there says it of no model: nothing is refused for it.
    lists(&db, &other, "openrouter", json!([{ "id": "other-model" }])).await;
    let v = bob.choice(None).await;
    let both = json!({ "quick": true, "deep": true });
    assert_eq!(v["thinking"]["usual"], both);
    assert_eq!(v["models"][0]["thinking"], both);
    assert_eq!(v["models"][1]["thinking"], both);
    lists(
        &db,
        &team,
        "openrouter",
        json!([{ "id": "team-model", "thinking": some(json!(["low", "high"]), "high") }]),
    )
    .await;
    assert_eq!(
        bob.choice(None).await["thinking"]["usual"],
        json!({ "quick": true, "deep": false }),
        "it already thinks as much as it can"
    );

    // It goes with one request, and the next one is as usual.
    let (s, v) = bob.ask(json!({ "thinking": "deep" })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["run"]["thinking"], "deep");
    let (_, v) = bob.ask(json!({})).await;
    assert_eq!(v["run"]["thinking"], Value::Null);
    let (s, _) = bob.ask(json!({ "thinking": "xhigh" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn an_administrator_can_turn_off_choosing_how_much_to_think() {
    let (_, _, bob, _, _) = instance_with(&[("BRAGNAN_THINKING_CHOICE", "off")]).await;
    assert_eq!(bob.choice(None).await["thinking"]["allowed"], false);
    let (s, v) = bob.ask(json!({ "thinking": "deep" })).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("thinking", "thinking_off"))
    );
    let (s, _) = bob.ask(json!({})).await;
    assert_eq!(s, StatusCode::CREATED);
}

#[tokio::test]
async fn a_request_is_given_what_its_person_usually_gives_when_it_asks_for_it() {
    let (_, _, bob, _, _) = instance().await;
    let keep = async |usual: Value| bob.send("PATCH", "/me", json!({ "preferences": usual })).await;
    for (wrong, name) in [
        (json!({ "usual_thinking": "harder" }), "usual_thinking"),
        (json!({ "usual_budget_micros": -1 }), "usual_budget_micros"),
        (json!({ "usual_minutes": -1 }), "usual_minutes"),
    ] {
        let (s, v) = keep(wrong).await;
        assert_eq!((s, field(&v).0), (StatusCode::UNPROCESSABLE_ENTITY, name), "{v}");
    }
    let (s, v) = keep(json!({
        "usual_thinking": "deep", "usual_check": true, "usual_budget_micros": 500_000, "usual_minutes": 30,
    }))
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // A message box shows them and sends what is left of them: the server adds nothing by itself.
    let (_, v) = bob.ask(json!({})).await;
    let given = |v: &Value| {
        let run = &v["run"];
        json!([run["thinking"], run["budget_micros"], run["time_limit_min"]])
    };
    assert_eq!(given(&v), json!([null, null, null]));
    // A client without such a box asks for them, and what it says of this request goes first.
    let (_, v) = bob.ask(json!({ "usual": true })).await;
    assert_eq!(given(&v), json!(["deep", 500_000, 30]));
    let (_, v) = bob.ask(json!({ "usual": true, "thinking": "quick" })).await;
    assert_eq!(given(&v), json!(["quick", 500_000, 30]));
}

#[tokio::test]
async fn a_conversation_is_accepted_beforehand_by_its_person_until_they_take_it_back() {
    let (db, ada, bob, _, _) = instance().await;
    let (_, v) = bob.ask(json!({ "accept_all": true })).await;
    assert_eq!(v["run"]["accept_all"], true, "{v}");
    let conversation = v["run"]["conversation_id"].clone();
    let uri = format!("/runs/{}/accept-all", v["run"]["id"].as_str().unwrap());
    settle(&db).await;

    // What follows keeps it; another conversation does not have it.
    let (_, v) = bob.ask(json!({ "conversation_id": conversation })).await;
    assert_eq!(v["run"]["accept_all"], true, "{v}");
    settle(&db).await;
    let (_, v) = bob.ask(json!({ "new_topic": true })).await;
    assert_eq!(v["run"]["accept_all"], false, "{v}");
    settle(&db).await;

    let (s, _) = ada.send("PUT", &uri, json!({ "accept_all": false })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = bob.send("PUT", &uri, json!({ "accept_all": false })).await;
    assert_eq!((s, &v["accept_all"]), (StatusCode::OK, &json!(false)), "{v}");
    let (_, v) = bob.ask(json!({ "conversation_id": conversation })).await;
    assert_eq!(v["run"]["accept_all"], false, "{v}");
}

#[tokio::test]
async fn an_administrator_can_turn_off_accepting_everything() {
    let (_, _, bob, _, _) = instance_with(&[("BRAGNAN_FEATURE_ACCEPT_ALL", "off")]).await;
    let refused = (StatusCode::UNPROCESSABLE_ENTITY, ("accept_all", "feature_off"));
    let (s, v) = bob.ask(json!({ "accept_all": true })).await;
    assert_eq!((s, field(&v)), refused);
    // Taking it back is never refused.
    let (s, v) = bob.ask(json!({ "accept_all": false })).await;
    assert_eq!(s, StatusCode::CREATED);
    let uri = format!("/runs/{}/accept-all", v["run"]["id"].as_str().unwrap());
    let (s, v) = bob.send("PUT", &uri, json!({ "accept_all": true })).await;
    assert_eq!((s, field(&v)), refused);
    let (s, _) = bob.send("PUT", &uri, json!({ "accept_all": false })).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn a_request_is_launched_again_without_its_message_being_sent_twice() {
    let (db, ada, bob, _, _) = instance().await;
    let (_, v) = bob.ask(json!({})).await;
    let first = v["run"]["id"].clone();
    let uri = format!("/runs/{}/retry", first.as_str().unwrap());
    // Not while it works, whichever way.
    for anew in [false, true] {
        let (s, v) = bob.send("POST", &uri, json!({ "anew": anew })).await;
        assert_eq!(s, StatusCode::CONFLICT, "{v}");
    }
    settle(&db).await;
    let (s, _) = ada.send("POST", &uri, json!({ "anew": true })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // It was stopped: the same request goes on.
    let (s, v) = bob.send("POST", &uri, json!({})).await;
    assert_eq!(
        (s, &v["id"], &v["status"]),
        (StatusCode::OK, &first, &json!("queued")),
        "{v}"
    );
    settle(&db).await;
    // From the beginning, it is another one.
    let (s, now) = bob.send("POST", &uri, json!({ "anew": true })).await;
    assert_eq!(s, StatusCode::OK, "{now}");
    assert_ne!(now["id"], first);
    assert_eq!(now["status"], "queued", "{now}");
    settle(&db).await;

    // With what the person gave it: a goal is one again, once the first is over.
    let (s, v) = bob.ask(json!({ "goal": true })).await;
    assert_eq!((s, &v["run"]["goal"]), (StatusCode::CREATED, &json!(true)), "{v}");
    settle(&db).await;
    let uri = format!("/runs/{}/retry", v["run"]["id"].as_str().unwrap());
    let (s, v) = bob.send("POST", &uri, json!({ "anew": true })).await;
    assert_eq!((s, field(&v)), (StatusCode::CONFLICT, ("goal", "goal_under_way")));
    sqlx::query("UPDATE goals SET state = 'stopped'")
        .execute(db.system())
        .await
        .unwrap();
    let (s, v) = bob.send("POST", &uri, json!({ "anew": true })).await;
    assert_eq!((s, &v["goal"]), (StatusCode::OK, &json!(true)), "{v}");
}

#[tokio::test]
async fn a_request_is_not_answered_anew_where_messages_have_no_versions() {
    let (db, _, bob, _, _) = instance_with(&[("BRAGNAN_FEATURE_EDIT_MESSAGES", "off")]).await;
    let (_, v) = bob.ask(json!({})).await;
    settle(&db).await;
    let uri = format!("/runs/{}/retry", v["run"]["id"].as_str().unwrap());
    let (s, v) = bob.send("POST", &uri, json!({ "anew": true })).await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("anew", "feature_off"))
    );
}

#[tokio::test]
async fn a_fast_answer_is_asked_before_or_during_a_request() {
    let (db, ada, bob, _, _) = instance().await;
    let (_, v) = bob.ask(json!({ "fast": true })).await;
    assert_eq!(v["run"]["fast"], true, "{v}");
    settle(&db).await;

    // The longer work goes first when both are asked.
    let (_, v) = bob.ask(json!({ "fast": true, "research": true })).await;
    assert_eq!(
        (&v["run"]["fast"], &v["run"]["research"]),
        (&json!(false), &json!("person")),
        "{v}"
    );

    // Asked of a request at work, by its person alone: its deep research is over.
    let uri = format!("/runs/{}/limits", v["run"]["id"].as_str().unwrap());
    let (s, _) = ada.send("PATCH", &uri, json!({ "fast": true })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = bob.send("PATCH", &uri, json!({ "fast": true })).await;
    assert_eq!(
        (s, &v["fast"], &v["research"]),
        (StatusCode::OK, &json!(true), &json!(null)),
        "{v}"
    );
    let (s, v) = bob.send("PATCH", &uri, json!({ "fast": false })).await;
    assert_eq!((s, &v["fast"]), (StatusCode::OK, &json!(false)), "{v}");
}

#[tokio::test]
async fn an_administrator_can_turn_off_fast_answers() {
    let (_, _, bob, _, _) = instance_with(&[("BRAGNAN_FEATURE_FAST", "off")]).await;
    let refused = (StatusCode::UNPROCESSABLE_ENTITY, ("fast", "feature_off"));
    let (s, v) = bob.ask(json!({ "fast": true })).await;
    assert_eq!((s, field(&v)), refused);
    let (s, v) = bob.ask(json!({})).await;
    assert_eq!(s, StatusCode::CREATED);
    let uri = format!("/runs/{}/limits", v["run"]["id"].as_str().unwrap());
    let (s, v) = bob.send("PATCH", &uri, json!({ "fast": true })).await;
    assert_eq!((s, field(&v)), refused);
    // Taking the time it needs is never refused.
    let (s, _) = bob.send("PATCH", &uri, json!({ "fast": false })).await;
    assert_eq!(s, StatusCode::OK);
}
