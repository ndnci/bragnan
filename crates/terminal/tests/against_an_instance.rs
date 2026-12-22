//! The program itself, against an instance made of a few answers: pairing, asking, and what a script sees.
#![allow(clippy::unwrap_used)]

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use aws_lc_rs::{digest, signature, signature::KeyPair as _};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};

const RUN: &str = "01900000-0000-7000-8000-0000aaaa1111";
const FILE: &str = "01900000-0000-7000-8000-0000bbbb2222";

/// What the instance was sent, and the text of its one file.
struct Seen {
    heard: Mutex<Vec<(String, Value)>>,
    file: Mutex<(i64, String)>,
    /// The answer of the request waits for an approval.
    asks: Mutex<bool>,
    fingerprint: String,
    document: Value,
}

type Shared = Arc<Seen>;

impl Seen {
    fn hear(&self, what: &str, value: Value) {
        self.heard.lock().unwrap().push((what.into(), value));
    }

    fn last(&self, what: &str) -> Value {
        let heard = self.heard.lock().unwrap();
        heard
            .iter()
            .rev()
            .find(|(w, _)| w == what)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

fn signed_in(headers: &HeaderMap) -> bool {
    headers.get("authorization").is_some_and(|v| v == "Bearer second")
}

async fn events(State(seen): State<Shared>, headers: HeaderMap) -> impl IntoResponse {
    if !signed_in(&headers) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "code": "unauthorized" }))).into_response();
    }
    let mut text = String::new();
    let mut add = |n: u32, name: &str, payload: Value| {
        text.push_str(&format!(
            "id: {n}\nevent: {name}\ndata: {}\n\n",
            json!({ "payload": payload })
        ));
    };
    add(1, "run.status", json!({ "status": "running" }));
    add(
        2,
        "step.created",
        json!({ "step_id": "s", "kind": "tool", "title": "Search the web" }),
    );
    if *seen.asks.lock().unwrap() {
        add(
            3,
            "approval.requested",
            json!({ "approval_id": "an-approval", "title": "Pay", "risk": "critical" }),
        );
    } else {
        add(
            3,
            "message.created",
            json!({ "role": "agent", "content": "It is **sunny**\u{9b}2J." }),
        );
        add(4, "run.status", json!({ "status": "succeeded" }));
    }
    ([(header::CONTENT_TYPE, "text/event-stream")], text).into_response()
}

