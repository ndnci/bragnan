#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Drives through the HTTP API: a WebDAV drive added, browsed and changed, files copied into
//! Bragnan's files and back; another person of the instance sees none of it; an administrator
//! shares their drive with a chosen workspace (read only, then also writing); Google Drive,
//! OneDrive and Dropbox signed in through the browser against stand-ins; a service without its
//! OAuth app is shown as unavailable, with what to set for administrators only.

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_drives::testing;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_oauth::testing as auth;
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

async fn raw(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.expect("body").to_bytes();
    (parts.status, parts.headers, bytes.to_vec())
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let (s, h, b) = raw(app, req).await;
    (s, h, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn cookie(headers: &HeaderMap, name: &str) -> String {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .find_map(|v| v.to_str().ok()?.split(';').next()?.strip_prefix(name))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn field(v: &Value) -> (&str, &str) {
    (
        v["fields"][0]["field"].as_str().unwrap_or_default(),
        v["fields"][0]["code"].as_str().unwrap_or_default(),
    )
}

struct Person {
    app: Router,
    session: String,
    csrf: String,
    scope: Scope,
}

impl Person {
    fn request(&self, method: &str, uri: &str, content_type: &str, body: Body) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(format!("/api/v1{uri}"))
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
        let (s, _, v) = call(&self.app, self.request(method, uri, "application/json", body)).await;
        (s, v)
    }

    async fn upload(&self, drive: &str, folder: &str, name: &str, data: &[u8]) -> (StatusCode, Value) {
        let uri = format!(
            "/drives/{drive}/upload?{}",
            url::form_urlencoded::Serializer::new(String::new())
                .append_pair("folder", folder)
                .append_pair("name", name)
                .finish()
        );
        let req = self.request(
            "POST",
            &uri,
            "application/octet-stream",
            Body::from(data.to_vec()),
        );
        let (s, _, v) = call(&self.app, req).await;
        (s, v)
    }

    async fn content(&self, drive: &str, item: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        let uri = format!("/drives/{drive}/content?item={}", enc(item));
        raw(
            &self.app,
            self.request("GET", &uri, "application/json", Body::empty()),
        )
        .await
    }

    async fn names(&self, drive: &str, folder: &str) -> Vec<String> {
        let (s, v) = self
            .send(
                "GET",
                &format!("/drives/{drive}/items?folder={}", enc(folder)),
                Value::Null,
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn drives(&self) -> Value {
        let (s, v) = self.send("GET", "/drives", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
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

/// An instance with an administrator, Ada, and a member, Bob; `oauth` is the stand-in sign-in
/// service used for Google, Microsoft and Dropbox, and `apis` the stand-ins' addresses.
async fn instance(oauth: Option<&auth::FakeAuth>, apis: [Option<String>; 3]) -> (Db, Person, Person) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-drives-api-{}", Uuid::now_v7()));
    let issuer = oauth.map(|f| f.issuer.clone());
    let [google, microsoft, dropbox] = apis;
    let cfg = Config::from_lookup(move |k| {
        let app = |suffix: &str| {
            issuer.as_ref().map(|i| match suffix {
                "id" => auth::CLIENT_ID.to_owned(),
                "secret" => auth::CLIENT_SECRET.to_owned(),
                other => format!("{i}/{other}"),
            })
        };
        let provider = ["GOOGLE", "MICROSOFT", "DROPBOX"]
            .into_iter()
            .find(|p| k.starts_with(&format!("BRAGNAN_OAUTH_{p}_")));
        if provider.is_some() {
            return match k.rsplit_once('_').map(|(_, s)| s) {
                Some("ID") => app("id"),
                Some("SECRET") => app("secret"),
                Some("URL") if k.ends_with("_AUTH_URL") => app("authorize"),
                Some("URL") if k.ends_with("_TOKEN_URL") => app("token"),
                Some("URL") if k.ends_with("_REVOKE_URL") => app("revoke"),
                _ => None,
            };
        }
        match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_DRIVES_GOOGLE_URL" => google.clone(),
            "BRAGNAN_DRIVES_MICROSOFT_URL" => microsoft.clone(),
            "BRAGNAN_DRIVES_DROPBOX_URL" | "BRAGNAN_DRIVES_DROPBOX_CONTENT_URL" => dropbox.clone(),
            _ => None,
        }
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [6u8; 32])));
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
    (db, ada, bob)
}

/// A team workspace of Ada's that Bob is a member of.
async fn team(db: &Db, ada: &Person, bob: &Person) -> Uuid {
    let ws = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'Research', $3)",
    )
    .bind(ws)
    .bind(ada.scope.tenant_id)
    .bind(ada.scope.user_id)
    .execute(db.system())
    .await
    .unwrap();
    for (who, role) in [(ada, "owner"), (bob, "member")] {
        sqlx::query(
            "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
        )
        .bind(ada.scope.tenant_id)
        .bind(ws)
        .bind(who.scope.user_id)
        .bind(role)
        .execute(db.system())
        .await
        .unwrap();
    }
    ws
}

async fn add_webdav(ada: &Person, server: &testing::StandIn) -> String {
    let (s, v) = ada
        .send(
            "POST",
            "/drives/webdav",
            json!({ "label": "Nextcloud", "url": server.url, "username": "ada", "password": "pw",
                    "allow_private": true }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (v["kind"].as_str(), v["access"].as_str()),
        (Some("webdav"), Some("owner"))
    );
    assert!(
        v.get("password").is_none() && !v.to_string().contains("\"pw\""),
        "{v}"
    );
    v["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_webdav_drive_is_browsed_changed_and_copied_both_ways() {
    let (_db, ada, bob) = instance(None, [None, None, None]).await;
    let server = testing::webdav("ada", "pw").await;
    server.tree.mkdir("Docs");
    server.tree.put("Docs/plan.md", b"# Plan\n");

    // Services without their OAuth app are offered, unavailable, with what to set for
    // administrators only.
    let kinds = |v: &Value, kind: &str| {
        v["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|k| k["kind"] == kind)
            .cloned()
            .unwrap()
    };
    let list = ada.drives().await;
    let google = kinds(&list, "google_drive");
    assert_eq!(google["available"], false);
    assert_eq!(google["reason"], "not_configured");
    assert_eq!(google["setting"], "BRAGNAN_OAUTH_GOOGLE_CLIENT_ID");
    assert_eq!(kinds(&list, "webdav")["available"], true);
    assert_eq!(kinds(&bob.drives().await, "dropbox")["setting"], Value::Null);
    let (s, v) = ada
        .send(
            "POST",
            "/drives/oauth",
            json!({ "kind": "dropbox", "label": "Mine" }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("kind", "not_configured"))
    );

    // A wrong password is said before anything is saved; a private address needs an administrator.
    let (s, v) = ada
        .send(
            "POST",
            "/drives/webdav",
            json!({ "label": "Nextcloud", "url": server.url, "username": "ada", "password": "nope",
                    "allow_private": true }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("password", "refused"))
    );
    let (s, v) = bob
        .send(
            "POST",
            "/drives/webdav",
            json!({ "label": "Mine", "url": server.url, "username": "ada", "password": "pw" }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("url", "not_allowed"))
    );
    let (s, v) = bob
        .send(
            "POST",
            "/drives/webdav",
            json!({ "label": "Mine", "url": server.url, "username": "ada", "password": "pw",
                    "allow_private": true }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(field(&v).1, "admin_only");
    assert_eq!(ada.drives().await["drives"], json!([]));

    let id = add_webdav(&ada, &server).await;
    assert_eq!(ada.names(&id, "").await, ["Docs"]);
    assert_eq!(ada.names(&id, "Docs").await, ["plan.md"]);

    // Upload, read back (the type comes from the bytes), rename, search, delete.
    let (s, v) = ada.upload(&id, "Docs", "hello.txt", b"Hello drive").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(server.tree.read("Docs/hello.txt").unwrap(), b"Hello drive");
    let (s, h, body) = ada.content(&id, "Docs/hello.txt").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body, b"Hello drive");
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/plain")
    );
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    server
        .tree
        .put("page.html", b"<html><script>alert(1)</script></html>");
    let (_, h, _) = ada.content(&id, "page.html").await;
    assert_eq!(h[header::CONTENT_TYPE], "application/octet-stream");
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );

    let (s, v) = ada
        .send(
            "POST",
            &format!("/drives/{id}/rename"),
            json!({ "item": "Docs/hello.txt", "name": "plan.md" }),
        )
        .await;
    assert_eq!(
        (s, field(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("name", "taken"))
    );
    let (s, v) = ada
        .send(
            "POST",
            &format!("/drives/{id}/rename"),
            json!({ "item": "Docs/hello.txt", "name": "hi.txt" }),
        )
        .await;
    assert_eq!((s, v["name"].as_str()), (StatusCode::OK, Some("hi.txt")), "{v}");
    let (s, v) = ada
        .send("GET", &format!("/drives/{id}/search?q=hi"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["entries"][0]["id"], "Docs/hi.txt", "{v}");
    let (s, v) = ada
        .send("GET", &format!("/drives/{id}/items?folder=..%2Fetc"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // Into Bragnan's files and back out.
    let (s, file) = ada
        .send(
            "POST",
            &format!("/drives/{id}/import"),
            json!({ "item": "Docs/hi.txt" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{file}");
    assert_eq!(file["name"], "hi.txt");
    let (s, v) = ada
        .send(
            "POST",
            &format!("/drives/{id}/export"),
            json!({ "file_id": file["id"], "folder": "" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(server.tree.read("hi.txt").unwrap(), b"Hello drive");

    let (s, _) = ada
        .send(
            "DELETE",
            &format!("/drives/{id}/items?item=Docs%2Fhi.txt"),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(!server.tree.exists("Docs/hi.txt"));

    // Bob sees none of it and can do nothing with it.
    assert_eq!(bob.drives().await["drives"], json!([]));
    for (method, uri, body) in [
        ("GET", format!("/drives/{id}/items"), Value::Null),
        ("GET", format!("/drives/{id}/content?item=hi.txt"), Value::Null),
        ("GET", format!("/drives/{id}/search?q=hi"), Value::Null),
        (
            "POST",
            format!("/drives/{id}/rename"),
            json!({ "item": "hi.txt", "name": "x.txt" }),
        ),
        ("DELETE", format!("/drives/{id}/items?item=hi.txt"), Value::Null),
        (
            "POST",
            format!("/drives/{id}/import"),
            json!({ "item": "hi.txt" }),
        ),
        ("POST", format!("/drives/{id}/test"), Value::Null),
        ("PATCH", format!("/drives/{id}"), json!({ "label": "Mine now" })),
        ("GET", format!("/drives/{id}/shares"), Value::Null),
        ("DELETE", format!("/drives/{id}"), Value::Null),
    ] {
        let (s, v) = bob.send(method, &uri, body).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {uri}: {v}");
    }
    let (s, _) = bob.upload(&id, "", "x.txt", b"x").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(server.tree.exists("hi.txt"));

    // Renamed, then removed.
    let (s, v) = ada
        .send("PATCH", &format!("/drives/{id}"), json!({ "label": "Cloud" }))
        .await;
    assert_eq!((s, v["label"].as_str()), (StatusCode::OK, Some("Cloud")), "{v}");
    let (s, v) = ada.send("DELETE", &format!("/drives/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(ada.drives().await["drives"], json!([]));
}

#[tokio::test]
async fn an_administrator_shares_a_drive_with_a_chosen_workspace() {
    let (db, ada, bob) = instance(None, [None, None, None]).await;
    let server = testing::webdav("ada", "pw").await;
    server.tree.put("report.txt", b"Q3");
    let id = add_webdav(&ada, &server).await;
    let research = team(&db, &ada, &bob).await;

    // Bob, not an administrator, cannot share his own drive; nobody shares someone else's.
    let (s, _) = bob
        .send(
            "PUT",
            &format!("/drives/{id}/shares"),
            json!({ "shares": [{ "workspace_id": research }] }),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Read only first.
    let (s, v) = ada
        .send(
            "PUT",
            &format!("/drives/{id}/shares"),
            json!({ "shares": [{ "workspace_id": research, "can_write": false }] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v[0]["workspace_name"], "Research");
    let mine = bob.drives().await;
    assert_eq!(mine["drives"][0]["access"], "read", "{mine}");
    assert_eq!(mine["drives"][0]["owner_name"], "Ada");
    assert_eq!(mine["drives"][0]["config"], Value::Null, "{mine}");
    assert_eq!(bob.names(&id, "").await, ["report.txt"]);
    let (s, _, body) = bob.content(&id, "report.txt").await;
    assert_eq!((s, body.as_slice()), (StatusCode::OK, b"Q3".as_slice()));
    let (s, _) = bob.upload(&id, "", "mine.txt", b"x").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = bob
        .send(
            "DELETE",
            &format!("/drives/{id}/items?item=report.txt"),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // The drive itself stays Ada's.
    for (method, uri, body) in [
        ("DELETE", format!("/drives/{id}"), Value::Null),
        ("PATCH", format!("/drives/{id}"), json!({ "label": "Mine now" })),
        ("GET", format!("/drives/{id}/shares"), Value::Null),
        ("PUT", format!("/drives/{id}/shares"), json!({ "shares": [] })),
    ] {
        let (s, v) = bob.send(method, &uri, body).await;
        assert!(
            [StatusCode::FORBIDDEN, StatusCode::NOT_FOUND].contains(&s),
            "{method} {uri}: {s} {v}"
        );
    }
    assert_eq!(bob.drives().await["drives"][0]["label"], "Nextcloud");

    // Then writing too.
    let (s, _) = ada
        .send(
            "PUT",
            &format!("/drives/{id}/shares"),
            json!({ "shares": [{ "workspace_id": research, "can_write": true }] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = bob.upload(&id, "", "notes.txt", b"from Bob").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(server.tree.read("notes.txt").unwrap(), b"from Bob");

    // Taken back: Bob loses it at once.
    let (s, _) = ada
        .send("PUT", &format!("/drives/{id}/shares"), json!({ "shares": [] }))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(bob.drives().await["drives"], json!([]));
    let (s, _) = bob.send("GET", &format!("/drives/{id}/items"), Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn google_onedrive_and_dropbox_sign_in_through_the_browser() {
    let fake = auth::start(auth::Options::default()).await;
    let accepts: testing::Check = {
        let fake = fake.clone();
        Arc::new(move |t: &str| fake.accepts(t))
    };
    let google = testing::google(accepts.clone()).await;
    let graph = testing::graph(accepts.clone()).await;
    let dropbox = testing::dropbox(accepts.clone()).await;
    for s in [&google, &graph, &dropbox] {
        s.tree.put("welcome.txt", b"hello");
    }
    let (_db, ada, bob) = instance(
        Some(&fake),
        [
            Some(google.url.clone()),
            Some(graph.url.clone()),
            Some(dropbox.url.clone()),
        ],
    )
    .await;
    assert!(
        ada.drives().await["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .all(|k| k["available"] == true)
    );

    for (kind, label) in [
        ("google_drive", "Google"),
        ("onedrive", "OneDrive"),
        ("dropbox", "Dropbox"),
    ] {
        let (s, v) = ada
            .send("POST", "/drives/oauth", json!({ "kind": kind, "label": label }))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let url = v["url"].as_str().unwrap();
        assert!(url.starts_with(&format!("{}/authorize?", fake.issuer)), "{url}");
        assert!(!url.contains(auth::CLIENT_SECRET));
        let back = fake.consent(url).await;
        let mut callback = url::Url::parse("http://localhost/api/v1/oauth/callback").unwrap();
        callback.query_pairs_mut().extend_pairs(back.iter());
        let uri = format!("{}?{}", callback.path(), callback.query().unwrap());
        let req = Request::get(uri)
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", ada.session, ada.csrf),
            )
            .body(Body::empty())
            .unwrap();
        let (s, h, _) = call(&ada.app, req).await;
        assert_eq!(s, StatusCode::SEE_OTHER);
        assert_eq!(
            h[header::LOCATION],
            "http://localhost:3000/#oauth=connected&section=drives",
            "{kind}"
        );

        let list = ada.drives().await;
        let d = list["drives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["kind"] == kind)
            .cloned()
            .unwrap_or_else(|| panic!("{kind}: {list}"));
        assert_eq!(
            (d["label"].as_str(), d["status"].as_str()),
            (Some(label), Some("active")),
            "{d}"
        );
        let id = d["id"].as_str().unwrap();
        assert_eq!(ada.names(id, "").await, ["welcome.txt"], "{kind}");
        // Never to anyone else, and the token never shows.
        assert!(!list.to_string().contains("access_token"));
        let (s, _) = bob.send("GET", &format!("/drives/{id}/items"), Value::Null).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    // The sign-in shows among the connected accounts and goes with the drive.
    let (_, conns) = ada.send("GET", "/oauth/connections", Value::Null).await;
    assert_eq!(conns.as_array().unwrap().len(), 3, "{conns}");
    let dropbox_drive = ada.drives().await["drives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["kind"] == "dropbox")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (s, v) = ada
        .send("DELETE", &format!("/drives/{dropbox_drive}"), Value::Null)
        .await;
    assert_eq!((s, v["revoked"].as_bool()), (StatusCode::OK, Some(true)), "{v}");
    let (_, conns) = ada.send("GET", "/oauth/connections", Value::Null).await;
    assert_eq!(conns.as_array().unwrap().len(), 2, "{conns}");

    // Signed out at the service: the drive says so instead of failing silently.
    fake.revoke_everything();
    let google_drive = ada.drives().await["drives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["kind"] == "google_drive")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (s, v) = ada
        .send("GET", &format!("/drives/{google_drive}/items"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    let list = ada.drives().await;
    let d = list["drives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["kind"] == "google_drive")
        .unwrap();
    assert_eq!(d["status"], "needs_sign_in", "{d}");
}
