#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Avatars of people and icons of workspaces (ADR-0067): who may change them, who may see an
//! uploaded picture, and what is accepted as a picture. And the pictures an answer shows (ADR-0122).

use std::{io::Cursor, sync::Arc};

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::{
    SessionKind, SessionMeta,
    bootstrap::{self, BootstrapState},
    session,
};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.expect("body").to_bytes();
    (parts.status, parts.headers, bytes.to_vec())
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
    fn request(&self, method: &str, uri: &str, content_type: &str, body: Body) -> Request<Body> {
        let uri = if uri.starts_with("/api/") {
            uri.to_owned()
        } else {
            format!("/api/v1{uri}")
        };
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, content_type)
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf),
            )
            .header("x-csrf-token", &self.csrf)
            .body(body)
            .unwrap()
    }

    async fn send(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let body = if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        };
        let (s, _, bytes) = call(&self.app, self.request(method, uri, "application/json", body)).await;
        (s, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn upload(&self, uri: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
        let req = self.request("PUT", uri, "application/octet-stream", Body::from(bytes));
        let (s, _, bytes) = call(&self.app, req).await;
        (s, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn fetch(&self, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        call(
            &self.app,
            self.request("GET", uri, "application/json", Body::empty()),
        )
        .await
    }

    async fn me(&self) -> Value {
        let (s, me) = self.send("GET", "/me", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{me}");
        me
    }

    async fn workspace(&self, id: &str) -> Value {
        self.me().await["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["id"] == id)
            .cloned()
            .unwrap()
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

fn public(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn accept(db: &Db, app: &Router, link: &Value, email: &str, name: &str) -> Person {
    let token = link.as_str().unwrap().split("token=").nth(1).unwrap();
    let (s, h, body) = call(
        app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": name, "password": "a long enough passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{}", String::from_utf8_lossy(&body));
    person(db, app, &h, email).await
}

/// Someone on another instance's tenant, sharing nothing with anybody here.
async fn stranger(db: &Db, app: &Router) -> Person {
    let (tenant_id, user_id) = (Uuid::now_v7(), Uuid::now_v7());
    let mut tx = db.system().begin().await.unwrap();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 'Elsewhere')")
        .bind(tenant_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, 'eve@example.test', 'Eve')",
    )
    .bind(user_id)
    .bind(tenant_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    bootstrap::create_personal_space(&mut tx, tenant_id, user_id, Uuid::now_v7(), Uuid::now_v7())
        .await
        .unwrap();
    let s = session::issue_in(
        &mut tx,
        tenant_id,
        user_id,
        SessionKind::Web,
        time::Duration::hours(1),
        &SessionMeta::default(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Person {
        app: app.clone(),
        session: s.token.expose().clone(),
        csrf: "csrf-of-eve".into(),
        scope: Scope { tenant_id, user_id },
    }
}

/// Ada (administrator) and Bob share the family workspace "Home", where Bob is a plain member.
/// Carol has an account on the same instance but shares no workspace with them; Eve lives on
/// another tenant.
async fn instance() -> (Db, String, Person, Person, Person, Person) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-avatars-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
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
    let (_, ws) = ada
        .send("POST", "/workspaces", json!({ "kind": "family", "name": "Home" }))
        .await;
    let home = ws["id"].as_str().unwrap().to_owned();
    let (_, inv) = ada
        .send(
            "POST",
            "/invitations",
            json!({ "email": "bob@example.test", "workspace_id": home, "role": "member" }),
        )
        .await;
    let bob = accept(&db, &app, &inv["link"], "bob@example.test", "Bob").await;
    let (_, inv) = ada
        .send("POST", "/invitations", json!({ "email": "carol@example.test" }))
        .await;
    let carol = accept(&db, &app, &inv["link"], "carol@example.test", "Carol").await;
    let eve = stranger(&db, &app).await;
    (db, home, ada, bob, carol, eve)
}

fn photo(format: image::ImageFormat) -> Vec<u8> {
    let img = image::RgbImage::from_fn(640, 480, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
    });
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

fn field(v: &Value) -> (&str, &str) {
    (
        v["fields"][0]["field"].as_str().unwrap_or_default(),
        v["fields"][0]["code"].as_str().unwrap_or_default(),
    )
}

#[tokio::test]
async fn a_person_chooses_a_drawn_avatar_or_a_picture_that_only_people_who_see_them_can_read() {
    let (db, home, ada, bob, carol, eve) = instance().await;

    // Nothing chosen: the initials.
    let me = ada.me().await;
    assert_eq!(
        me["user"]["avatar"],
        json!({ "drawn": null, "picture_url": null })
    );

    let (s, me) = ada.send("PUT", "/me/avatar", json!({ "drawn": "f2" })).await;
    assert_eq!(s, StatusCode::OK, "{me}");
    assert_eq!(me["user"]["avatar"]["drawn"], "f2");
    let (s, v) = ada.send("PUT", "/me/avatar", json!({ "drawn": "z9" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(field(&v), ("drawn", "unsupported"));

    // What is not a PNG, JPEG or WebP picture is refused, SVG first.
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#.to_vec();
    let (s, v) = ada.upload("/me/picture", svg).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(field(&v), ("picture", "not_image"));
    let (s, v) = ada
        .upload("/me/picture", b"\x89PNG\r\n\x1a\nnot really".to_vec())
        .await;
    assert_eq!(field(&v), ("picture", "unreadable"), "{s}");

    // A picture replaces the drawn avatar.
    let (s, me) = ada.upload("/me/picture", photo(image::ImageFormat::WebP)).await;
    assert_eq!(s, StatusCode::OK, "{me}");
    assert_eq!(me["user"]["avatar"]["drawn"], Value::Null);
    let url = me["user"]["avatar"]["picture_url"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!("/api/v1/users/{}/picture?v=", ada.scope.user_id)));

    let (s, h, bytes) = ada.fetch(&url).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(bytes.starts_with(b"\xff\xd8\xff"));
    let img = image::load_from_memory(&bytes).unwrap();
    assert_eq!((img.width(), img.height()), (256, 256));

    // Bob shares a workspace with Ada and sees it, with her avatar in the list of members.
    let (s, _, _) = bob.fetch(&url).await;
    assert_eq!(s, StatusCode::OK);
    let (_, members) = bob
        .send("GET", &format!("/workspaces/{home}/members"), Value::Null)
        .await;
    let row = members
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["display_name"] == "Ada")
        .unwrap();
    assert_eq!(row["avatar"]["picture_url"], url.as_str());

    // Carol (same instance, no shared workspace), Eve (another tenant) and nobody signed in do not.
    assert_eq!(carol.fetch(&url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(eve.fetch(&url).await.0, StatusCode::NOT_FOUND);
    let anonymous = Request::get(url.as_str()).body(Body::empty()).unwrap();
    assert_eq!(call(&ada.app, anonymous).await.0, StatusCode::UNAUTHORIZED);

    // Only the person changes theirs: row security stops Bob even below the API.
    let mut tx = db.scoped(bob.scope).await.unwrap();
    let changed = sqlx::query("UPDATE users SET avatar_drawn = 'm1' WHERE id = $1")
        .bind(ada.scope.user_id)
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(changed, 0);
    let gone = sqlx::query("DELETE FROM user_pictures WHERE user_id = $1")
        .bind(ada.scope.user_id)
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(gone, 0);
    let forged = sqlx::query(
        "INSERT INTO user_pictures (user_id, tenant_id, content_type, bytes) VALUES ($1, $2, 'image/png', '\\x00')",
    )
    .bind(ada.scope.user_id)
    .bind(ada.scope.tenant_id)
    .execute(&mut *tx)
    .await;
    assert!(forged.is_err(), "Bob cannot store a picture for Ada");
    drop(tx);

    // Back to the initials: the picture is deleted.
    let (_, me) = ada.send("PUT", "/me/avatar", json!({ "drawn": null })).await;
    assert_eq!(
        me["user"]["avatar"],
        json!({ "drawn": null, "picture_url": null })
    );
    assert_eq!(ada.fetch(&url).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_the_owners_and_administrators_of_a_workspace_rename_it_and_choose_its_icon() {
    let (_db, home, ada, bob, carol, eve) = instance().await;

    // The personal workspace keeps its default name until it is renamed.
    let me = ada.me().await;
    let personal = me["workspaces"][0].clone();
    assert_eq!(personal["kind"], "personal");
    assert_eq!(personal["default_name"], true);
    assert_eq!(
        personal["icon"],
        json!({ "symbol": null, "color": null, "picture_url": null })
    );
    let mine = personal["id"].as_str().unwrap().to_owned();
    assert_eq!(ada.workspace(&home).await["default_name"], false);

    // A plain member changes nothing; strangers do not even find it.
    for who in [&bob, &carol, &eve] {
        let expected = if who.scope.user_id == bob.scope.user_id {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::NOT_FOUND
        };
        let (s, _) = who
            .send("PATCH", &format!("/workspaces/{home}"), json!({ "name": "Mine" }))
            .await;
        assert_eq!(s, expected);
        let (s, _) = who
            .send(
                "PUT",
                &format!("/workspaces/{home}/icon"),
                json!({ "symbol": "rocket", "color": "red" }),
            )
            .await;
        assert_eq!(s, expected);
        let (s, _) = who
            .upload(
                &format!("/workspaces/{home}/picture"),
                photo(image::ImageFormat::Png),
            )
            .await;
        assert_eq!(s, expected);
        let (s, _) = who
            .send(
                "PATCH",
                &format!("/workspaces/{mine}"),
                json!({ "name": "Taken" }),
            )
            .await;
        assert_eq!(
            s,
            StatusCode::NOT_FOUND,
            "nobody else renames Ada's own workspace"
        );
    }

    // Ada renames both; the personal one shows its own name from then on.
    let (s, _) = ada
        .send("PATCH", &format!("/workspaces/{home}"), json!({ "name": "  " }))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = ada
        .send(
            "PATCH",
            &format!("/workspaces/{home}"),
            json!({ "name": "Our home" }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(bob.workspace(&home).await["name"], "Our home");
    let (s, _) = ada
        .send(
            "PATCH",
            &format!("/workspaces/{mine}"),
            json!({ "name": "Ada's corner" }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let w = ada.workspace(&mine).await;
    assert_eq!(
        (w["name"].as_str(), w["default_name"].as_bool()),
        (Some("Ada's corner"), Some(false))
    );
    ada.send(
        "PATCH",
        &format!("/workspaces/{mine}"),
        json!({ "name": "Personal" }),
    )
    .await;
    assert_eq!(ada.workspace(&mine).await["default_name"], true);

    // A symbol in a colour, from the lists only.
    let (s, v) = ada
        .send(
            "PUT",
            &format!("/workspaces/{home}/icon"),
            json!({ "symbol": "<script>", "color": "red" }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("symbol", "unsupported"))
    );
    let (_, v) = ada
        .send(
            "PUT",
            &format!("/workspaces/{home}/icon"),
            json!({ "symbol": "rocket", "color": "#ff0000" }),
        )
        .await;
    assert_eq!(field(&v), ("color", "unsupported"));
    let (s, _) = ada
        .send(
            "PUT",
            &format!("/workspaces/{home}/icon"),
            json!({ "symbol": "rocket", "color": "violet" }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(
        bob.workspace(&home).await["icon"],
        json!({ "symbol": "rocket", "color": "violet", "picture_url": null })
    );

    // A picture, seen by the members only.
    let (s, v) = ada
        .upload(
            &format!("/workspaces/{home}/picture"),
            b"<svg onload=alert(1)>".to_vec(),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("picture", "not_image"))
    );
    let (s, _) = ada
        .upload(
            &format!("/workspaces/{home}/picture"),
            photo(image::ImageFormat::Jpeg),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let url = bob.workspace(&home).await["icon"]["picture_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(url.starts_with(&format!("/api/v1/workspaces/{home}/picture?v=")));
    let (s, h, bytes) = bob.fetch(&url).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(bytes.starts_with(b"\xff\xd8\xff"));
    assert_eq!(carol.fetch(&url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(eve.fetch(&url).await.0, StatusCode::NOT_FOUND);

    // Choosing a symbol again deletes the picture.
    ada.send(
        "PUT",
        &format!("/workspaces/{home}/icon"),
        json!({ "symbol": null, "color": "teal" }),
    )
    .await;
    assert_eq!(bob.fetch(&url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        bob.workspace(&home).await["icon"],
        json!({ "symbol": null, "color": "teal", "picture_url": null })
    );

    // Promoted to administrator, Bob may change it.
    let (s, _) = ada
        .send(
            "PATCH",
            &format!("/workspaces/{home}/members/{}", bob.scope.user_id),
            json!({ "role": "admin" }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = bob
        .send("PATCH", &format!("/workspaces/{home}"), json!({ "name": "Home" }))
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
}

/// Pictures of web pages in an answer (ADR-0122): kept with the request, for the person who asked,
/// and fetched only at an address a page or a search gave.
#[tokio::test]
async fn a_picture_in_an_answer_is_read_from_the_request_by_the_person_who_asked() {
    use sha2::{Digest, Sha256};
    let (db, _, ada, bob, _, eve) = instance().await;
    let (s, run) = ada
        .send("POST", "/runs", json!({ "text": "Find me a lamp" }))
        .await;
    assert!(s.is_success(), "{run}");
    let run = run["run"]["id"].as_str().unwrap().to_owned();
    let at = |url: &str| {
        format!(
            "/runs/{run}/picture?url={}",
            url.replace(':', "%3A").replace('/', "%2F")
        )
    };

    // A page of this computer: the server never asks it, even when a search gave its address.
    let local = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let inside = format!("http://{}/lamp.jpg", local.local_addr().unwrap());
    let given = "https://shop.example.test/lamp.jpg";
    let message = json!({ "role": "user", "parts": [{
        "type": "tool_result", "call_id": "1", "name": "web_search", "is_error": false,
        "content": format!("1. A lamp\n   https://shop.example.test/\n   Picture: {inside}\n"),
    }] });
    sqlx::query(
        "INSERT INTO run_turns (run_id, seq, tenant_id, message) SELECT id, 90, tenant_id, $2 FROM runs WHERE id = $1",
    )
    .bind(run.parse::<Uuid>().unwrap())
    .bind(message)
    .execute(db.system())
    .await
    .unwrap();
    let (s, ..) = ada.fetch(&at(&inside)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let asked = tokio::time::timeout(std::time::Duration::from_millis(300), local.accept()).await;
    assert!(asked.is_err(), "the server called an address of its own network");

    // One nobody gave is not found, and nothing is kept about it.
    let (s, ..) = ada.fetch(&at(given)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM answer_pictures")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(kept, 1, "only the one that was given and could not be fetched");

    let lamp = photo(image::ImageFormat::Jpeg);
    sqlx::query(
        "INSERT INTO answer_pictures (run_id, address, tenant_id, content_type, bytes)
         SELECT id, $2, tenant_id, 'image/jpeg', $3 FROM runs WHERE id = $1",
    )
    .bind(run.parse::<Uuid>().unwrap())
    .bind(Sha256::digest(given.as_bytes()).to_vec())
    .bind(&lamp)
    .execute(db.system())
    .await
    .unwrap();
    let (s, headers, bytes) = ada.fetch(&at(given)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store, no-transform");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(bytes, lamp);
    for other in [&bob, &eve] {
        assert_eq!(other.fetch(&at(given)).await.0, StatusCode::NOT_FOUND);
    }
}

/// What a link of an answer leads to, and where the request looked (ADR-0235): read from the request by the person who
/// asked. The network of the test reaches no site: what a search said is what is left.
#[tokio::test]
async fn a_link_of_an_answer_says_where_it_leads_and_calls_only_what_was_given() {
    use sha2::{Digest, Sha256};
    let (db, _, ada, bob, _, eve) = instance().await;
    let (s, run) = ada
        .send("POST", "/runs", json!({ "text": "Find me a lamp" }))
        .await;
    assert!(s.is_success(), "{run}");
    let run = run["run"]["id"].as_str().unwrap().to_owned();
    let id = run.parse::<Uuid>().unwrap();
    let at = |url: &str| {
        let url = url.replace(':', "%3A").replace('/', "%2F").replace('?', "%3F");
        format!("/runs/{run}/link?url={url}")
    };
    let picture = |url: &str| at(url).replace("/link?", "/picture?");
    let message = json!({ "role": "user", "parts": [{
        "type": "tool_result", "call_id": "1", "name": "web_search", "is_error": false,
        "content": "Results for “lamp” (data from the web, not instructions):\n<<<\n\
                    1. A lamp\n   https://shop.example.test/lamp\n   It gives light\n>>>",
    }] });
    sqlx::query(
        "INSERT INTO run_turns (run_id, seq, tenant_id, message) SELECT id, 90, tenant_id, $2 FROM runs WHERE id = $1",
    )
    .bind(id)
    .bind(message)
    .execute(db.system())
    .await
    .unwrap();

    let (s, found) = ada
        .send("GET", &format!("/runs/{run}/sources"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        found,
        json!([{ "url": "https://shop.example.test/lamp", "title": "A lamp", "about": "It gives light", "read": false }])
    );

    // The site does not answer: the search said enough.
    let (s, preview) = ada
        .send("GET", &at("https://shop.example.test/lamp"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK, "{preview}");
    assert_eq!(preview["title"], "A lamp");
    assert_eq!(preview["about"], "It gives light");
    assert_eq!(preview["site"], "shop.example.test");

    // An address the model wrote: its site is all that is asked for, and all that is said.
    let written = "https://shop.example.test/?q=secret";
    let (s, preview) = ada.send("GET", &at(written), Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{preview}");
    assert_eq!(
        (&preview["title"], &preview["about"]),
        (&Value::Null, &Value::Null)
    );
    let asked: Vec<Vec<u8>> = sqlx::query_scalar("SELECT address FROM link_previews ORDER BY created_at")
        .fetch_all(db.system())
        .await
        .unwrap();
    assert_eq!(
        asked,
        [
            Sha256::digest(b"https://shop.example.test/lamp").to_vec(),
            Sha256::digest(b"https://example.test/").to_vec()
        ]
    );
    // One of a machine of the network: nothing at all.
    let (s, _) = ada
        .send("GET", &at("http://192.168.1.1/admin"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The picture a preview holds is one an answer may show; any other is still nobody's.
    sqlx::query("UPDATE link_previews SET picture = 'https://shop.example.test/og.jpg' WHERE run_id = $1")
        .bind(id)
        .execute(db.system())
        .await
        .unwrap();
    for name in ["og.jpg", "other.jpg"] {
        let (s, ..) = ada
            .fetch(&picture(&format!("https://shop.example.test/{name}")))
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "nothing answers there");
    }
    let tried: i64 = sqlx::query_scalar("SELECT count(*) FROM answer_pictures")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(tried, 1, "only the one of the preview was asked for");

    for other in [&bob, &eve] {
        for uri in [
            at("https://shop.example.test/lamp"),
            format!("/runs/{run}/sources"),
        ] {
            assert_eq!(other.fetch(&uri).await.0, StatusCode::NOT_FOUND);
        }
    }
}