/// A new version of the file, refused when it was written from another one than the current.
async fn upload(
    State(seen): State<Shared>,
    Query(q): Query<Vec<(String, String)>>,
    body: String,
) -> impl IntoResponse {
    let part = |name: &str| {
        q.iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    seen.hear(
        "upload",
        json!({ "name": part("name"), "replace": part("replace") }),
    );
    let mut file = seen.file.lock().unwrap();
    if part("base") != file.0.to_string() {
        let refused =
            json!({ "title": "The file changed.", "fields": [{ "field": "base", "code": "changed" }] });
        return (StatusCode::CONFLICT, Json(refused)).into_response();
    }
    *file = (file.0 + 1, body);
    Json(json!({ "id": FILE, "name": part("name"), "current_version": file.0 })).into_response()
}

async fn instance() -> (String, Shared) {
    let key = signature::Ed25519KeyPair::generate().unwrap();
    let public = key.public_key().as_ref();
    let print = digest::digest(&digest::SHA256, public);
    let fingerprint = format!("SHA256:{}", URL_SAFE_NO_PAD.encode(print));
    let document = json!({
        "protocol": "bragnan/1", "instance_id": "an-instance", "url": "x", "public_key": URL_SAFE_NO_PAD.encode(public),
        "fingerprint": fingerprint,
    })
    .to_string();
    let proof = URL_SAFE_NO_PAD.encode(key.sign(document.as_bytes()));
    let seen: Shared = Arc::new(Seen {
        heard: Mutex::default(),
        file: Mutex::new((1, "one\n".into())),
        asks: Mutex::new(false),
        fingerprint,
        document: json!({ "document": document, "signature": proof }),
    });
    let pair = |State(seen): State<Shared>, Json(sent): Json<Value>| async move {
        seen.hear("pair", sent);
        Json(json!({
            "token": "first", "refresh_token": "once", "expires_at": "2020-01-01T00:00:00Z",
            "fingerprint": seen.fingerprint, "instance_id": "an-instance", "kind": "cli",
        }))
    };
    let refresh = |State(seen): State<Shared>, Json(sent): Json<Value>| async move {
        seen.hear("refresh", sent);
        Json(json!({ "token": "second", "refresh_token": "twice", "expires_at": "2100-01-01T00:00:00Z" }))
    };
    let run = |State(seen): State<Shared>, Json(sent): Json<Value>| async move {
        seen.hear("run", sent);
        Json(json!({ "run": { "id": RUN, "conversation_id": "a-conversation" } }))
    };
    let files = |State(seen): State<Shared>| async move {
        let version = seen.file.lock().unwrap().0;
        let file = json!({ "id": FILE, "name": "notes.md", "size": 4, "current_version": version });
        Json(json!({ "files": [file], "folders": [] }))
    };
    let app = Router::new()
        .route(
            "/.well-known/bragnan",
            get(|State(s): State<Shared>| async move { Json(s.document.clone()) }),
        )
        .route("/api/v1/auth/pair", post(pair))
        .route("/api/v1/auth/refresh", post(refresh))
        .route(
            "/api/v1/me",
            get(|| async { Json(json!({ "user": { "locale": "en", "display_name": "Sam" } })) }),
        )
        .route("/api/v1/runs", post(run))
        .route("/api/v1/runs/{id}/events/stream", get(events))
        .route(
            "/api/v1/approvals",
            get(|| async { Json(json!([{ "id": "an-approval", "run_id": RUN, "title": "Pay" }])) }),
        )
        .route("/api/v1/files", get(files))
        .route("/api/v1/files/upload", post(upload))
        .route(
            "/api/v1/files/{id}/content",
            get(|State(s): State<Shared>| async move { s.file.lock().unwrap().1.clone() }),
        )
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, seen)
}

/// A folder of its own, removed at the end.
struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let id = URL_SAFE_NO_PAD.encode(signature::Ed25519KeyPair::generate().unwrap().public_key());
        let folder = std::env::temp_dir().join(format!("bragnan-terminal-{id}"));
        std::fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    async fn run(&self, words: &[&str], piped: &str) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_bragnan-terminal"));
        command
            .args(words)
            .current_dir(&self.0)
            .env("BRAGNAN_TERMINAL_HOME", self.0.join("kept"))
            .env("TMPDIR", &self.0)
            .env_remove("VISUAL")
            .env("EDITOR", "sh ./editor")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let piped = piped.to_owned();
        tokio::task::spawn_blocking(move || {
            let mut child = command.spawn().unwrap();
            // A command that reads nothing may be over already.
            child.stdin.take().unwrap().write_all(piped.as_bytes()).ok();
            child.wait_with_output().unwrap()
        })
        .await
        .unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn said(output: &Output) -> (Option<i32>, String, String) {
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
    (output.status.code(), text(&output.stdout), text(&output.stderr))
}

