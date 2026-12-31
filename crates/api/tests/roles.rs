#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Roles (ADR-0096): what each one may call, and who may give, write and delete them.

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, access, router};
use bragnan_core::access::{Capabilities, Capability};
use bragnan_core::config::Config;
use bragnan_db::{
    Db, Scope, sqlx,
    testing::{fresh_db, give_role},
};
use bragnan_identity::api_tokens;
use bragnan_identity::session::{self, SessionKind};
use http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use utoipa::OpenApi;
use uuid::Uuid;

struct Instance {
    db: Db,
    app: Router,
    tenant: Uuid,
}

#[derive(Clone)]
struct Person {
    id: Uuid,
    token: String,
}

async fn instance() -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-roles-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_FEATURE_CUSTOM_ROLES" => Some("on".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        // Every route is called for every role, from one address, in less than a minute.
        "BRAGNAN_API_RATE_LIMIT" => Some("0".into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let tenant = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    Instance { db, app, tenant }
}

impl Instance {
    /// An account with one of the provided roles, signed in on a device.
    async fn person(&self, name: &str, role: &str) -> Person {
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
        bragnan_identity::bootstrap::create_personal_space(
            &mut tx,
            self.tenant,
            id,
            Uuid::now_v7(),
            Uuid::now_v7(),
        )
        .await
        .unwrap();
        let issued = session::issue_in(
            &mut tx,
            self.tenant,
            id,
            SessionKind::Mobile,
            time::Duration::hours(1),
            &Default::default(),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        give_role(&self.db, id, role).await;
        Person {
            id,
            token: issued.token.expose().clone(),
        }
    }

    async fn send(&self, p: &Person, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{uri}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", p.token))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(if body.is_null() {
                String::new()
            } else {
                body.to_string()
            }))
            .unwrap();
        let res = self.app.clone().oneshot(req).await.expect("response");
        let status = res.status();
        let bytes = res.into_body().collect().await.expect("body").to_bytes();
        let v = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        (status, v)
    }

    async fn provided(&self, key: &str) -> Uuid {
        sqlx::query_scalar("SELECT provided_role($1, $2)")
            .bind(self.tenant)
            .bind(key)
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }

    async fn role(&self, by: &Person, name: &str, capabilities: &[&str]) -> Uuid {
        let (s, v) = self
            .send(
                by,
                "POST",
                "/admin/roles",
                json!({ "name": name, "capabilities": capabilities }),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["id"].as_str().unwrap().parse().unwrap()
    }

    async fn give(&self, by: &Person, to: &Person, role: Uuid) -> (StatusCode, Value) {
        self.send(
            by,
            "PUT",
            &format!("/admin/users/{}/role", to.id),
            json!({ "role_id": role }),
        )
        .await
    }
}

fn code(v: &Value) -> &str {
    v["fields"][0]["code"].as_str().unwrap_or_default()
}

/// Every call the API describes, with its parameters filled in. Not the page that sends a manifest
/// to GitHub: a browser opens it, and it answers by going back into the app.
fn calls() -> Vec<(Method, String, String)> {
    let doc = serde_json::to_value(bragnan_api::openapi::ApiDoc::openapi()).unwrap();
    let mut out = vec![];
    for (template, item) in doc["paths"].as_object().unwrap() {
        let Some(path) = template
            .strip_prefix("/api/v1")
            .filter(|p| *p != "/admin/github/manifest")
        else {
            continue;
        };
        let filled: Vec<String> = path
            .split('/')
            .map(|s| {
                if s.starts_with('{') {
                    Uuid::nil().to_string()
                } else {
                    s.to_owned()
                }
            })
            .collect();
        for m in ["get", "post", "put", "patch", "delete"] {
            if item.get(m).is_some() {
                out.push((
                    m.to_uppercase().parse().unwrap(),
                    template.clone(),
                    filled.join("/"),
                ));
            }
        }
    }
    out
}

