#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Skills (PL-006): written by the person (active), imported from a SKILL.md file (waiting for
//! review, with provenance), approved, turned off, exported, and private to each person.

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::sqlx;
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
    app: Router,
    ada: (String, String),
    bob: (String, String),
}

async fn instance() -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-apps-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let storage_s = storage.to_string_lossy().into_owned();
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage_s.clone()),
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
    Instance { db, app, ada, bob }
}

fn import(who: &(String, String), file: &str) -> Request<Body> {
    Request::post("/api/v1/skills/import?file_name=weekly.md")
        .header(header::CONTENT_TYPE, "text/markdown")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(Body::from(file.to_string()))
        .unwrap()
}

const FILE: &str = "---\nname: weekly-review\ndescription: Friday review of the week\n\
                    tools: [list_tasks, launch_rockets]\nauthor: Ada\nlicense: CC-BY-4.0\n---\n\n\
                    1. List open tasks.\n2. Ask what to carry over.\n";

/// How many of a list came from the person, not with Bragnan (ADR-0088).
fn own(list: &str) -> usize {
    let list: Vec<Value> = serde_json::from_str(list).unwrap();
    list.iter().filter(|s| s["source"] != "bragnan").count()
}

#[tokio::test]
async fn skills_are_reviewed_exported_and_private() {
    let i = instance().await;
    let mine = json!({"name": "morning-brief", "description": "What to tell me each morning",
                      "instructions": "Weather, then today's tasks.", "tools": ["list_tasks"]});
    let (s, _, body) = call(&i.app, req("POST", "/api/v1/skills", &i.ada, mine.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["source"].as_str()),
        (Some("active"), Some("user"))
    );
    let (s, _, body) = call(&i.app, req("POST", "/api/v1/skills", &i.ada, mine)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body.contains("taken"));
    let secret = json!({"name": "deploy", "description": "Deploy",
                        "instructions": "token ghp_abcdefghijklmnopqrstuvwxyz0123456789AB"});
    assert_eq!(
        call(&i.app, req("POST", "/api/v1/skills", &i.ada, secret))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // Imported: waits for review, keeps where it came from, flags tools this instance lacks.
    let (s, _, body) = call(&i.app, import(&i.ada, FILE)).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["status"], "review");
    assert_eq!(v["source"], "import");
    assert_eq!(v["origin"]["file"], "weekly.md");
    assert_eq!(v["origin"]["author"], "Ada");
    assert_eq!(v["origin"]["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(v["unknown_tools"], json!(["launch_rockets"]));
    let id = v["id"].as_str().unwrap().to_string();
    assert_eq!(call(&i.app, import(&i.ada, FILE)).await.0, StatusCode::CONFLICT);
    assert_eq!(
        call(&i.app, import(&i.ada, "no front matter")).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let status = format!("/api/v1/skills/{id}/status");
    let (s, _, body) = call(&i.app, req("PUT", &status, &i.ada, json!({"status": "active"}))).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["status"], "active");
    let approved: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'skill.approved' AND target_id = $1",
    )
    .bind(&id)
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(approved, 1);
    assert_eq!(
        call(&i.app, req("PUT", &status, &i.ada, json!({"status": "review"})))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "only the agent and imports put skills in review"
    );

    // Export gives back a SKILL.md with the provenance.
    let (s, h, body) = call(&i.app, get(&format!("/api/v1/skills/{id}/export"), &i.ada)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("weekly-review.md")
    );
    assert!(body.starts_with("---\nname: weekly-review\n"), "{body}");
    assert!(body.contains("author: \"Ada\""));
    assert!(body.contains("2. Ask what to carry over."));

    // Bob sees none of it.
    let (_, _, list) = call(&i.app, get("/api/v1/skills", &i.bob)).await;
    assert_eq!(own(&list), 0, "{list}");
    assert_eq!(
        call(&i.app, get(&format!("/api/v1/skills/{id}/export"), &i.bob))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &i.app,
            req("DELETE", &format!("/api/v1/skills/{id}"), &i.bob, Value::Null)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &i.app,
            req("DELETE", &format!("/api/v1/skills/{id}"), &i.ada, Value::Null)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        z.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn import_zip(who: &(String, String), bytes: Vec<u8>) -> Request<Body> {
    Request::post("/api/v1/skills/import?file_name=pdf-report.zip")
        .header(header::CONTENT_TYPE, "application/zip")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(Body::from(bytes))
        .unwrap()
}

const FOLDER_SKILL: &str = "---\nname: pdf-report\ndescription: Make a report from a CSV\n---\n\n\
                            1. Read references/format.md.\n2. Run scripts/report.py with the CSV.\n";

#[tokio::test]
async fn skill_folders_are_imported_reviewed_and_exported_with_their_files() {
    let i = instance().await;
    let archive = zip(&[
        ("pdf-report/SKILL.md", FOLDER_SKILL.as_bytes()),
        ("pdf-report/references/format.md", b"# Format\nTwo columns."),
        (
            "pdf-report/scripts/report.py",
            b"import sys\nprint(sys.argv[1:])\n",
        ),
        ("pdf-report/assets/logo.png", b"\x89PNG\r\n\x1a\n\xff"),
    ]);
    let (s, _, body) = call(&i.app, import_zip(&i.ada, archive)).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    // Still reviewed first; what was left out is listed.
    assert_eq!(
        (v["status"].as_str(), v["source"].as_str()),
        (Some("review"), Some("import"))
    );
    assert_eq!(v["origin"]["file"], "pdf-report.zip");
    assert_eq!(v["origin"]["skipped"], json!(["assets/logo.png"]));
    assert_eq!(
        v["files"],
        json!([
            { "path": "references/format.md", "kind": "reference", "size": 21 },
            { "path": "scripts/report.py", "kind": "script", "size": 31 }
        ])
    );
    let id = v["id"].as_str().unwrap().to_owned();
    // The review shows every file in full.
    let (s, _, body) = call(&i.app, get(&format!("/api/v1/skills/{id}/files"), &i.ada)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let files: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(files[1]["content"], "import sys\nprint(sys.argv[1:])\n");
    assert_eq!(files[1]["kind"], "script");
    // Bob sees none of it.
    assert_eq!(
        call(&i.app, get(&format!("/api/v1/skills/{id}/files"), &i.bob))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let theirs: i64 = sqlx::query_scalar("SELECT count(*) FROM skill_files")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(theirs, 2);

    // Export gives the folder back as a zip that imports to the same skill.
    let res = i
        .app
        .clone()
        .oneshot(get(&format!("/api/v1/skills/{id}/export"), &i.ada))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "application/zip");
    assert!(
        res.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("pdf-report.zip")
    );
    let exported = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    let (s, _, body) = call(&i.app, import_zip(&i.bob, exported)).await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let again: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(again["files"], v["files"]);
    assert_eq!(again["status"], "review");

    // Editing the text keeps the files; deleting the skill deletes them.
    let (s, _, body) = call(
        &i.app,
        req(
            "PUT",
            &format!("/api/v1/skills/{id}"),
            &i.ada,
            json!({"name": "pdf-report", "description": "Make a report", "instructions": "Run scripts/report.py."}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["files"], v["files"]);
    call(
        &i.app,
        req("DELETE", &format!("/api/v1/skills/{id}"), &i.ada, Value::Null),
    )
    .await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM skill_files")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(left, 2, "only Bob's copy is left");
}

#[tokio::test]
async fn unsafe_or_oversized_skill_folders_are_refused() {
    let i = instance().await;
    let escape = zip(&[("SKILL.md", FOLDER_SKILL.as_bytes()), ("../scripts/x.py", b"x")]);
    assert_eq!(
        call(&i.app, import_zip(&i.ada, escape)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let big = vec![b'a'; 128 * 1024 + 1];
    let large = zip(&[("SKILL.md", FOLDER_SKILL.as_bytes()), ("references/big.md", &big)]);
    assert_eq!(
        call(&i.app, import_zip(&i.ada, large)).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let secret = zip(&[
        ("SKILL.md", FOLDER_SKILL.as_bytes()),
        (
            "scripts/deploy.sh",
            b"curl -H 'Authorization: token ghp_abcdefghijklmnopqrstuvwxyz0123456789AB'",
        ),
    ]);
    assert_eq!(
        call(&i.app, import_zip(&i.ada, secret)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (_, _, list) = call(&i.app, get("/api/v1/skills", &i.ada)).await;
    assert_eq!(own(&list), 0, "{list}");
}

/// A skill's history and the changes the assistant proposes (ADR-0095): earlier texts come back, a
/// proposal is applied only when its owner accepts it, and nobody else sees any of it.
#[tokio::test]
async fn a_skill_keeps_its_history_and_changes_wait_for_their_owner() {
    let i = instance().await;
    let text =
        |steps: &str| json!({"name": "morning-brief", "description": "Each morning", "instructions": steps});
    let read = |body: &str| serde_json::from_str::<Value>(body).unwrap();

    let (s, _, body) = call(&i.app, get("/api/v1/skills/learning", &i.ada)).await;
    assert_eq!(
        (s, read(&body)),
        (StatusCode::OK, json!({"instance": "propose", "mode": "propose"}))
    );
    let careful = json!({"preferences": {"learning": "off"}});
    assert_eq!(
        call(&i.app, req("PATCH", "/api/v1/me", &i.ada, careful)).await.0,
        StatusCode::OK
    );
    let (_, _, body) = call(&i.app, get("/api/v1/skills/learning", &i.ada)).await;
    assert_eq!(read(&body)["mode"], "off");
    let unknown = json!({"preferences": {"learning": "apply"}});
    let (s, _, body) = call(&i.app, req("PATCH", "/api/v1/me", &i.ada, unknown)).await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "only the instance opens more: {body}"
    );

    let (_, _, body) = call(&i.app, req("POST", "/api/v1/skills", &i.ada, text("Weather."))).await;
    let id = read(&body)["id"].as_str().unwrap().to_owned();
    let one = format!("/api/v1/skills/{id}");
    let (s, _, body) = call(&i.app, req("PUT", &one, &i.ada, text("Weather, then tasks."))).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(
        (&read(&body)["version"], &read(&body)["learned"]),
        (&json!(2), &json!(false))
    );
    let history = format!("{one}/versions");
    let (_, _, body) = call(&i.app, get(&history, &i.ada)).await;
    let v = read(&body);
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(
        (&v[0]["version"], &v[0]["instructions"]),
        (&json!(1), &json!("Weather."))
    );

    let back = format!("{history}/1/restore");
    assert_eq!(
        call(&i.app, req("POST", &back, &i.bob, Value::Null)).await.0,
        StatusCode::NOT_FOUND
    );
    let (s, _, body) = call(&i.app, req("POST", &back, &i.ada, Value::Null)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let v = read(&body);
    assert_eq!(
        (&v["version"], &v["instructions"], &v["restored_from"]),
        (&json!(3), &json!("Weather."), &json!(1))
    );
    let (s, _, _) = call(&i.app, get(&history, &i.bob)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let propose = async |steps: &str| -> uuid::Uuid {
        sqlx::query_scalar(
            "INSERT INTO skill_changes (id, tenant_id, user_id, skill_id, based_on, kind, description, instructions, tools, reason)
             SELECT gen_random_uuid(), tenant_id, user_id, id, version, 'improve', description, $2, tools, 'A step was missing'
             FROM skills WHERE id = $1 RETURNING id",
        )
        .bind(uuid::Uuid::parse_str(&id).unwrap())
        .bind(steps)
        .fetch_one(i.db.system())
        .await
        .unwrap()
    };
    let no = propose("Nothing.").await;
    let (_, _, body) = call(&i.app, get("/api/v1/skills", &i.ada)).await;
    let shown = read(&body)
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id.as_str())
        .unwrap()
        .clone();
    assert_eq!(shown["proposal"]["reason"], "A step was missing");
    assert_eq!(
        shown["instructions"], "Weather.",
        "a proposal changes nothing by itself"
    );
    let answer = |change: uuid::Uuid, who, accept: bool| {
        req(
            "POST",
            &format!("/api/v1/skills/changes/{change}"),
            who,
            json!({"accept": accept}),
        )
    };
    assert_eq!(
        call(&i.app, answer(no, &i.bob, true)).await.0,
        StatusCode::CONFLICT
    );
    let (s, _, body) = call(&i.app, answer(no, &i.ada, false)).await;
    assert_eq!(
        (s, &read(&body)["instructions"]),
        (StatusCode::OK, &json!("Weather."))
    );
    let yes = propose("Weather, tasks, then mail.").await;
    let (s, _, body) = call(&i.app, answer(yes, &i.ada, true)).await;
    assert_eq!(
        (s, &read(&body)["instructions"]),
        (StatusCode::OK, &json!("Weather, tasks, then mail."))
    );
    assert_eq!(read(&body)["proposal"], Value::Null);
    let accepted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'skill.change_accepted' AND target_id = $1",
    )
    .bind(&id)
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(accepted, 1);
}
