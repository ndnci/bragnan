#![allow(clippy::unwrap_used, clippy::expect_used)]
//! How much the assistant does without asking (ADR-0097): chosen on the first visit, changed in
//! Administration, followed or not by a role. What the assistant then does is covered by
//! crates/agent/tests/executor.rs.

use std::{collections::HashMap, sync::Arc};

use axum::{Router, body::Body};
use bragnan_agent::autonomy;
use bragnan_api::{AppState, live::Live};
use bragnan_core::access::Capability;
use bragnan_db::{
    Db, Scope, sqlx,
    testing::{fresh_db, give_role},
};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_identity::session::{self, SessionKind};
use bragnan_settings::Environment;
use bragnan_vault::{Envelope, Keyring};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

struct Instance {
    live: Arc<Live>,
    app: Router,
    db: Db,
    tenant: Uuid,
    /// The owner's session.
    owner: String,
    status_before: Value,
}

async fn ask(app: &Router, token: Option<&str>, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(format!("/api/v1{uri}"))
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    let body = if body.is_null() {
        Body::empty()
    } else {
        Body::from(body.to_string())
    };
    let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn sign_in(db: &Db, tenant: Uuid, user: Uuid) -> String {
    let mut tx = db.system().begin().await.unwrap();
    let issued = session::issue_in(
        &mut tx,
        tenant,
        user,
        SessionKind::Mobile,
        time::Duration::hours(1),
        &Default::default(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    issued.token.expose().clone()
}

/// A new instance where the installer was told `installer`, and the first visit `chosen`.
async fn instance(installer: Option<&str>, chosen: Option<&str>) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-autonomy-{}", Uuid::now_v7()));
    let mut vars: HashMap<String, String> = [
        ("BRAGNAN_MODE", "test"),
        ("BRAGNAN_FEATURE_CUSTOM_ROLES", "on"),
        ("BRAGNAN_PUBLIC_URL", "http://localhost:3000"),
        ("DATABASE_URL", "postgres://unused"),
        ("BRAGNAN_STORAGE_DIR", storage.to_str().unwrap()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    if let Some(mode) = installer {
        vars.insert("BRAGNAN_INSTALL_MODE".into(), mode.into());
    }
    let environment = Environment::new(move |k| vars.get(k).cloned());
    let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [8u8; 32])));
    let cfg = environment.load(db.system(), &envelope).await.expect("config");
    let live = Live::new(AppState {
        environment,
        ..AppState::new(cfg, db.clone(), envelope)
    });
    let app = live.service();
    let (_, status_before) = ask(&app, None, "GET", "/setup/status", Value::Null).await;
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let mut body = json!({ "token": token.expose(), "email": "ada@example.test",
        "password": "correct horse battery staple", "display_name": "Ada" });
    if let Some(mode) = chosen {
        body["mode"] = json!(mode);
    }
    let (s, v) = ask(&app, None, "POST", "/setup/bootstrap", body).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (tenant, user): (Uuid, Uuid) = sqlx::query_as("SELECT tenant_id, id FROM users")
        .fetch_one(db.system())
        .await
        .unwrap();
    let owner = sign_in(&db, tenant, user).await;
    Instance {
        live,
        app,
        db,
        tenant,
        owner,
        status_before,
    }
}

impl Instance {
    async fn by(&self, token: &str, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        ask(&self.app, Some(token), method, uri, body).await
    }

    async fn owner(&self, method: &str, uri: &str, body: Value) -> Value {
        let (s, v) = self.by(&self.owner, method, uri, body).await;
        assert!(s.is_success(), "{method} {uri}: {s} {v}");
        v
    }

    async fn person(&self, name: &str, role: &str) -> (Scope, String) {
        let id = Uuid::now_v7();
        let mut tx = self.db.system().begin().await.unwrap();
        sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, $4)")
            .bind(id)
            .bind(self.tenant)
            .bind(format!("{name}@example.test"))
            .bind(name)
            .execute(&mut *tx)
            .await
            .unwrap();
        bootstrap::create_personal_space(&mut tx, self.tenant, id, Uuid::now_v7(), Uuid::now_v7())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        give_role(&self.db, id, role).await;
        let scope = Scope {
            tenant_id: self.tenant,
            user_id: id,
        };
        (scope, sign_in(&self.db, self.tenant, id).await)
    }

    async fn free(&self, scope: Scope) -> bool {
        let mut tx = self.db.scoped(scope).await.unwrap();
        autonomy::mine(&mut tx).await.unwrap().free
    }

    fn learning(&self) -> &'static str {
        self.live.state().cfg.learning.as_str()
    }
}

