#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bragnan for a team (ADR-0073): documents shared with a space, a knowledge base per space,
//! deactivated accounts, the audit log, and what an administrator can never see.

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
    let value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
    (parts.status, parts.headers, value)
}

fn cookie(headers: &HeaderMap, name: &str) -> String {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .find_map(|v| v.to_str().ok()?.split(';').next()?.strip_prefix(name))
        .map(str::to_owned)
        .unwrap_or_default()
}

#[derive(Clone)]
struct Person {
    app: Router,
    session: String,
    csrf: String,
    scope: Scope,
}

impl Person {
    fn request(&self, method: &str, uri: &str) -> http::request::Builder {
        Request::builder()
            .method(method)
            .uri(format!("/api/v1{uri}"))
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf),
            )
            .header("x-csrf-token", &self.csrf)
    }

    async fn send(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = self
            .request(method, uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let (status, _, v) = call(&self.app, req).await;
        (status, v)
    }

    async fn upload(&self, uri: &str, mime: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
        let req = self
            .request("POST", uri)
            .header(header::CONTENT_TYPE, mime)
            .body(Body::from(bytes))
            .unwrap();
        let (status, _, v) = call(&self.app, req).await;
        (status, v)
    }

    async fn note(&self, title: &str, text: &str) -> String {
        let (s, v) = self
            .send(
                "POST",
                "/memory/sources/note",
                json!({ "title": title, "text": text }),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["source"]["id"].as_str().unwrap().to_owned()
    }

    async fn sources(&self) -> Vec<Value> {
        let (s, v) = self.send("GET", "/memory/sources", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v.as_array().unwrap().clone()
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

const PASSWORD: &str = "another long passphrase";

/// Someone accepts an invitation and gets an account.
async fn join(
    db: &Db,
    app: &Router,
    inviter: &Person,
    email: &str,
    workspace: Option<&str>,
    role: &str,
) -> Person {
    let (s, inv) = inviter
        .send(
            "POST",
            "/invitations",
            json!({ "email": email, "workspace_id": workspace, "role": role }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{inv}");
    let token = inv["link"].as_str().unwrap().split("token=").nth(1).unwrap();
    let name = email.split('@').next().unwrap();
    let (s, h, v) = call(
        app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": name, "password": PASSWORD,
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    person(db, app, &h, email).await
}

struct Team {
    db: Db,
    app: Router,
    /// Instance administrator, owner of Acme.
    ada: Person,
    /// Member of Acme.
    bob: Person,
    /// An account of the instance outside Acme, owner of her own space, Studio.
    carol: Person,
    acme: String,
    studio: String,
}

/// Ada sets the instance up and creates Acme; Bob joins it; Carol has her own space.
async fn team() -> Team {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-team-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        // One story calls every route, many times.
        "BRAGNAN_API_RATE_LIMIT" => Some("0".into()),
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
    let (s, ws) = ada
        .send("POST", "/workspaces", json!({ "kind": "team", "name": "Acme" }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{ws}");
    let acme = ws["id"].as_str().unwrap().to_owned();
    let bob = join(&db, &app, &ada, "bob@example.test", Some(&acme), "member").await;
    let carol = join(&db, &app, &ada, "carol@example.test", None, "member").await;
    let (s, ws) = carol
        .send("POST", "/workspaces", json!({ "kind": "team", "name": "Studio" }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{ws}");
    let studio = ws["id"].as_str().unwrap().to_owned();
    Team {
        db,
        app,
        ada,
        bob,
        carol,
        acme,
        studio,
    }
}

fn ids(list: &[Value]) -> Vec<String> {
    list.iter()
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_shared_document_is_seen_by_the_other_members_of_the_space() {
    let t = team().await;
    let id = t.bob.note("Price list", "Our prices for 2027.").await;
    assert!(!ids(&t.ada.sources().await).contains(&id));

    // Bob is in one shared space: sharing without naming it shares it there.
    let (s, v) = t
        .bob
        .send(
            "PUT",
            &format!("/memory/sources/{id}/shared"),
            json!({ "shared": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["shared"], true);
    assert_eq!(v["workspace_id"], t.acme.as_str());
    let seen = t.ada.sources().await;
    let doc = seen.iter().find(|s| s["id"] == id.as_str()).expect("Ada sees it");
    assert_eq!(doc["owned"], false);
    // Carol is not in Acme: she never sees it.
    assert!(!ids(&t.carol.sources().await).contains(&id));

    // Taken back: private again, in Bob's own space.
    let (s, v) = t
        .bob
        .send(
            "PUT",
            &format!("/memory/sources/{id}/shared"),
            json!({ "shared": false }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["shared"], false);
    assert!(!ids(&t.ada.sources().await).contains(&id));
}

/// A Word document with one heading and one paragraph.
fn docx(heading: &str, text: &str) -> Vec<u8> {
    use std::io::Write;
    let xml = format!(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
        <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>{heading}</w:t></w:r></w:p>
        <w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
    );
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    w.start_file("word/document.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    w.write_all(xml.as_bytes()).unwrap();
    w.finish().unwrap().into_inner()
}

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// What the worker does with a new document: extraction, then indexing, as the person who added it.
async fn index(db: &Db, who: &Person, id: &str) {
    use bragnan_memory::{extract, ingest};
    let id: Uuid = id.parse().unwrap();
    let mut tx = db.scoped(who.scope).await.unwrap();
    let (kind, raw) = ingest::raw(&mut tx, id).await.unwrap();
    let src = ingest::index(&mut tx, who.scope, id, extract::extract(kind, &raw))
        .await
        .unwrap();
    assert_eq!(src.status, "indexed", "{:?}", src.error);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn somebody_finds_their_own_spaces_by_name_and_no_other() {
    let t = team().await;
    for name in ["Garden", "Choir", "Chess club", "Neighbours", "100% wool"] {
        let (s, v) = t
            .ada
            .send("POST", "/workspaces", json!({ "kind": "team", "name": name }))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }
    let found = |who: &Person, query: &str| {
        let (who, uri) = (who.clone(), format!("/workspaces{query}"));
        async move {
            let (s, v) = who.send("GET", &uri, Value::Null).await;
            assert_eq!(s, StatusCode::OK, "{v}");
            v.as_array()
                .unwrap()
                .iter()
                .map(|w| w["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };
    // Five before anything is typed, their own space first.
    let first = found(&t.ada, "").await;
    assert_eq!(first.len(), 5, "{first:?}");
    assert_eq!(first[0], "Personal");
    assert_eq!(found(&t.ada, "?limit=20").await.len(), 7);
    assert_eq!(found(&t.ada, "?limit=0").await.len(), 1);
    // Any part of the name, whatever its case; what is typed is never a pattern.
    assert_eq!(found(&t.ada, "?q=CH").await, ["Chess club", "Choir"]);
    assert_eq!(found(&t.ada, "?q=%20club%20").await, ["Chess club"]);
    assert_eq!(found(&t.ada, "?q=%25").await, ["100% wool"]);
    assert!(found(&t.ada, "?q=nothing").await.is_empty());
    // Bob is in Acme alone, and Ada, who administers the instance, is not in Studio.
    assert_eq!(found(&t.bob, "?limit=20").await, ["Personal", "Acme"]);
    assert!(found(&t.bob, "?q=garden").await.is_empty());
    assert!(found(&t.ada, "?q=studio").await.is_empty());
    let (s, v) = t
        .ada
        .send("GET", &format!("/workspaces?q={}", "a".repeat(300)), Value::Null)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
}

#[tokio::test]
async fn sharing_needs_a_space_the_person_belongs_to() {
    let t = team().await;
    let id = t.bob.note("Notes", "Some notes.").await;
    let share = |ws: Value| json!({ "shared": true, "workspace_id": ws });
    // Not a member of Studio.
    let (s, v) = t
        .bob
        .send(
            "PUT",
            &format!("/memory/sources/{id}/shared"),
            share(json!(t.studio)),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "not_a_member");
    // Carol shares nowhere until she names one of her spaces... she has one: it is used.
    let mine = t.carol.note("Carol's plan", "A plan.").await;
    let (s, v) = t
        .carol
        .send(
            "PUT",
            &format!("/memory/sources/{mine}/shared"),
            json!({ "shared": true }),
        )
        .await;
    assert_eq!(
        (s, v["workspace_id"].as_str()),
        (StatusCode::OK, Some(t.studio.as_str()))
    );
    // Someone else's document cannot be shared by Ada.
    let (s, _) = t
        .ada
        .send(
            "PUT",
            &format!("/memory/sources/{id}/shared"),
            share(json!(t.acme)),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // A viewer only reads: nothing to share with.
    let (s, _) = t
        .ada
        .send(
            "PATCH",
            &format!("/workspaces/{}/members/{}", t.acme, t.bob.scope.user_id),
            json!({ "role": "viewer" }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = t
        .bob
        .send(
            "PUT",
            &format!("/memory/sources/{id}/shared"),
            json!({ "shared": true }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "no_space");
}

#[tokio::test]
async fn a_knowledge_base_is_managed_by_administrators_and_read_by_members() {
    let t = team().await;
    let kb = format!("/workspaces/{}/knowledge", t.acme);
    let file = docx("Holidays", "Everyone gets twenty-seven days of paid holidays.");

    // Ada already keeps the same file privately: the space still gets its own document.
    let (s, mine) = t
        .ada
        .upload(
            "/memory/sources/upload?file_name=handbook.docx",
            DOCX,
            file.clone(),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{mine}");
    let (s, added) = t
        .ada
        .upload(
            &format!("{kb}/upload?file_name=handbook.docx"),
            DOCX,
            file.clone(),
        )
        .await;
    assert_eq!(
        (s, added["queued"].as_bool()),
        (StatusCode::CREATED, Some(true)),
        "{added}"
    );
    let id = added["source"]["id"].as_str().unwrap().to_owned();
    assert_ne!(id, mine["source"]["id"].as_str().unwrap());
    assert_eq!(added["source"]["knowledge"], true);
    index(&t.db, &t.ada, &id).await;
    // Ada's own documents count hers only.
    let (_, status) = t.ada.send("GET", "/memory/status", Value::Null).await;
    assert_eq!(status["sources"], 1, "{status}");

    // A member reads it; it is not one of his own documents.
    let (s, v) = t.bob.send("GET", &kb, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["access"], "read");
    assert_eq!(ids(v["documents"].as_array().unwrap()), vec![id.clone()]);
    assert_eq!(v["documents"][0]["owner_name"], "Ada");
    assert!(!ids(&t.bob.sources().await).contains(&id));
    let (s, _) = t
        .bob
        .send("GET", &format!("/memory/sources/{id}/chunks"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK);

    // He searches it, and his assistant finds and cites it.
    let (s, hits) = t
        .bob
        .send("GET", &format!("{kb}/search?q=paid%20holidays"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK, "{hits}");
    assert_eq!(hits[0]["citation"]["source_id"], id.as_str());
    assert_eq!(hits[0]["citation"]["knowledge"], true);
    assert_eq!(hits[0]["citation"]["space"], "Acme");
    let mut tx = t.db.scoped(t.bob.scope).await.unwrap();
    let found = bragnan_memory::search::search(
        &mut tx,
        None,
        &bragnan_memory::search::Query::new("how many days of holidays", "en"),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let prompt = bragnan_memory::search::render_for_prompt(&found);
    assert!(
        prompt.contains("[D1] handbook.docx (knowledge base of Acme) › Holidays: ")
            && prompt.contains("twenty-seven days of paid holidays"),
        "{prompt}"
    );

    // A member neither adds nor removes; someone outside the space does not even see it.
    let (s, _) = t
        .bob
        .upload(
            &format!("{kb}/upload?file_name=x.md"),
            "text/markdown",
            b"# x".to_vec(),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = t.bob.send("DELETE", &format!("{kb}/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    for (method, uri) in [
        ("GET", kb.clone()),
        ("GET", format!("{kb}/search?q=holidays")),
        ("DELETE", format!("{kb}/{id}")),
        ("GET", format!("/memory/sources/{id}")),
        ("GET", format!("/memory/sources/{id}/original")),
    ] {
        let (s, v) = t.carol.send(method, &uri, Value::Null).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {uri}: {v}");
    }
    let (s, _) = t
        .carol
        .upload(
            &format!("{kb}/upload?file_name=x.md"),
            "text/markdown",
            b"# x".to_vec(),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Studio's knowledge base is Carol's: Acme's document is not in it.
    let (_, v) = t
        .carol
        .send("GET", &format!("/workspaces/{}/knowledge", t.studio), Value::Null)
        .await;
    assert_eq!(v["access"], "manage");
    assert!(v["documents"].as_array().unwrap().is_empty());
    // A personal space has no knowledge base.
    let personal: Uuid =
        sqlx::query_scalar("SELECT id FROM workspaces WHERE kind = 'personal' AND created_by = $1")
            .bind(t.ada.scope.user_id)
            .fetch_one(t.db.system())
            .await
            .unwrap();
    let (s, _) = t
        .ada
        .send("GET", &format!("/workspaces/{personal}/knowledge"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Bob becomes an administrator of Acme: he removes what Ada added.
    let (s, _) = t
        .ada
        .send(
            "PATCH",
            &format!("/workspaces/{}/members/{}", t.acme, t.bob.scope.user_id),
            json!({ "role": "admin" }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = t.bob.send("DELETE", &format!("{kb}/{id}"), Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let (_, v) = t.ada.send("GET", &kb, Value::Null).await;
    assert!(v["documents"].as_array().unwrap().is_empty());
    let chunks: i64 = sqlx::query_scalar("SELECT count(*) FROM chunks WHERE source_id = $1::uuid")
        .bind(&id)
        .fetch_one(t.db.system())
        .await
        .unwrap();
    assert_eq!(chunks, 0);
    // Ada's private copy is untouched.
    assert!(ids(&t.ada.sources().await).contains(&mine["source"]["id"].as_str().unwrap().to_owned()));

    // Once no longer an administrator, the one who added a document cannot remove it.
    let (_, again) = t
        .bob
        .upload(&format!("{kb}/upload?file_name=handbook.docx"), DOCX, file)
        .await;
    let again = again["source"]["id"].as_str().unwrap().to_owned();
    let (s, _) = t
        .ada
        .send(
            "PATCH",
            &format!("/workspaces/{}/members/{}", t.acme, t.bob.scope.user_id),
            json!({ "role": "member" }),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = t
        .bob
        .send("DELETE", &format!("/memory/sources/{again}"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = t.bob.send("DELETE", &format!("{kb}/{again}"), Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, v) = t.ada.send("GET", &kb, Value::Null).await;
    assert_eq!(ids(v["documents"].as_array().unwrap()), vec![again]);
}

async fn login(app: &Router, email: &str, password: &str) -> StatusCode {
    call(
        app,
        public(
            "/api/v1/auth/login",
            json!({ "email": email, "password": password }),
        ),
    )
    .await
    .0
}

#[tokio::test]
async fn a_deactivated_account_cannot_sign_in_and_keeps_its_data() {
    let t = team().await;
    let note = t.bob.note("Contract", "Signed in March.").await;
    let (s, tok) = t
        .bob
        .send(
            "POST",
            "/me/tokens",
            json!({ "name": "Script", "access": "read", "expires_in_days": 30, "password": PASSWORD }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{tok}");
    let token = tok["token"].as_str().unwrap().to_owned();
    let with_token = |token: &str| {
        Request::get("/api/v1/me")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(call(&t.app, with_token(&token)).await.0, StatusCode::OK);
    sqlx::query(
        "INSERT INTO chat_links (id, tenant_id, user_id, channel, external_id) VALUES ($1, $2, $3, 'telegram', '4242')",
    )
    .bind(Uuid::now_v7())
    .bind(t.bob.scope.tenant_id)
    .bind(t.bob.scope.user_id)
    .execute(t.db.system())
    .await
    .unwrap();
    let telegram = bragnan_channels::Channel::TELEGRAM;

    // Only administrators manage accounts.
    let bob_id = t.bob.scope.user_id;
    let ada_id = t.ada.scope.user_id;
    let (s, _) = t.bob.send("GET", "/admin/users", Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = t
        .bob
        .send("POST", &format!("/admin/users/{ada_id}/deactivate"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Not yourself, and not the last administrator.
    let (s, v) = t
        .ada
        .send("POST", &format!("/admin/users/{ada_id}/deactivate"), Value::Null)
        .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("self"))
    );
    let (s, _) = t
        .ada
        .send(
            "POST",
            &format!("/admin/users/{}/deactivate", Uuid::now_v7()),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, v) = t
        .ada
        .send("POST", &format!("/admin/users/{bob_id}/deactivate"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["disabled_at"].is_string());
    // Signed out everywhere, refused at sign-in, tokens revoked, his chat no longer answers.
    let (s, _) = t.bob.send("GET", "/me", Value::Null).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&t.app, with_token(&token)).await.0, StatusCode::UNAUTHORIZED);
    assert_ne!(login(&t.app, "bob@example.test", PASSWORD).await, StatusCode::OK);
    assert!(
        bragnan_channels::links::find(&t.db, telegram, "4242")
            .await
            .unwrap()
            .is_none()
    );
    let (_, list) = t.ada.send("GET", "/admin/users", Value::Null).await;
    let bob = list
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == bob_id.to_string())
        .unwrap();
    assert!(bob["disabled_at"].is_string());
    // The list says who, never what they keep.
    assert!(!list.to_string().contains("Contract"));

    // Reactivated: he signs in again and finds his documents; the old token stays revoked.
    let (s, v) = t
        .ada
        .send("POST", &format!("/admin/users/{bob_id}/reactivate"), Value::Null)
        .await;
    assert_eq!((s, v["disabled_at"].is_null()), (StatusCode::OK, true), "{v}");
    let (s, h, _) = call(
        &t.app,
        public(
            "/api/v1/auth/login",
            json!({ "email": "bob@example.test", "password": PASSWORD }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let bob = person(&t.db, &t.app, &h, "bob@example.test").await;
    assert!(ids(&bob.sources().await).contains(&note));
    assert_eq!(call(&t.app, with_token(&token)).await.0, StatusCode::UNAUTHORIZED);
    assert!(
        bragnan_channels::links::find(&t.db, telegram, "4242")
            .await
            .unwrap()
            .is_some()
    );

    // An administrator does not touch an owner; another owner may. Nobody deactivates themselves.
    bragnan_db::testing::give_role(&t.db, bob_id, "administrator").await;
    let (s, v) = bob
        .send("POST", &format!("/admin/users/{ada_id}/deactivate"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "above_you");
    bragnan_db::testing::give_role(&t.db, bob_id, "owner").await;
    let (s, _) = bob
        .send("POST", &format!("/admin/users/{ada_id}/deactivate"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK);
    sqlx::query("UPDATE users SET disabled_at = NULL WHERE id = $1")
        .bind(ada_id)
        .execute(t.db.system())
        .await
        .unwrap();
    bragnan_db::testing::give_role(&t.db, ada_id, "member").await;
    let (s, v) = bob
        .send("POST", &format!("/admin/users/{bob_id}/deactivate"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
}

#[tokio::test]
async fn administrators_read_the_audit_log_by_pages() {
    let t = team().await;
    let bob_id = t.bob.scope.user_id;
    for path in ["deactivate", "reactivate", "deactivate", "reactivate"] {
        let (s, _) = t
            .ada
            .send("POST", &format!("/admin/users/{bob_id}/{path}"), Value::Null)
            .await;
        assert_eq!(s, StatusCode::OK);
    }
    let (s, h, _) = call(
        &t.app,
        public(
            "/api/v1/auth/login",
            json!({ "email": "bob@example.test", "password": PASSWORD }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let bob = person(&t.db, &t.app, &h, "bob@example.test").await;
    let (s, _) = bob.send("GET", "/admin/audit", Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = bob.send("GET", "/admin/audit/actions", Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, page) = t
        .ada
        .send("GET", "/admin/audit?action=admin.user&limit=3", Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK, "{page}");
    let entries = page["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["action"], "admin.user.reactivated");
    assert_eq!(entries[0]["actor_name"], "Ada");
    assert_eq!(entries[0]["target_id"], bob_id.to_string());
    let next = page["next"].as_i64().unwrap();
    let (_, rest) = t
        .ada
        .send(
            "GET",
            &format!("/admin/audit?action=admin.user&limit=3&before={next}"),
            Value::Null,
        )
        .await;
    assert_eq!(rest["entries"].as_array().unwrap().len(), 1);
    assert!(rest["next"].is_null());
    // The first deactivation revoked Bob's session; details say how many, nothing else.
    assert_eq!(rest["entries"][0]["action"], "admin.user.deactivated");
    assert!(
        rest["entries"][0]["details"]["revoked"].as_i64().unwrap() >= 1,
        "{rest}"
    );

    // Filters: by person, outcome and time; the actions for the filter.
    let (_, v) = t
        .ada
        .send("GET", &format!("/admin/audit?actor_id={bob_id}"), Value::Null)
        .await;
    assert!(
        v["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["actor_id"] == bob_id.to_string())
    );
    let (_, v) = t
        .ada
        .send("GET", "/admin/audit?outcome=denied", Value::Null)
        .await;
    assert!(v["entries"].as_array().unwrap().is_empty());
    let (_, v) = t
        .ada
        .send("GET", "/admin/audit?since=2999-01-01T00:00:00Z", Value::Null)
        .await;
    assert!(v["entries"].as_array().unwrap().is_empty());
    for bad in ["outcome=maybe", "since=yesterday", "action=a%27b"] {
        let (s, _) = t
            .ada
            .send("GET", &format!("/admin/audit?{bad}"), Value::Null)
            .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    let (_, actions) = t.ada.send("GET", "/admin/audit/actions", Value::Null).await;
    let actions: Vec<&str> = actions
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(actions.contains(&"admin.user.deactivated") && actions.contains(&"workspace.create"));
    // Another instance's administrator would see nothing of this tenant: entries are per tenant,
    // and a member reads only their own (row-level security, see `rls_isolation`).
    let mut tx = t.db.scoped(t.bob.scope).await.unwrap();
    let foreign: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE actor_id <> $1")
        .bind(bob_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(foreign, 0);
}

#[tokio::test]
async fn audit_entries_name_what_they_are_about_never_private_content() {
    let t = team().await;
    let bob_id = t.bob.scope.user_id;
    // A knowledge base document, a role change and Carol's space, which Ada does not belong to.
    let (s, added) = t
        .ada
        .upload(
            &format!("/workspaces/{}/knowledge/upload?file_name=handbook.docx", t.acme),
            DOCX,
            docx("Holidays", "Twenty-seven days."),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{added}");
    let (s, v) = t
        .ada
        .send(
            "PATCH",
            &format!("/workspaces/{}/members/{bob_id}", t.acme),
            json!({ "role": "admin" }),
        )
        .await;
    assert!(s.is_success(), "{s} {v}");
    let (s, _) = t
        .ada
        .send("POST", &format!("/admin/users/{bob_id}/deactivate"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK);

    let (s, page) = t.ada.send("GET", "/admin/audit?limit=200", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{page}");
    let entries = page["entries"].as_array().unwrap();
    let find = |action: &str, target: &str| {
        entries
            .iter()
            .find(|e| e["action"] == action && e["target_id"] == target)
            .unwrap_or_else(|| panic!("no {action} on {target} in {page}"))
    };
    let doc = added["source"]["id"].as_str().unwrap();
    assert_eq!(find("knowledge.added", doc)["target_name"], "handbook.docx");
    assert_eq!(
        find("admin.user.deactivated", &bob_id.to_string())["target_name"],
        "bob"
    );
    let role = find("workspace.member.role", &t.acme);
    assert_eq!(
        (&role["target_name"], &role["subject_name"]),
        (&json!("Acme"), &json!("bob"))
    );
    assert_eq!(find("workspace.create", &t.studio)["target_name"], "Studio");

    // Only those names: a private document, a personal space or another kind of target has none,
    // and a person who is not an instance administrator gets none at all.
    let private = t.carol.note("Diary", "Zanzibar7731").await;
    let carol_space: Uuid =
        sqlx::query_scalar("SELECT id FROM workspaces WHERE kind = 'personal' AND created_by = $1")
            .bind(t.carol.scope.user_id)
            .fetch_one(t.db.system())
            .await
            .unwrap();
    let name = |who: Scope, kind: &'static str, id: String| {
        let db = t.db.clone();
        async move {
            let mut tx = db.scoped(who).await.unwrap();
            sqlx::query_scalar::<_, Option<String>>("SELECT admin_audit_target_name($1, $2)")
                .bind(kind)
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .unwrap()
        }
    };
    assert_eq!(
        name(t.ada.scope, "knowledge_document", private.clone()).await,
        None
    );
    assert_eq!(name(t.ada.scope, "source", private).await, None);
    assert_eq!(
        name(t.ada.scope, "workspace", carol_space.to_string()).await,
        None
    );
    assert_eq!(name(t.ada.scope, "user", "not-a-uuid".into()).await, None);
    assert_eq!(
        name(t.ada.scope, "user", t.carol.scope.user_id.to_string())
            .await
            .as_deref(),
        Some("carol")
    );
    assert_eq!(
        name(t.carol.scope, "user", t.ada.scope.user_id.to_string()).await,
        None
    );
    assert_eq!(name(t.carol.scope, "workspace", t.acme.clone()).await, None);
}

/// Every GET route of the API, with the given ids put in its path parameters.
fn get_routes() -> Vec<String> {
    let doc = serde_json::to_value(<bragnan_api::openapi::ApiDoc as utoipa::OpenApi>::openapi()).unwrap();
    doc["paths"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, ops)| ops.get("get").is_some())
        .map(|(p, _)| p.trim_start_matches("/api/v1").to_owned())
        .collect()
}

#[tokio::test]
async fn an_administrator_never_sees_a_members_private_data() {
    let t = team().await;
    const MARK: &str = "Zanzibar7731";
    let bob = &t.bob;
    // Bob keeps a memory, a document, a file, a vault item, a task and a request to his assistant.
    let mut ids: Vec<String> = Vec::new();
    let created = |ids: &mut Vec<String>, v: &Value, path: &str| {
        let id = v.pointer(path).and_then(Value::as_str).unwrap().to_owned();
        ids.push(id);
    };
    let (s, v) = bob
        .send(
            "POST",
            "/memory/items",
            json!({ "content": format!("My bank PIN hint is {MARK}") }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    created(&mut ids, &v, "/item/id");
    let note = bob
        .note(&format!("Diary {MARK}"), &format!("Private diary {MARK}."))
        .await;
    ids.push(note.clone());
    index(&t.db, bob, &note).await;
    let (s, v) = bob
        .upload(
            &format!("/files/upload?name={MARK}.txt"),
            "text/plain",
            MARK.as_bytes().to_vec(),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    created(&mut ids, &v, "/id");
    let (s, v) = bob
        .send(
            "POST",
            "/vault/items",
            json!({ "kind": "login", "name": format!("Bank {MARK}"), "url": "https://bank.example.test",
                    "fields": { "username": MARK, "password": "a-long-secret-password" } }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    created(&mut ids, &v, "/id");
    let (s, v) = bob
        .send("POST", "/tasks", json!({ "title": format!("Call {MARK}") }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    created(&mut ids, &v, "/id");
    let (s, v) = bob
        .send(
            "POST",
            "/runs",
            json!({ "text": format!("Remind me about {MARK}") }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    created(&mut ids, &v, "/run/id");
    created(&mut ids, &v, "/run/conversation_id");
    // His mailbox and chat, as the settings would store them.
    let mail = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mail_accounts (id, tenant_id, user_id, label, address, imap_host, imap_port, imap_security,
                                    smtp_host, smtp_port, smtp_security, username, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, $4, 'bob@mail.example.test', 'imap.example.test', 993, 'tls',
                 'smtp.example.test', 465, 'tls', 'bob', 1, '\\x00', '\\x00')",
    )
    .bind(mail)
    .bind(bob.scope.tenant_id)
    .bind(bob.scope.user_id)
    .bind(format!("Mail {MARK}"))
    .execute(t.db.system())
    .await
    .unwrap();
    ids.push(mail.to_string());
    sqlx::query(
        "INSERT INTO chat_links (id, tenant_id, user_id, channel, external_id, display_name)
         VALUES ($1, $2, $3, 'telegram', '777', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(bob.scope.tenant_id)
    .bind(bob.scope.user_id)
    .bind(format!("Chat {MARK}"))
    .execute(t.db.system())
    .await
    .unwrap();
    // Bob can read his own things (the check below would be empty otherwise).
    let (_, mine) = bob.send("GET", "/vault/items", Value::Null).await;
    assert!(mine.to_string().contains(MARK));

    // Ada, administrator of the instance and of Acme, tries every route that reads.
    let (tried, shown) = sweep(&t.ada, &ids, MARK).await;
    assert!(tried > 200, "{tried}");
    assert!(
        shown.is_empty(),
        "routes that show Bob's private data to an administrator: {shown:?}"
    );
    // The same sweep as Bob finds his things: it does look where they are.
    let (_, own) = sweep(bob, &ids, MARK).await;
    assert!(own.len() >= 8, "{own:?}");
    // The memory search does not find it either.
    let (_, v) = t
        .ada
        .send("POST", "/memory/search", json!({ "query": MARK }))
        .await;
    assert!(!v.to_string().contains(MARK), "{v}");
}

/// Calls every GET route as `who`, with `ids` in its path parameters and `mark` as a search query.
/// Returns how many calls answered and the ones whose answer contains `mark`.
async fn sweep(who: &Person, ids: &[String], mark: &str) -> (usize, Vec<String>) {
    let mut tried = 0;
    let mut shown = Vec::new();
    for route in get_routes() {
        // Live streams never end; they carry the caller's own events only.
        if route.contains("stream") || route.ends_with("/events") || route.contains("/live") {
            continue;
        }
        let candidates: Vec<String> = if !route.contains('{') {
            vec![format!("{route}?q={mark}&query={mark}&search={mark}")]
        } else {
            ids.iter()
                .map(|id| {
                    let mut uri = route.clone();
                    while let Some(start) = uri.find('{') {
                        let end = uri[start..].find('}').unwrap() + start;
                        uri.replace_range(start..=end, id);
                    }
                    uri
                })
                .collect()
        };
        for uri in candidates {
            let res = tokio::time::timeout(
                std::time::Duration::from_secs(10),
                who.send("GET", &uri, Value::Null),
            )
            .await;
            let Ok((status, body)) = res else { continue };
            assert_ne!(status, StatusCode::TOO_MANY_REQUESTS, "{uri} was not read");
            tried += 1;
            if body.to_string().contains(mark) {
                shown.push(uri);
            }
        }
    }
    (tried, shown)
}