/// The calls that answer without an account: signing in, links with a secret of their own, and what
/// other services send (signed).
const OPEN: &[&str] = &[
    "GET /apps/files/{checksum}/{path}",
    "POST /auth/login",
    "POST /auth/login/second-factor",
    "GET /auth/oidc",
    "GET /auth/oidc/callback",
    "GET /auth/oidc/start",
    "POST /auth/pair",
    "POST /auth/passkey",
    "POST /auth/passkey/options",
    "POST /auth/refresh",
    "GET /auth/robot-check",
    "POST /auth/saml/acs",
    "GET /auth/saml/finish",
    "GET /auth/saml/metadata",
    "GET /auth/saml/start",
    "GET /bank/back",
    "GET /calls/{id}",
    "GET /card-issuers/callback",
    "GET /channels/{channel}/webhook",
    "POST /channels/{channel}/webhook",
    "GET /domains/allowed",
    "GET /files/signed/{id}",
    "GET /github/callback",
    "GET /github/manifest/callback",
    "GET /github/setup",
    "POST /github/webhook",
    "POST /hooks/{id}",
    "POST /hooks/{id}/{token}",
    "POST /invitations/accept",
    "POST /invitations/preview",
    "GET /oauth/callback",
    "GET /oauth/client.json",
    "GET /players",
    "GET /providers/chatgpt/callback",
    "GET /providers/chatgpt/finish",
    "GET /providers/openrouter/callback",
    "GET /registry/index.json",
    "GET /registry/index.json.sig",
    "GET /registry/packages/{file}",
    "POST /setup/bootstrap",
    "GET /setup/status",
    "GET /share/{token}",
    "POST /shared/answer",
    "POST /shared/app",
    "POST /shared/page",
    "GET /shared/page-picture/{id}",
    "GET /shared/page/{slug}",
];
/// Refuse a wrong signature, or a wrong secret in the address, as they would refuse a stranger.
const SIGNED: &[&str] = &["POST /hooks/{id}", "POST /hooks/{id}/{token}"];