#[tokio::test]
async fn the_first_visit_starts_from_what_the_installer_was_told() {
    // Nothing said anywhere: the assistant asks, and what it learns follows the mode (ADR-0108).
    let i = instance(None, None).await;
    assert_eq!(i.status_before["install_mode"], "careful");
    let v = i.owner("GET", "/admin/autonomy", Value::Null).await;
    assert_eq!((&v["mode"], &v["learning"]), (&json!("careful"), &json!("mode")));
    let (_, after) = ask(&i.app, None, "GET", "/setup/status", Value::Null).await;
    assert_eq!(
        after,
        json!({ "accent": "violet", "initialized": true, "install_mode": null })
    );

    // The installer's answer stands when the first visit says nothing, and yields otherwise.
    let i = instance(Some("free"), None).await;
    assert_eq!(i.status_before["install_mode"], "free");
    let v = i.owner("GET", "/admin/autonomy", Value::Null).await;
    assert_eq!((&v["mode"], &v["learning"]), (&json!("free"), &json!("mode")));
    assert_eq!(i.learning(), "mode");
    let i = instance(Some("free"), Some("free_for_admins")).await;
    let v = i.owner("GET", "/admin/autonomy", Value::Null).await;
    assert_eq!(
        (&v["mode"], &v["learning"]),
        (&json!("free_for_admins"), &json!("mode"))
    );
}

