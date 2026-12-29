#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sharing a model provider with everyone, and taking it back (administrators only).

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_agent::routing::{self, Profile, RouteOwner};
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

    async fn add(&self, body: Value) -> String {
        let (s, v) = self.send("POST", "/providers", body).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["id"].as_str().unwrap().to_owned()
    }

    async fn share(&self, id: &str, shared: bool) -> (StatusCode, Value) {
        self.send("PATCH", &format!("/providers/{id}"), json!({ "shared": shared }))
            .await
    }

    async fn provider(&self, id: &str) -> Option<Value> {
        let (_, list) = self.send("GET", "/providers", Value::Null).await;
        list.as_array().unwrap().iter().find(|p| p["id"] == id).cloned()
    }

    async fn impact(&self, id: &str) -> (StatusCode, Value) {
        self.send("GET", &format!("/providers/{id}/sharing"), Value::Null)
            .await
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

/// An instance with an administrator, Ada, and a member, Bob.
async fn instance() -> (Db, Person, Person) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-sharing-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let mut state = AppState::new(cfg, db.clone(), envelope);
    state.model_stand_in = Some(bragnan_providers::testing::serve().await);
    let app = router(state);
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
    (db, ada, bob)
}

/// The model Bob's work in his own space uses first.
async fn model_of(db: &Db, who: &Person) -> Option<String> {
    let mut tx = db.scoped(who.scope).await.unwrap();
    let ws: Uuid = sqlx::query_scalar(
        "SELECT w.id FROM workspaces w JOIN memberships m ON m.workspace_id = w.id
         WHERE m.user_id = $1 AND w.kind = 'personal'",
    )
    .bind(who.scope.user_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let choices = routing::choices(&mut tx, who.scope, ws).await.unwrap();
    choices.main.ok()??.first().map(|c| c.model.clone())
}

fn code(v: &Value) -> (&str, &str) {
    (
        v["fields"][0]["field"].as_str().unwrap_or_default(),
        v["fields"][0]["code"].as_str().unwrap_or_default(),
    )
}

#[tokio::test]
async fn an_administrator_takes_a_shared_provider_back_and_shares_it_again() {
    let (db, ada, bob) = instance().await;
    let key = "sk-0123456789abcdef";
    let used = ada
        .add(json!({ "kind": "openai", "label": "Team", "api_key": key, "default_model": "used-model", "shared": true }))
        .await;
    let other = ada
        .add(json!({ "kind": "mistral", "api_key": key, "default_model": "other-model", "shared": true }))
        .await;
    let own = ada
        .add(json!({ "kind": "openrouter", "api_key": key, "default_model": "own-model" }))
        .await;

    // Bob chose it for his work and his voice; a workspace he belongs to uses it too.
    let id: Uuid = used.parse().unwrap();
    let mut tx = db.scoped(bob.scope).await.unwrap();
    routing::set_routes(
        &mut tx,
        bob.scope,
        RouteOwner::User,
        Profile::Balanced,
        &[(id, "used-model".into())],
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let voice = json!({ "mode": "provider", "provider_id": used, "rate": 1.0, "speak_replies": false, "conversation": false });
    let (s, v) = bob.send("PUT", "/voice/settings", voice).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let family = Uuid::now_v7();
    for q in [
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'family', 'Family', $3)",
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($2, $1, $3, 'owner')",
        "INSERT INTO model_routes (id, tenant_id, workspace_id, profile, position, provider_id, model)
         SELECT gen_random_uuid(), $2, $1, 'balanced', 0, p.id, 'used-model' FROM model_providers p
         WHERE p.label = 'Team' AND $3::uuid IS NOT NULL",
    ] {
        sqlx::query(q)
            .bind(family)
            .bind(bob.scope.tenant_id)
            .bind(bob.scope.user_id)
            .execute(db.system())
            .await
            .unwrap();
    }
    let (s, v) = ada
        .send(
            "POST",
            "/models/prices",
            json!({ "provider_id": used, "model": "used-model", "input_per_mtok": 1, "output_per_mtok": 2 }),
        )
        .await;
    assert!(s.is_success(), "{v}");
    assert_eq!(model_of(&db, &bob).await.as_deref(), Some("used-model"));

    // Administrators see what depends on it, as counts; nobody else does.
    let (s, v) = ada.impact(&used).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        v,
        json!({ "people": 1, "by_default": 1, "workspaces": 1, "voice": 1, "blocked": null })
    );
    assert_eq!(
        ada.impact(&other).await.1,
        json!({ "people": 0, "by_default": 0, "workspaces": 0, "voice": 0, "blocked": null })
    );
    assert_eq!(bob.impact(&used).await.0, StatusCode::FORBIDDEN);
    assert_eq!(bob.share(&used, false).await.0, StatusCode::FORBIDDEN);
    assert!(bob.provider(&used).await.is_some());

    // Taken back: Ada's own, with its key. She already had a default provider of her own.
    let (s, v) = ada.share(&used, false).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (
            v["shared"].as_bool(),
            v["is_default"].as_bool(),
            v["editable"].as_bool(),
            v["has_key"].as_bool()
        ),
        (Some(false), Some(false), Some(true), Some(true))
    );
    assert_eq!(ada.provider(&own).await.unwrap()["is_default"], true);

    // Bob no longer sees it nor its prices; his work falls back, his voice says what to do.
    assert!(bob.provider(&used).await.is_none());
    let (_, prices) = bob.send("GET", "/models/prices", Value::Null).await;
    assert!(!prices.to_string().contains(&used), "{prices}");
    assert_eq!(model_of(&db, &bob).await.as_deref(), Some("other-model"));
    let (s, v) = bob.send("POST", "/voice/speak", json!({ "text": "Hi" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(v["title"].as_str().unwrap().contains("My Bragnan → Voice"), "{v}");

    // Shared again: another provider became the shared default meanwhile and keeps that place.
    let (s, _) = ada
        .send(
            "PATCH",
            &format!("/providers/{other}"),
            json!({ "is_default": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = ada.share(&used, true).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["shared"].as_bool(), v["is_default"].as_bool()),
        (Some(true), Some(false))
    );
    assert_eq!(model_of(&db, &bob).await.as_deref(), Some("used-model"));
    // Sharing what is shared changes nothing.
    assert_eq!(ada.share(&used, true).await.0, StatusCode::OK);

    let changes: Vec<Value> = sqlx::query_scalar(
        "SELECT metadata->'shared' FROM audit_log
         WHERE action = 'provider.update' AND target_id = $1 AND metadata ? 'shared' ORDER BY id",
    )
    .bind(&used)
    .fetch_all(db.system())
    .await
    .unwrap();
    assert_eq!(changes, vec![json!(false), json!(true)]);
}

#[tokio::test]
async fn a_provider_the_instance_needs_stays_shared() {
    let (db, ada, _) = instance().await;
    let key = "sk-0123456789abcdef";

    // Memory search uses it.
    let memory = ada
        .add(json!({ "kind": "openai", "api_key": key, "shared": true }))
        .await;
    let (s, v) = ada
        .send(
            "PUT",
            "/admin/embeddings",
            json!({ "mode": "provider", "provider_id": memory, "model": "embed-1", "allow_remote": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(ada.impact(&memory).await.1["blocked"], "memory_search");
    let (s, v) = ada.share(&memory, false).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, ("shared", "memory_search")));
    let (s, _) = ada
        .send(
            "PUT",
            "/admin/embeddings",
            json!({ "mode": "off", "provider_id": null, "model": null }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ada.share(&memory, false).await.0, StatusCode::OK);

    // Private addresses are for shared providers: these would stop working.
    let local = [
        json!({ "kind": "ollama", "shared": true, "allow_private": true, "skip_test": true }),
        json!({ "kind": "openai_compatible", "base_url": "http://192.168.1.20:8000/v1", "shared": true, "allow_private": true, "skip_test": true }),
    ];
    for body in local {
        let id = ada.add(body).await;
        assert_eq!(ada.impact(&id).await.1["blocked"], "private_address");
        let (s, v) = ada.share(&id, false).await;
        assert_eq!(
            (s, code(&v)),
            (StatusCode::CONFLICT, ("shared", "private_address"))
        );
        assert_eq!(ada.provider(&id).await.unwrap()["shared"], true);
    }
    // The offline model has no address at all, whatever the form asked for it.
    let offline = ada
        .add(json!({ "kind": "fake", "shared": true, "allow_private": true }))
        .await;
    assert_eq!(ada.impact(&offline).await.1["blocked"], Value::Null);
    // One that was only allowed to, and has a public address, keeps working without it.
    let id = ada
        .add(json!({ "kind": "openai_compatible", "base_url": "https://1.1.1.1/v1", "shared": true, "allow_private": true, "skip_test": true }))
        .await;
    let (s, v) = ada.share(&id, false).await;
    assert_eq!((s, v["allow_private"].as_bool()), (StatusCode::OK, Some(false)));

    // The host's provider is for everyone.
    let hosted = ada
        .add(json!({ "kind": "openai", "api_key": key, "shared": true }))
        .await;
    sqlx::query("UPDATE model_providers SET managed = true WHERE id = $1::uuid")
        .bind(&hosted)
        .execute(db.system())
        .await
        .unwrap();
    assert_eq!(ada.impact(&hosted).await.1["blocked"], "managed");
    let (s, v) = ada.share(&hosted, false).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, ("shared", "managed")));
}

#[tokio::test]
async fn sharing_stays_within_the_tenant_and_with_administrators() {
    let (db, ada, bob) = instance().await;
    let key = "sk-0123456789abcdef";
    let mine = bob.add(json!({ "kind": "openai", "api_key": key })).await;
    assert_eq!(bob.share(&mine, true).await.0, StatusCode::FORBIDDEN);
    assert_eq!(bob.provider(&mine).await.unwrap()["shared"], false);
    // Someone's personal provider does not exist for an administrator.
    assert_eq!(ada.share(&mine, true).await.0, StatusCode::NOT_FOUND);
    assert_eq!(ada.impact(&mine).await.0, StatusCode::NOT_FOUND);

    let (tenant, user, theirs) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    for q in [
        "INSERT INTO tenants (id, name) SELECT $1, 'other' WHERE $2::uuid <> $3::uuid",
        "INSERT INTO users (id, tenant_id, email, display_name, role_id)
         SELECT $2, $1, 'eve@example.test', 'Eve', provided_role($1, 'owner') WHERE $3::uuid IS NOT NULL",
        "INSERT INTO model_providers (id, tenant_id, kind, label, created_by) VALUES ($3, $1, 'openai', 'Theirs', $2)",
    ] {
        sqlx::query(q)
            .bind(tenant)
            .bind(user)
            .bind(theirs)
            .execute(db.system())
            .await
            .unwrap();
    }
    let theirs = theirs.to_string();
    assert_eq!(ada.share(&theirs, false).await.0, StatusCode::NOT_FOUND);
    assert_eq!(ada.impact(&theirs).await.0, StatusCode::NOT_FOUND);

    // The counts themselves answer only those whose role covers the models, whatever the caller.
    let mut tx = db.scoped(bob.scope).await.unwrap();
    let e = sqlx::query("SELECT * FROM provider_sharing_impact($1::uuid)")
        .bind(&mine)
        .fetch_one(&mut *tx)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("your role does not let you see"), "{e}");
}

/// OpenRouter is told that the requests come from Bragnan, until whoever added it says otherwise (ADR-0240).
#[tokio::test]
async fn openrouter_is_told_of_the_project_until_it_is_turned_off() {
    let (_db, ada, bob) = instance().await;
    let key = "sk-0123456789abcdef";
    let new = |more: Value| {
        let mut body = json!({ "kind": "openrouter", "api_key": key });
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        body
    };
    let said_nothing = ada.add(new(json!({ "shared": true }))).await;
    let refused = ada.add(new(json!({ "names_app": false }))).await;
    assert_eq!(ada.provider(&said_nothing).await.unwrap()["names_app"], true);
    assert_eq!(ada.provider(&refused).await.unwrap()["names_app"], false);

    let off = json!({ "names_app": false });
    let uri = format!("/providers/{said_nothing}");
    // A shared service is the administrators' to change.
    assert_ne!(bob.send("PATCH", &uri, off.clone()).await.0, StatusCode::OK);
    let (s, v) = ada.send("PATCH", &uri, off).await;
    assert_eq!((s, v["names_app"].as_bool()), (StatusCode::OK, Some(false)));
    // Another change leaves it as it was.
    let (s, v) = ada.send("PATCH", &uri, json!({ "label": "Ours" })).await;
    assert_eq!((s, v["names_app"].as_bool()), (StatusCode::OK, Some(false)));
}

/// The order of the providers (ADR-0251): the first that answers is the default, the others take over in this order.
#[tokio::test]
async fn the_order_of_providers_says_who_answers_and_who_takes_over() {
    let (db, ada, bob) = instance().await;
    let new = |label: &str, shared: bool| {
        json!({ "kind": "deepseek", "label": label, "api_key": "sk-test-0123456789",
                "default_model": format!("{label}-model"), "shared": shared })
    };
    let (one, two, three) = (
        ada.add(new("one", false)).await,
        ada.add(new("two", false)).await,
        ada.add(new("three", false)).await,
    );
    let (lent, other) = (
        ada.add(new("lent", true)).await,
        ada.add(new("other", true)).await,
    );
    let labels = async |p: &Person| -> Vec<String> {
        let (_, list) = p.send("GET", "/providers", Value::Null).await;
        let of = |v: &Value| v["label"].as_str().unwrap().to_owned();
        list.as_array().unwrap().iter().map(of).collect()
    };
    let takes_over = async || -> Vec<String> {
        let mut tx = db.scoped(ada.scope).await.unwrap();
        let ws: Uuid = sqlx::query_scalar("SELECT workspace_id FROM memberships WHERE user_id = $1 LIMIT 1")
            .bind(ada.scope.user_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let main = routing::choices(&mut tx, ada.scope, ws)
            .await
            .unwrap()
            .main
            .unwrap()
            .unwrap();
        let others = routing::others(&mut tx, ada.scope, ws, &main, false)
            .await
            .unwrap();
        main.into_iter().chain(others).map(|c| c.model).collect()
    };
    assert_eq!(labels(&ada).await, ["one", "two", "three", "lent", "other"]);

    let (s, v) = ada
        .send("PUT", "/providers/order", json!({ "ids": [three, one, two] }))
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert_eq!(labels(&ada).await, ["three", "one", "two", "lent", "other"]);
    assert_eq!(ada.provider(&three).await.unwrap()["is_default"], true);
    assert_eq!(ada.provider(&one).await.unwrap()["is_default"], false);
    assert_eq!(
        takes_over().await,
        [
            "three-model",
            "one-model",
            "two-model",
            "lent-model",
            "other-model"
        ]
    );

    // One that is off cannot answer: the one below it is the default.
    let (s, _) = ada
        .send("PATCH", &format!("/providers/{two}"), json!({ "enabled": false }))
        .await;
    assert_eq!(s, StatusCode::OK);
    ada.send("PUT", "/providers/order", json!({ "ids": [two, one, three] }))
        .await;
    assert_eq!(ada.provider(&one).await.unwrap()["is_default"], true);

    // Those lent to everyone have an order of their own, that administrators choose.
    let turned = json!({ "ids": [other, lent] });
    let (s, _) = bob.send("PUT", "/providers/order", turned.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(labels(&bob).await, ["lent", "other"]);
    let (s, _) = ada.send("PUT", "/providers/order", turned).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(labels(&bob).await, ["other", "lent"]);
    assert_eq!(ada.provider(&one).await.unwrap()["is_default"], true);

    // Never both kinds, twice the same, nothing, nor somebody else's.
    for ids in [
        json!([one, lent]),
        json!([one, one]),
        json!([]),
        json!([Uuid::now_v7()]),
    ] {
        let (s, _) = ada.send("PUT", "/providers/order", json!({ "ids": ids })).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{ids}");
    }
    let (s, _) = bob.send("PUT", "/providers/order", json!({ "ids": [one] })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

/// What is left at a service (ADR-0252): said to who has the key, never to who only uses it, and nothing when it refuses.
#[tokio::test]
async fn what_is_left_at_a_service_is_said_to_who_has_its_key() {
    let (_db, ada, bob) = instance().await;
    let left =
        async |p: &Person, id: &str| p.send("GET", &format!("/providers/{id}/left"), Value::Null).await;
    let deepseek =
        |shared: bool| json!({ "kind": "deepseek", "api_key": "sk-test-0123456789", "shared": shared });
    let nothing = json!({ "credit": null, "limits": [], "exhausted": false });

    let lent = ada.add(deepseek(true)).await;
    let (s, v) = left(&ada, &lent).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["credit"], json!({ "amount": 12.5, "currency": "USD" }));
    assert_eq!(v["exhausted"], false);
    assert_eq!(left(&bob, &lent).await.0, StatusCode::FORBIDDEN);

    let own = bob.add(deepseek(false)).await;
    assert_eq!(left(&bob, &own).await.1["credit"]["amount"], 12.5);
    assert_eq!(left(&ada, &own).await.0, StatusCode::NOT_FOUND);

    // One that documents nothing, and one that answers something else.
    for kind in ["mistral", "novita"] {
        let id = ada
            .add(json!({ "kind": kind, "api_key": "sk-test-0123456789" }))
            .await;
        assert_eq!(left(&ada, &id).await, (StatusCode::OK, nothing.clone()), "{kind}");
    }
}