#[tokio::test]
async fn a_member_reaches_nothing_of_administration_and_a_guest_changes_nothing() {
    let i = instance().await;
    i.person("ada", "owner").await;
    let member = i.person("bob", "member").await;
    let guest = i.person("gus", "guest").await;
    let nobody = Person {
        id: Uuid::nil(),
        token: String::new(),
    };
    let mut seen = 0;
    let mut open = vec![];
    for (method, template, path) in calls() {
        // What answers without an account has no role to look at.
        let (s, _) = i.send(&nobody, method.as_str(), &path, json!({})).await;
        let name = format!("{method} {}", &template["/api/v1".len()..]);
        if s != StatusCode::UNAUTHORIZED || SIGNED.contains(&name.as_str()) {
            open.push(name);
            continue;
        }
        if template.starts_with("/api/v1/admin") {
            let (s, v) = i.send(&member, method.as_str(), &path, json!({})).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{method} {path}: {v}");
            assert_eq!(v["fields"][0]["field"], "role", "{method} {path}");
            seen += 1;
        }
        // What the list says is what happens.
        if access::needs(&method, &template)
            .check(Capabilities::default())
            .is_err()
        {
            let (s, _) = i.send(&guest, method.as_str(), &path, json!({})).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{method} {path}");
        }
    }
    assert!(seen > 80, "{seen}");
    assert_eq!(open, OPEN);
    // A guest still reads, has an account, and sees what they are.
    let (s, me) = i.send(&guest, "GET", "/me", Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(me["role"]["key"], "guest");
    assert_eq!(me["role"]["capabilities"], json!([]));
    let (s, v) = i
        .send(&guest, "PATCH", "/me", json!({ "display_name": "Gus" }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = i.send(&guest, "POST", "/runs", json!({ "text": "hi" })).await;
    assert_eq!((s, code(&v)), (StatusCode::FORBIDDEN, "ask"));
}

/// The API and the database agree on what each capability opens: someone with one alone reads
/// everything the list promises.
#[tokio::test]
async fn one_capability_opens_its_part_of_administration_and_no_other() {
    let i = instance().await;
    let ada = i.person("ada", "owner").await;
    let eve = i.person("eve", "member").await;
    for c in Capability::ALL
        .iter()
        .filter(|c| c.administration() && **c != Capability::Owners)
    {
        let role = i.role(&ada, &format!("Only {}", c.as_str()), &[c.as_str()]).await;
        let (s, v) = i.give(&ada, &eve, role).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let has: Capabilities = [*c].into_iter().collect();
        for (method, template, path) in calls() {
            if method != Method::GET || !template.starts_with("/api/v1/admin") {
                continue;
            }
            let (s, v) = i.send(&eve, "GET", &path, Value::Null).await;
            if access::needs(&method, &template).check(has).is_ok() {
                // Off until somebody turns it on: refused to everybody, whatever their role.
                if v["title"] == "The terminal is turned off." {
                    assert!(path.starts_with("/admin/terminal/"), "{path}");
                    continue;
                }
                assert_ne!(s, StatusCode::FORBIDDEN, "{} should read {path}: {v}", c.as_str());
                assert_ne!(
                    s,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "{} on {path}: {v}",
                    c.as_str()
                );
            } else {
                assert_eq!(s, StatusCode::FORBIDDEN, "{} on {path}", c.as_str());
            }
        }
    }
}

#[tokio::test]
async fn the_provided_roles_stay_as_they_are_and_one_is_written_from_a_copy() {
    let i = instance().await;
    let ada = i.person("ada", "owner").await;
    let bob = i.person("bob", "member").await;
    let (s, v) = i.send(&ada, "GET", "/admin/roles", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let keys: Vec<&str> = v["roles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "owner",
            "administrator",
            "manager",
            "member",
            "restricted",
            "guest"
        ]
    );
    assert_eq!(v["capabilities"].as_array().unwrap().len(), Capability::ALL.len());
    // The owner and the closed list hold the same capabilities.
    assert_eq!(
        v["roles"][0]["capabilities"].as_array().unwrap().len(),
        Capability::ALL.len()
    );
    let member = i.provided("member").await;
    let body = json!({ "name": "Member", "capabilities": ["ask"] });
    for (m, b) in [("PUT", body.clone()), ("DELETE", Value::Null)] {
        let (s, v) = i.send(&ada, m, &format!("/admin/roles/{member}"), b).await;
        assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "provided"), "{m}");
    }
    // Not even in the database, whoever asks.
    for q in [
        "UPDATE roles SET name = 'x' WHERE id = $1",
        "DELETE FROM roles WHERE id = $1",
    ] {
        let e = sqlx::query(q)
            .bind(member)
            .execute(i.db.system())
            .await
            .unwrap_err();
        assert!(e.to_string().contains("provided role"), "{e}");
    }

    let (s, v) = i.send(&ada, "POST", "/admin/roles", body).await;
    assert_eq!((s, code(&v)), (StatusCode::UNPROCESSABLE_ENTITY, "taken"));
    let (s, v) = i
        .send(
            &ada,
            "POST",
            "/admin/roles",
            json!({ "name": "X", "capabilities": ["owners"] }),
        )
        .await;
    assert_eq!((s, code(&v)), (StatusCode::UNPROCESSABLE_ENTITY, "invalid"));
    let interns = i.role(&ada, "Interns", &["ask", "write"]).await;
    let (s, v) = i.give(&ada, &bob, interns).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["role_id"], interns.to_string());
    // It applies to everyone who has it, at once.
    let (_, me) = i.send(&bob, "GET", "/me", Value::Null).await;
    assert_eq!(me["role"]["name"], "Interns");
    let (s, v) = i
        .send(
            &ada,
            "PUT",
            &format!("/admin/roles/{interns}"),
            json!({ "name": "Interns", "capabilities": ["ask", "audit"], "runs_at_once": 1 }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((&v["people"], &v["runs_at_once"]), (&json!(1), &json!(1)));
    let (s, v) = i.send(&bob, "GET", "/admin/audit", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let named = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["action"] == "admin.role.changed")
        .unwrap();
    assert_eq!(named["target_name"], "Interns");
    assert_eq!(named["details"], json!({ "gained": 1, "lost": 1 }));
    // In use, it stays.
    let uri = format!("/admin/roles/{interns}");
    let (s, v) = i.send(&ada, "DELETE", &uri, Value::Null).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "in_use"));
    i.give(&ada, &bob, member).await;
    let (s, v) = i.send(&ada, "DELETE", &uri, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
}

#[tokio::test]
async fn nobody_gives_more_than_they_have_nor_changes_their_own_role() {
    let i = instance().await;
    let ada = i.person("ada", "owner").await;
    let max = i.person("max", "manager").await;
    let tom = i.person("tom", "administrator").await;
    let bob = i.person("bob", "member").await;
    let of = async |k: &str| i.provided(k).await;
    let (owner, administrator, restricted) = (
        of("owner").await,
        of("administrator").await,
        of("restricted").await,
    );

    for (by, to, role, refused) in [
        (&ada, &ada, restricted, "self"),
        (&tom, &ada, restricted, "above_you"),
        (&tom, &bob, owner, "role_above_yours"),
        (&max, &tom, restricted, "above_you"),
        (&max, &bob, administrator, "role_above_yours"),
        (&tom, &bob, Uuid::nil(), "invalid"),
    ] {
        let (s, v) = i.give(by, to, role).await;
        assert_eq!((s, code(&v)), (StatusCode::UNPROCESSABLE_ENTITY, refused));
    }
    let (s, v) = i.give(&max, &bob, restricted).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = i.give(&bob, &max, restricted).await;
    assert_eq!((s, code(&v)), (StatusCode::FORBIDDEN, "people"));
    // The list says which ones one may change.
    let (_, v) = i.send(&max, "GET", "/admin/users", Value::Null).await;
    let changeable: Vec<(&str, bool)> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["display_name"].as_str().unwrap(),
                a["changeable"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        changeable,
        [("ada", false), ("max", false), ("tom", false), ("bob", true)]
    );
    // Managers read the roles they may give; they do not write any.
    let (s, v) = i.send(&max, "GET", "/admin/roles", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["roles"][1]["givable"], false);
    assert_eq!(v["roles"][3]["givable"], true);
    let (s, _) = i
        .send(
            &max,
            "POST",
            "/admin/roles",
            json!({ "name": "R", "capabilities": ["ask"] }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Someone who writes roles but may not buy cannot write one that buys, nor change their own.
    let writer = i.role(&ada, "Writer", &["roles", "ask"]).await;
    i.give(&ada, &max, writer).await;
    let (s, v) = i
        .send(
            &max,
            "POST",
            "/admin/roles",
            json!({ "name": "Buyers", "capabilities": ["payments"] }),
        )
        .await;
    assert_eq!((s, code(&v)), (StatusCode::FORBIDDEN, "role_above_yours"));
    let (s, v) = i
        .send(
            &max,
            "PUT",
            &format!("/admin/roles/{writer}"),
            json!({ "name": "Writer", "capabilities": ["roles", "ask"], "runs_at_once": 9 }),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    // Limits count as well: with one, one cannot give a role without.
    let (s, v) = i
        .send(
            &ada,
            "PUT",
            &format!("/admin/roles/{writer}"),
            json!({ "name": "Writer", "capabilities": ["roles", "ask"], "limit_micros": 70, "limit_period": "week" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    for (limit, ok) in [(Value::Null, false), (json!(11), false), (json!(10), true)] {
        let (s, v) = i
            .send(
                &max,
                "POST",
                "/admin/roles",
                json!({ "name": format!("Day {limit}"), "capabilities": ["ask"],
                        "limit_micros": limit, "limit_period": "day" }),
            )
            .await;
        assert_eq!(s == StatusCode::CREATED, ok, "{limit}: {v}");
    }
    // An owner can leave the role to someone else, who can then take it from them.
    assert_eq!(i.give(&ada, &tom, owner).await.0, StatusCode::OK);
    assert_eq!(i.give(&tom, &ada, administrator).await.0, StatusCode::OK);
    assert_eq!(code(&i.give(&tom, &tom, administrator).await.1), "self");
}

#[tokio::test]
async fn an_invitation_gives_a_role_its_sender_may_still_give() {
    let i = instance().await;
    let ada = i.person("ada", "owner").await;
    let tom = i.person("tom", "administrator").await;
    let invite = async |by: &Person, email: &str, role: Option<Uuid>| {
        i.send(
            by,
            "POST",
            "/invitations",
            json!({ "email": email, "account_role_id": role }),
        )
        .await
    };
    let accept = async |v: &Value, name: &str| {
        let token = v["link"]
            .as_str()
            .unwrap()
            .split("token=")
            .nth(1)
            .unwrap()
            .to_owned();
        let nobody = Person {
            id: Uuid::nil(),
            token: String::new(),
        };
        i.send(
            &nobody,
            "POST",
            "/invitations/accept",
            json!({ "token": token, "display_name": name, "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        )
        .await
        .0
    };
    let role_of = async |email: &str| -> String {
        sqlx::query_scalar(
            "SELECT r.key FROM users u JOIN roles r ON r.id = u.role_id WHERE u.email = $1::citext",
        )
        .bind(email)
        .fetch_one(i.db.system())
        .await
        .unwrap()
    };
    let (s, v) = invite(&tom, "x@example.test", Some(i.provided("owner").await)).await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, "role_above_yours")
    );
    let (s, guest) = invite(&tom, "gus@example.test", Some(i.provided("guest").await)).await;
    assert_eq!(s, StatusCode::CREATED, "{guest}");
    let (_, plain) = invite(&tom, "pat@example.test", None).await;
    let (_, high) = invite(&tom, "sam@example.test", Some(i.provided("administrator").await)).await;
    assert_eq!(accept(&guest, "Gus").await, StatusCode::NO_CONTENT);
    assert_eq!(role_of("gus@example.test").await, "guest");
    assert_eq!(accept(&plain, "Pat").await, StatusCode::NO_CONTENT);
    assert_eq!(role_of("pat@example.test").await, "member");
    // Tom becomes a manager: the administrator he invited is not let in any more.
    assert_eq!(
        i.give(&ada, &tom, i.provided("manager").await).await.0,
        StatusCode::OK
    );
    assert_eq!(accept(&high, "Sam").await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_token_stops_with_the_capability_and_never_runs_the_instance() {
    let i = instance().await;
    let ada = i.person("ada", "owner").await;
    let bob = i.person("bob", "administrator").await;
    // As the screen does once the password is checked again.
    let scope = Scope {
        tenant_id: i.tenant,
        user_id: bob.id,
    };
    let mut tx = i.db.scoped(scope).await.unwrap();
    let (_, secret) = api_tokens::create(
        &mut tx,
        scope,
        "ci",
        api_tokens::Access::Full,
        30,
        &Default::default(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let token = Person {
        id: bob.id,
        token: secret.expose().clone(),
    };
    assert_eq!(
        i.send(&token, "GET", "/tasks", Value::Null).await.0,
        StatusCode::OK
    );
    assert_eq!(
        i.send(&token, "GET", "/admin/users", Value::Null).await.0,
        StatusCode::FORBIDDEN
    );
    i.give(&ada, &bob, i.provided("restricted").await).await;
    assert_eq!(
        i.send(&token, "GET", "/tasks", Value::Null).await.0,
        StatusCode::UNAUTHORIZED
    );
}

/// `Unit::capability` and `instance_option_capability` say the same.
#[tokio::test]
async fn settings_ask_for_the_same_capability_in_the_database() {
    let db = fresh_db().await;
    for u in bragnan_settings::UNITS {
        let sql: String = sqlx::query_scalar("SELECT instance_option_capability($1)")
            .bind(u.id)
            .fetch_one(db.system())
            .await
            .unwrap();
        assert_eq!(sql, u.capability().as_str(), "{}", u.id);
    }
}