#[tokio::test]
async fn a_mode_fills_in_settings_that_can_all_be_changed_afterwards() {
    let i = instance(None, None).await;
    let (ada, ada_token) = i.person("admin", "administrator").await;
    let (bob, bob_token) = i.person("bob", "member").await;
    assert!(!i.free(ada).await && !i.free(bob).await);

    let v = i
        .owner(
            "PUT",
            "/admin/autonomy/mode",
            json!({ "mode": "free_for_admins" }),
        )
        .await;
    assert_eq!(v["mode"], "free_for_admins");
    assert!(i.free(ada).await && !i.free(bob).await);
    let (_, tools) = i.by(&ada_token, "GET", "/tools", Value::Null).await;
    assert_eq!(tools["free"], true);
    let (_, tools) = i.by(&bob_token, "GET", "/tools", Value::Null).await;
    assert_eq!(tools["free"], false);
    // What it learns is applied without asking only where it is free.
    let (_, learning) = i.by(&ada_token, "GET", "/skills/learning", Value::Null).await;
    assert_eq!(learning, json!({ "instance": "all", "mode": "all" }));
    let (_, learning) = i.by(&bob_token, "GET", "/skills/learning", Value::Null).await;
    assert_eq!(learning, json!({ "instance": "apply", "mode": "apply" }));

    let v = i
        .owner("PUT", "/admin/autonomy/mode", json!({ "mode": "free" }))
        .await;
    assert_eq!((&v["mode"], &v["learning"]), (&json!("free"), &json!("mode")));
    assert!(i.free(bob).await);

    // One setting changed by hand: it is not a mode any more, and nothing else moved.
    let mut settings = v["settings"].clone();
    settings["ask_erase"] = json!(false);
    let v = i.owner("PUT", "/admin/autonomy", settings.clone()).await;
    assert_eq!((&v["mode"], &v["settings"]), (&Value::Null, &settings));
    assert_eq!(v["learning"], "mode");

    // Back to careful.
    let v = i
        .owner("PUT", "/admin/autonomy/mode", json!({ "mode": "careful" }))
        .await;
    assert_eq!((&v["mode"], &v["learning"]), (&json!("careful"), &json!("mode")));
    assert!(!i.free(ada).await);

    let changes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.autonomy.changed'")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert_eq!(changes, 4);

    // Not for someone whose role does not cover what Bragnan may do, through the API or under it.
    let (_, manager) = i.person("manager", "manager").await;
    for token in [&bob_token, &manager] {
        for (method, uri, body) in [
            ("GET", "/admin/autonomy", Value::Null),
            ("PUT", "/admin/autonomy", settings.clone()),
            ("PUT", "/admin/autonomy/mode", json!({ "mode": "free" })),
        ] {
            assert_eq!(i.by(token, method, uri, body).await.0, StatusCode::FORBIDDEN);
        }
    }
    let mut tx = i.db.scoped(bob).await.unwrap();
    assert!(
        autonomy::save(&mut tx, bob, autonomy::Mode::Free.settings())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_role_follows_the_instance_or_says_otherwise() {
    let i = instance(None, Some("free_for_admins")).await;
    let role = async |name: &str, capabilities: &[&str], autonomy: Value| {
        i.by(
            &i.owner,
            "POST",
            "/admin/roles",
            json!({ "name": name, "capabilities": capabilities, "autonomy": autonomy }),
        )
        .await
    };
    let (bob, bob_token) = i.person("bob", "member").await;
    let have = async |id: &Value| {
        sqlx::query("UPDATE users SET role_id = $2::uuid WHERE id = $1")
            .bind(bob.user_id)
            .bind(id.as_str().unwrap())
            .execute(i.db.system())
            .await
            .unwrap();
        i.free(bob).await
    };

    // A role is one of the people who run the instance exactly when it has one of their
    // capabilities: the database and the code hold the same list.
    for c in Capability::ALL {
        if *c == Capability::Owners {
            continue;
        }
        let (s, v) = role(&format!("only {}", c.as_str()), &[c.as_str()], Value::Null).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        assert_eq!(v["autonomy"], Value::Null);
        assert_eq!(have(&v["id"]).await, c.administration(), "{}", c.as_str());
    }

    let (_, freer) = role("Researchers", &["ask", "write"], json!("free")).await;
    assert!(have(&freer["id"]).await);
    let (_, me) = i.by(&bob_token, "GET", "/me", Value::Null).await;
    assert_eq!(me["role"]["free"], true, "{me}");
    let (_, wary) = role("Wary administrators", &["people", "ask"], json!("careful")).await;
    assert!(!have(&wary["id"]).await);
    assert_eq!(
        role("Odd", &["ask"], json!("wild")).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // Someone careful who writes roles cannot make a freer one, nor give it.
    let (_, keeper) = role("Keepers", &["roles", "people", "ask", "write"], json!("careful")).await;
    have(&keeper["id"]).await;
    let (s, v) = i
        .by(
            &bob_token,
            "POST",
            "/admin/roles",
            json!({ "name": "Mine", "capabilities": ["ask"], "autonomy": "free" }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    // Carol may do less than Bob: he gives her roles, not that one.
    let (carol, _) = i.person("carol", "member").await;
    let (_, small) = role("Helpers", &["ask"], json!("careful")).await;
    sqlx::query("UPDATE users SET role_id = $2::uuid WHERE id = $1")
        .bind(carol.user_id)
        .bind(small["id"].as_str().unwrap())
        .execute(i.db.system())
        .await
        .unwrap();
    let (s, v) = i
        .by(
            &bob_token,
            "PUT",
            &format!("/admin/users/{}/role", carol.user_id),
            json!({ "role_id": freer["id"] }),
        )
        .await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("role_above_yours"))
    );
}
