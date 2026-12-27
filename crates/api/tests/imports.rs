#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Imports from other agents over HTTP (ADR-0055): a ChatGPT export is uploaded, previewed,
//! private to its person, imported, and its conversations listed as imported and read only; the
//! reading of what was imported (ADR-0056) is estimated, started, paused, resumed and cancelled.

use std::io::Write;
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

fn cookies(headers: &HeaderMap) -> (String, String) {
    let get = |name: &str| {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|v| {
                let pair = v.to_str().ok()?.split(';').next()?;
                pair.strip_prefix(&format!("{name}="))
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            })
            .unwrap()
    };
    (get("bragnan_session"), get("bragnan_csrf"))
}

fn req(method: &str, uri: &str, who: &(String, String), body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap()
}

fn public(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(uri: &str, who: &(String, String)) -> Request<Body> {
    req("GET", uri, who, Value::Null)
}

struct Instance {
    db: bragnan_db::Db,
    /// What the worker does an import with.
    imports: bragnan_agent::imports::Imports,
    app: Router,
    ada: (String, String),
    bob: (String, String),
}

async fn instance() -> Instance {
    instance_with(None).await
}

/// `assistant`: what the instance says of moving in with the help of the assistant.
async fn instance_with(assistant: Option<&'static str>) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-imports-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
        "BRAGNAN_FEATURE_IMPORT_ASSISTANT" => assistant.map(str::to_owned),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let state = AppState::new(cfg, db.clone(), envelope.clone());
    let imports = bragnan_agent::imports::Imports {
        db: db.clone(),
        stores: state.files.clone(),
        env: envelope,
        mode: bragnan_core::config::Mode::Test,
        limits: bragnan_files::Limits {
            default_quota: state.cfg.files.default_quota_bytes,
            scanning: false,
        },
    };
    let app = router(state);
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
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let ada = cookies(&h);
    let (_, _, inv) = call(
        &app,
        req(
            "POST",
            "/api/v1/invitations",
            &ada,
            json!({ "email": "bob@example.test" }),
        ),
    )
    .await;
    let inv: Value = serde_json::from_str(&inv).unwrap();
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let bob = cookies(&h);
    Instance {
        db,
        imports,
        app,
        ada,
        bob,
    }
}

fn upload(who: &(String, String), bytes: Vec<u8>) -> Request<Body> {
    Request::post("/api/v1/imports?name=chatgpt-export.zip")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(Body::from(bytes))
        .unwrap()
}

/// The ChatGPT export of the agent crate's fixtures, zipped.
fn chatgpt_export() -> Vec<u8> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../agent/tests/fixtures/imports/chatgpt");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    names.sort();
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for p in names {
        z.start_file(
            p.file_name().unwrap().to_string_lossy(),
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        z.write_all(&std::fs::read(&p).unwrap()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[tokio::test]
async fn an_export_is_previewed_imported_and_kept_private() {
    let i = instance().await;
    let (status, _, body) = call(&i.app, upload(&i.ada, chatgpt_export())).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let preview: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(preview["platform"], "chatgpt");
    assert_eq!(preview["status"], "previewed");
    assert_eq!(preview["file_name"], "chatgpt-export.zip");
    assert_eq!(preview["preview"]["conversations"][0]["conversations"], 2);
    assert_eq!(preview["preview"]["files_total"], 4);
    // What reading it would cost: one estimate per conversation, newest first.
    let estimates = preview["preview"]["digest"]["conversations"].as_array().unwrap();
    assert_eq!(estimates.len(), 2);
    assert!(estimates[0]["tokens_in"].as_u64().unwrap() > 0);
    assert_eq!(preview["digest"]["status"], "none");
    let id = preview["id"].as_str().unwrap().to_owned();

    // Bob sees neither the import nor can run it.
    let (status, _, _) = call(&i.app, get(&format!("/api/v1/imports/{id}"), &i.bob)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, _, list) = call(&i.app, get("/api/v1/imports", &i.bob)).await;
    assert_eq!(list, "[]");
    let (status, _, _) = call(
        &i.app,
        req("POST", &format!("/api/v1/imports/{id}/run"), &i.bob, json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, body) = call(
        &i.app,
        req(
            "POST",
            &format!("/api/v1/imports/{id}/run"),
            &i.ada,
            json!({ "secrets": [], "digest": { "documents": true, "conversations": 1 } }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // It is the worker's from there: the answer comes at once, with its steps.
    let started: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(started["status"], "running");
    assert_eq!(started["steps"].as_array().unwrap().len(), 8);
    let (user_id, tenant_id): (uuid::Uuid, uuid::Uuid) =
        bragnan_db::sqlx::query_as("SELECT user_id, tenant_id FROM agent_imports")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    let ada = bragnan_db::Scope { tenant_id, user_id };
    bragnan_agent::imports::job::carry_out(&i.imports, ada, id.parse().unwrap())
        .await
        .unwrap();
    let (_, _, body) = call(&i.app, get(&format!("/api/v1/imports/{id}"), &i.ada)).await;
    let done: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(done["status"], "done");
    assert_eq!(done["report"]["check"]["whole"], true, "{body}");
    // Only the most recent conversation is to be read; the worker reads it in the background.
    assert_eq!(done["digest"]["status"], "running");
    assert_eq!(done["digest"]["total"], 1);
    let control = |who: &(String, String), action: &str| {
        req(
            "POST",
            &format!("/api/v1/imports/{id}/digest/{action}"),
            who,
            Value::Null,
        )
    };
    let (status, _, _) = call(&i.app, control(&i.bob, "pause")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, body) = call(&i.app, control(&i.ada, "pause")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let paused: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (&paused["digest"]["status"], &paused["digest"]["reason"]),
        (&json!("paused"), &json!("person"))
    );
    let (status, _, body) = call(&i.app, control(&i.ada, "resume")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, body) = call(&i.app, control(&i.ada, "cancel")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let cancelled: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(cancelled["digest"]["status"], "cancelled");
    let (status, _, _) = call(&i.app, control(&i.ada, "resume")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(done["report"]["conversations"], 2);
    assert_eq!(done["report"]["files_copied"], 4);
    let stored: (String, bool) =
        bragnan_db::sqlx::query_as("SELECT status, finished_at IS NOT NULL FROM agent_imports")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert_eq!(stored, ("done".to_owned(), true));

    // All of them can be read, by their owner alone.
    let all = "/api/v1/imports/conversations?limit=1";
    let (status, _, body) = call(&i.app, get(all, &i.ada)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let page: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((&page["total"], &page["more"]), (&json!(2), &json!(true)));
    let one = page["conversations"][0]["id"].as_str().unwrap().to_owned();
    let words = format!("/api/v1/imports/conversations/{one}/messages");
    let (status, _, body) = call(&i.app, get(&words, &i.ada)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let said: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(said["conversation"]["id"], one.as_str());
    assert!(!said["messages"].as_array().unwrap().is_empty());
    let (_, _, body) = call(&i.app, get(all, &i.bob)).await;
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["total"], 0);
    let archive = format!("/api/v1/imports/{id}/archive");
    for private in [&words, &archive] {
        let (status, _, _) = call(&i.app, get(private, &i.bob)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{private}");
    }

    // The archive is kept until its owner deletes it.
    let (status, h, _) = call(&i.app, get(&archive, &i.ada)).await;
    assert_eq!(status, StatusCode::OK);
    let name = h[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        name.starts_with("attachment") && name.contains("chatgpt-export.zip"),
        "{name}"
    );
    let forget = |who: &(String, String)| req("DELETE", &archive, who, Value::Null);
    let (status, _, _) = call(&i.app, forget(&i.bob)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, body) = call(&i.app, forget(&i.ada)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, _) = call(&i.app, get(&archive, &i.ada)).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (_, _, convs) = call(&i.app, get("/api/v1/conversations", &i.ada)).await;
    let convs: Value = serde_json::from_str(&convs).unwrap();
    let imported: Vec<&Value> = convs
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["imported_from"] == "chatgpt")
        .collect();
    assert_eq!(imported.len(), 2);
    let (status, _, _) = call(
        &i.app,
        req("POST", &format!("/api/v1/imports/{id}/run"), &i.ada, json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "an import runs once");

    // Something that is not from another agent is refused.
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    z.start_file("todo.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(b"milk").unwrap();
    let (status, _, _) = call(&i.app, upload(&i.ada, z.finish().unwrap().into_inner())).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

/// Imports over SSH (ADR-0057): the key and the line come back, the key is the person's own, a
/// server on a private network is refused unless listed, and cancelling deletes the key. The
/// fetch itself is tested against a real SSH server in `bragnan-agent` (`tests/import_ssh.rs`).
#[tokio::test]
async fn an_import_over_ssh_gives_a_restricted_key_and_stays_private() {
    let i = instance().await;
    let (status, _, body) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/imports/remote",
            &i.ada,
            json!({ "host": "127.0.0.1", "port": 1, "user": "ada", "folder": "claude_code" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let r: Value = serde_json::from_str(&body).unwrap();
    let id = r["id"].as_str().unwrap().to_owned();
    assert_eq!(r["path"], "~/.claude");
    // The program itself and its libraries stay there; everything else comes.
    let command = r["command"].as_str().unwrap();
    assert!(command.starts_with("tar --exclude='node_modules' "), "{command}");
    assert!(command.ends_with(" -czf - '.claude'"), "{command}");
    assert!(r["public_key"].as_str().unwrap().starts_with("ssh-ed25519 "));
    assert!(
        r["authorized_key"]
            .as_str()
            .unwrap()
            .starts_with("restrict,expiry-time=\"")
    );
    assert!(
        !body.contains("PRIVATE KEY"),
        "the private key never leaves the instance"
    );

    let (_, _, list) = call(&i.app, get("/api/v1/imports/remote", &i.ada)).await;
    assert_eq!(
        serde_json::from_str::<Value>(&list)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let (_, _, list) = call(&i.app, get("/api/v1/imports/remote", &i.bob)).await;
    assert_eq!(list, "[]");
    let (status, _, _) = call(
        &i.app,
        req(
            "DELETE",
            &format!("/api/v1/imports/remote/{id}"),
            &i.bob,
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 127.0.0.1 is not listed in BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS.
    let (status, _, body) = call(
        &i.app,
        req(
            "POST",
            &format!("/api/v1/imports/remote/{id}/host-key"),
            &i.ada,
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body.contains("not_allowed"), "{body}");

    let (status, _, body) = call(
        &i.app,
        req(
            "POST",
            "/api/v1/imports/remote",
            &i.ada,
            json!({ "host": "old.example.com", "user": "ada", "folder": "path", "path": "~/a/../../etc" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, _, body) = call(
        &i.app,
        req(
            "DELETE",
            &format!("/api/v1/imports/remote/{id}"),
            &i.ada,
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["status"],
        "cancelled"
    );
    let (status, _, _) = call(
        &i.app,
        req(
            "POST",
            &format!("/api/v1/imports/remote/{id}/fetch"),
            &i.ada,
            json!({ "host_key": "SHA256:x" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "a cancelled import has no key left");
}

/// What the assistant does there is tested against a real SSH server in `bragnan-agent` (`tests/import_ssh.rs`).
#[tokio::test]
async fn the_assistant_takes_care_of_an_old_server_only_where_it_may() {
    let wanted = json!({ "host": "127.0.0.1", "port": 1, "user": "ada", "folder": "openclaw",
                         "mode": "assistant", "freedom": "ask" });
    let make = |i: &Instance, body: &Value| req("POST", "/api/v1/imports/remote", &i.ada, body.clone());
    let i = instance().await;
    let (status, _, body) = call(&i.app, make(&i, &wanted)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let r: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((&r["mode"], &r["freedom"]), (&json!("assistant"), &json!("ask")));
    // Its key runs more than one command, and still opens nothing else.
    let line = r["authorized_key"].as_str().unwrap();
    assert!(
        line.starts_with("restrict,expiry-time=\"") && !line.contains("command="),
        "{line}"
    );
    let at = format!("/api/v1/imports/remote/{}/start", r["id"].as_str().unwrap());
    let start = |who, text: &str| req("POST", &at, who, json!({ "host_key": "SHA256:x", "text": text }));

    let (status, _, _) = call(&i.app, start(&i.bob, "Move me in")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "another person's");
    let long = "a".repeat(2_001);
    for text in ["  ", long.as_str()] {
        let (status, _, body) = call(&i.app, start(&i.ada, text)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    // 127.0.0.1 is not listed in BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS: nothing is reached, and no conversation is left.
    let (status, _, body) = call(&i.app, start(&i.ada, "Move me in")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (_, _, runs) = call(&i.app, get("/api/v1/runs/recent", &i.ada)).await;
    assert_eq!(runs, "[]");

    // Turned off: the simple way stays.
    let off = instance_with(Some("off")).await;
    let (status, _, _) = call(&off.app, make(&off, &wanted)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let mut simple = wanted.clone();
    simple["mode"] = json!("simple");
    let (status, _, body) = call(&off.app, make(&off, &simple)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}
