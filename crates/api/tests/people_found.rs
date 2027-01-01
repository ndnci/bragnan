#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Inviting somebody who has an account here, by name (ADR-0302): whom each person finds, what they never learn, and what
//! the person invited is told.

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{
    Db, sqlx,
    testing::{fresh_db, give_role},
};
use bragnan_identity::session::{self, SessionKind};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

struct Instance {
    db: Db,
    tenant: Uuid,
}

#[derive(Clone)]
struct Person {
    id: Uuid,
    token: String,
}

/// The app with this setting; the same database serves it with another.
fn app(db: &Db, found: &'static str) -> Router {
    let storage = std::env::temp_dir().join(format!("bragnan-people-found-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_API_RATE_LIMIT" => Some("0".into()),
        "BRAGNAN_PEOPLE_FOUND" => Some(found.into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    router(AppState::new(cfg, db.clone(), envelope))
}

async fn instance() -> Instance {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(db.system())
        .await
        .unwrap();
    Instance { db, tenant }
}

impl Instance {
    async fn person(&self, name: &str, role: &str) -> Person {
        let id = Uuid::now_v7();
        let mut tx = self.db.system().begin().await.unwrap();
        sqlx::query("INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, $4)")
            .bind(id)
            .bind(self.tenant)
            .bind(format!("{}@example.test", name.to_lowercase()))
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
        let hour = time::Duration::hours(1);
        let kind = SessionKind::Mobile;
        let issued = session::issue_in(&mut tx, self.tenant, id, kind, hour, &Default::default())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        give_role(&self.db, id, role).await;
        Person {
            id,
            token: issued.token.expose().clone(),
        }
    }

    /// A shared space that `owner` made, with these members.
    async fn space(&self, name: &str, owner: &Person, members: &[&Person]) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', $3, $4)",
        )
        .bind(id)
        .bind(self.tenant)
        .bind(name)
        .bind(owner.id)
        .execute(self.db.system())
        .await
        .unwrap();
        for (p, role) in std::iter::once((owner, "owner")).chain(members.iter().map(|m| (*m, "member"))) {
            sqlx::query(
                "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
            )
            .bind(self.tenant)
            .bind(id)
            .bind(p.id)
            .bind(role)
            .execute(self.db.system())
            .await
            .unwrap();
        }
        id
    }
}

async fn send(app: &Router, p: &Person, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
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
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

/// The names that `p` finds for this space, in order of the alphabet.
async fn finds(app: &Router, p: &Person, space: Uuid, q: &str) -> Vec<String> {
    let (s, v) = send(
        app,
        p,
        "GET",
        &format!("/workspaces/{space}/findable?q={q}"),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(!v.to_string().contains('@'), "an address is never given: {v}");
    let mut names: Vec<String> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["display_name"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

async fn told(app: &Router, p: &Person) -> Vec<(String, bool)> {
    let (_, all) = send(app, p, "GET", "/notifications", Value::Null).await;
    let all = all["items"].as_array().or(all.as_array()).unwrap().clone();
    all.into_iter()
        .filter(|n| n["kind"] == "space.invited")
        .map(|n| (n["title"].as_str().unwrap().to_owned(), n["read_at"].is_null()))
        .collect()
}

#[tokio::test]
async fn a_member_finds_only_whom_the_instance_lets_them_find() {
    let i = instance().await;
    let ada = i.person("Ada", "member").await;
    let bea = i.person("Bea", "member").await; // in a space that Ada made
    let cal = i.person("Cal", "member").await; // invited here by Ada
    let dan = i.person("Dan", "member").await; // in a space somebody else made, with Ada
    let eve = i.person("Eve", "member").await; // a stranger
    let gone = i.person("Gil", "member").await; // invited by Ada, and deactivated since
    let max = i.person("Max", "manager").await;
    i.space("Club", &ada, &[&bea]).await;
    i.space("Choir", &dan, &[&ada]).await;
    for p in [&cal, &gone] {
        sqlx::query(
            "INSERT INTO invitations (id, tenant_id, invited_by, email, token_hash, invited_by_name, expires_at, accepted_at, accepted_by)
             SELECT $1, $2, $3, u.email, sha256($1::text::bytea), 'Ada', now(), now(), u.id FROM users u WHERE u.id = $4",
        )
        .bind(Uuid::now_v7())
        .bind(i.tenant)
        .bind(ada.id)
        .bind(p.id)
        .execute(i.db.system())
        .await
        .unwrap();
    }
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(gone.id)
        .execute(i.db.system())
        .await
        .unwrap();
    let home = i.space("Home", &ada, &[]).await;

    // Each app keeps a connection for what changes live: one for each setting, and no more.
    let first = app(&i.db, "invited");
    for (found, expected) in [
        ("invited", vec!["Bea", "Cal"]),
        ("spaces", vec!["Bea", "Cal", "Dan"]),
        ("everyone", vec!["Bea", "Cal", "Dan", "Eve", "Max"]),
        ("nobody", vec![]),
    ] {
        let app = match found {
            "invited" => first.clone(),
            other => app(&i.db, other),
        };
        assert_eq!(finds(&app, &ada, home, "").await, expected, "{found}");
        // Somebody out of reach is answered as somebody who does not exist, and is told nothing.
        let (s, v) = send(
            &app,
            &ada,
            "POST",
            &format!("/workspaces/{home}/invitations"),
            json!({ "user_id": eve.id }),
        )
        .await;
        if expected.contains(&"Eve") {
            assert_eq!(s, StatusCode::CREATED, "{v}");
        } else {
            let (unknown, same) = send(
                &app,
                &ada,
                "POST",
                &format!("/workspaces/{home}/invitations"),
                json!({ "user_id": Uuid::now_v7() }),
            )
            .await;
            assert_eq!((s, &v["fields"]), (unknown, &same["fields"]), "{found}");
            assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
            assert!(told(&app, &eve).await.is_empty() || found == "nobody");
        }
    }

    let app = first;
    assert_eq!(finds(&app, &ada, home, "ea").await, ["Bea"]);
    assert!(
        finds(&app, &ada, home, "example.test").await.is_empty(),
        "an address is not guessed"
    );
    // Who looks after people finds everyone, in the spaces they run.
    let office = i.space("Office", &max, &[]).await;
    assert_eq!(
        finds(&app, &max, office, "").await,
        ["Ada", "Bea", "Cal", "Dan", "Eve"]
    );
    assert_eq!(finds(&app, &max, office, "eve@").await, ["Eve"]);
    // A role that only has this capability does too, without reading addresses.
    sqlx::query(
        "WITH r AS (INSERT INTO roles (tenant_id, name, capabilities) VALUES ($1, 'Host', ARRAY['ask', 'write', 'find_people'])
                    RETURNING id)
         UPDATE users SET role_id = (SELECT id FROM r) WHERE id = $2",
    )
    .bind(i.tenant)
    .bind(bea.id)
    .execute(i.db.system())
    .await
    .unwrap();
    let desk = i.space("Desk", &bea, &[]).await;
    assert_eq!(
        finds(&app, &bea, desk, "").await,
        ["Ada", "Cal", "Dan", "Eve", "Max"]
    );
    assert!(finds(&app, &bea, desk, "eve@").await.is_empty());

    // Only who runs a shared space looks for people to put in it.
    for (p, space, expected) in [
        (&ada, office, StatusCode::NOT_FOUND),
        (&eve, home, StatusCode::NOT_FOUND),
    ] {
        let (s, v) = send(
            &app,
            p,
            "GET",
            &format!("/workspaces/{space}/findable"),
            Value::Null,
        )
        .await;
        assert_eq!(s, expected, "{v}");
    }
    let club: Uuid = sqlx::query_scalar("SELECT id FROM workspaces WHERE name = 'Club'")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    let (s, v) = send(
        &app,
        &bea,
        "GET",
        &format!("/workspaces/{club}/findable"),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    let own: Uuid =
        sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1 AND kind = 'personal'")
            .bind(ada.id)
            .fetch_one(i.db.system())
            .await
            .unwrap();
    let (s, _) = send(
        &app,
        &ada,
        "GET",
        &format!("/workspaces/{own}/findable"),
        Value::Null,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn whoever_is_invited_is_told_decides_and_keeps_their_address() {
    let i = instance().await;
    let app = app(&i.db, "everyone");
    let ada = i.person("Ada", "member").await;
    let eve = i.person("Eve", "member").await;
    let home = i.space("Home", &ada, &[]).await;
    let invite = async |role: &str| {
        let (s, v) = send(
            &app,
            &ada,
            "POST",
            &format!("/workspaces/{home}/invitations"),
            json!({ "user_id": eve.id, "role": role }),
        )
        .await;
        (s, v)
    };
    let (s, v) = invite("owner").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (s, first) = invite("viewer").await;
    assert_eq!(s, StatusCode::CREATED, "{first}");
    assert_eq!(
        (&first["email"], &first["invitee_name"]),
        (&Value::Null, &json!("Eve"))
    );
    assert!(!first.to_string().contains('@'), "{first}");
    assert_eq!(
        told(&app, &eve).await,
        [("Ada invites you to Home".to_owned(), true)]
    );
    assert!(told(&app, &ada).await.is_empty());
    // She is not in the space for all that.
    let (_, members) = send(
        &app,
        &ada,
        "GET",
        &format!("/workspaces/{home}/members"),
        Value::Null,
    )
    .await;
    assert_eq!(members.as_array().unwrap().len(), 1);

    let (_, sent) = send(&app, &ada, "GET", "/invitations", Value::Null).await;
    assert_eq!(sent.as_array().unwrap().len(), 1);
    assert!(!sent.to_string().contains('@'), "{sent}");
    let (_, found) = send(
        &app,
        &ada,
        "GET",
        &format!("/workspaces/{home}/findable"),
        Value::Null,
    )
    .await;
    assert_eq!(found[0]["invited"], true, "{found}");
    // No link for her: what it opens says her address.
    let link = format!("/invitations/{}/link", first["id"].as_str().unwrap());
    let (s, v) = send(&app, &ada, "POST", &link, json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");

    // Another one takes the place of the first, which waits for nothing any more.
    let (s, second) = invite("member").await;
    assert_eq!(s, StatusCode::CREATED, "{second}");
    let mut now = told(&app, &eve).await;
    now.sort_by_key(|(_, waits)| *waits);
    assert_eq!(
        now.iter().map(|(_, waits)| *waits).collect::<Vec<_>>(),
        [false, true]
    );

    let (_, mine) = send(&app, &eve, "GET", "/me/invitations", Value::Null).await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(
        mine[0]["email"], "eve@example.test",
        "her own address is hers to read"
    );
    let (s, _) = send(
        &app,
        &eve,
        "POST",
        "/me/invitations/accept",
        json!({ "id": mine[0]["id"] }),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(told(&app, &eve).await.iter().all(|(_, waits)| !waits));
    let (_, members) = send(
        &app,
        &ada,
        "GET",
        &format!("/workspaces/{home}/members"),
        Value::Null,
    )
    .await;
    let eve_in = members
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["display_name"] == "Eve")
        .unwrap();
    assert_eq!(eve_in["role"], "member");
    // In the space already: no longer found, and not invited again.
    assert!(finds(&app, &ada, home, "").await.is_empty());
    assert_eq!(invite("member").await.0, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn by_address_too_an_account_is_told_and_an_invitation_that_is_over_waits_no_more() {
    let i = instance().await;
    let app = app(&i.db, "nobody");
    let ada = i.person("Ada", "member").await;
    let eve = i.person("Eve", "member").await;
    let home = i.space("Home", &ada, &[]).await;
    for email in ["eve@example.test", "new@example.test"] {
        let (s, v) = send(
            &app,
            &ada,
            "POST",
            "/invitations",
            json!({ "email": email, "workspace_id": home }),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        assert_eq!(v["invitation"]["email"], email);
    }
    assert_eq!(
        told(&app, &eve).await,
        [("Ada invites you to Home".to_owned(), true)]
    );
    assert_eq!(
        bragnan_notify::invitation::expired(i.db.system()).await.unwrap(),
        0
    );
    sqlx::query("UPDATE invitations SET expires_at = now() - interval '1 minute'")
        .execute(i.db.system())
        .await
        .unwrap();
    assert_eq!(
        bragnan_notify::invitation::expired(i.db.system()).await.unwrap(),
        1
    );
    assert_eq!(
        told(&app, &eve).await,
        [("Ada invites you to Home".to_owned(), false)]
    );
    assert_eq!(
        bragnan_notify::invitation::expired(i.db.system()).await.unwrap(),
        0
    );
}

#[tokio::test]
async fn the_picture_of_somebody_who_is_found_is_seen_and_of_nobody_else() {
    let i = instance().await;
    let ada = i.person("Ada", "member").await;
    let eve = i.person("Eve", "member").await;
    let home = i.space("Home", &ada, &[]).await;
    sqlx::query("INSERT INTO user_pictures (user_id, tenant_id, content_type, bytes) VALUES ($1, $2, 'image/png', '\\x01')")
        .bind(eve.id)
        .bind(i.tenant)
        .execute(i.db.system())
        .await
        .unwrap();
    let open = app(&i.db, "everyone");
    let (_, found) = send(
        &open,
        &ada,
        "GET",
        &format!("/workspaces/{home}/findable"),
        Value::Null,
    )
    .await;
    let url = found[0]["avatar"]["picture_url"].as_str().unwrap();
    let at = url.strip_prefix("/api/v1").unwrap();
    assert_eq!(send(&open, &ada, "GET", at, Value::Null).await.0, StatusCode::OK);
    let without = format!("/users/{}/picture", eve.id);
    assert_eq!(
        send(&open, &ada, "GET", &without, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let closed = app(&i.db, "invited");
    assert_eq!(
        send(&closed, &ada, "GET", at, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
}