async fn paired(home: &Home, url: &str, seen: &Shared) {
    let link = format!("bragnan://pair?url={url}&code=bgp_abc&fp={}", seen.fingerprint);
    let (code, _, err) = said(&home.run(&["pair", &link, "--name", "Desk"], "").await);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        seen.last("pair"),
        json!({ "code": "bgp_abc", "device_name": "Desk" })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_is_paired_and_asks() {
    let (url, seen) = instance().await;
    let home = Home::new();
    let (code, out, err) = said(&home.run(&["ask", "Hello"], "").await);
    assert!(
        code == Some(1) && out.is_empty() && err.contains("bragnan pair"),
        "{err}"
    );

    paired(&home, &url, &seen).await;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &str| std::fs::metadata(home.0.join(p)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode("kept"), mode("kept/session.json")), (0o700, 0o600));
    }

    // The first token is over: the one after it is asked for once, and kept.
    let (code, out, err) = said(
        &home
            .run(&["ask", "What", "is wrong?", "--new"], "error 1\n")
            .await,
    );
    assert_eq!((code, out.as_str()), (Some(0), "It is **sunny**2J.\n"), "{err}");
    assert_eq!(seen.last("refresh"), json!({ "refresh_token": "once" }));
    let sent = seen.last("run");
    assert_eq!(sent["text"], "What is wrong?\n\n```\nerror 1\n```");
    assert_eq!(sent["new_topic"], true);
    assert!(sent["private"].is_null());
    for (option, how) in [("--private", "with_memory"), ("--private=blank", "blank")] {
        let (code, _, err) = said(&home.run(&["ask", option, "A", "secret"], "").await);
        assert_eq!(code, Some(0), "{err}");
        let sent = seen.last("run");
        assert_eq!(
            (&sent["private"], &sent["text"]),
            (&json!(how), &json!("A secret"))
        );
    }

    let (code, out, _) = said(&home.run(&["--json", "requests", "follow", RUN], "").await);
    let read: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((code, &read["status"]), (Some(0), &json!("succeeded")));
    assert_eq!(
        seen.heard
            .lock()
            .unwrap()
            .iter()
            .filter(|(w, _)| w == "refresh")
            .count(),
        1
    );

    // Nobody can answer in a script: the approval waits in the inbox, and is never accepted.
    *seen.asks.lock().unwrap() = true;
    let (code, _, err) = said(&home.run(&["ask", "Pay"], "y\n").await);
    assert_eq!(code, Some(3), "{err}");
    assert!(err.contains("inbox"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_server_gets_no_code() {
    let (url, seen) = instance().await;
    let home = Home::new();
    let link = format!("bragnan://pair?url={url}&code=bgp_abc&fp=SHA256:another");
    let (code, _, _) = said(&home.run(&["pair", &link], "").await);
    assert_eq!(code, Some(1));
    assert_eq!(seen.last("pair"), Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_comes_without_writing_over_another() {
    let (url, seen) = instance().await;
    let home = Home::new();
    paired(&home, &url, &seen).await;
    let here = home.0.join("notes.md");
    assert_eq!(said(&home.run(&["files", "get", "notes"], "").await).0, Some(0));
    assert_eq!(std::fs::read_to_string(&here).unwrap(), "one\n");
    std::fs::write(&here, "mine").unwrap();
    let (code, _, err) = said(&home.run(&["files", "get", "notes"], "").await);
    assert!(code == Some(1) && err.contains("--force"), "{err}");
    assert_eq!(std::fs::read_to_string(&here).unwrap(), "mine");
    let (_, out, _) = said(&home.run(&["files", "get", "notes.md", "-o", "-"], "").await);
    assert_eq!(out, "one\n");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_edited_from_the_version_that_was_read() {
    let (url, seen) = instance().await;
    let home = Home::new();
    paired(&home, &url, &seen).await;
    std::fs::write(home.0.join("editor"), "echo two >> \"$1\"").unwrap();
    let edit = ["files", "edit", "notes.md"];
    let (code, _, err) = said(&home.run(&edit, "").await);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(*seen.file.lock().unwrap(), (2, "one\ntwo\n".to_owned()));
    assert_eq!(
        seen.last("upload"),
        json!({ "name": "notes.md", "replace": FILE })
    );

    // Someone else saves while the editor is open: nothing is written over theirs, and nothing is lost.
    std::fs::write(home.0.join("editor"), format!(
        "echo mine >> \"$1\"; curl -s -X POST -d theirs '{url}/api/v1/files/upload?base=2&name=x' >/dev/null"
    ))
    .unwrap();
    let (code, _, err) = said(&home.run(&edit, "").await);
    assert!(code == Some(1) && err.contains("changed while"), "{err}");
    assert_eq!(seen.file.lock().unwrap().1, "theirs");
    let kept = err
        .lines()
        .find_map(|l| l.strip_prefix("Your text is kept in "))
        .unwrap();
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "one\ntwo\nmine\n");
}
