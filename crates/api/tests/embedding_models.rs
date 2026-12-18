#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Models memory search runs on this server (ADR-0062): an administrator installs one from the
//! catalog with a button, the worker downloads it (here from a stand-in source on the loopback,
//! with a catalog of tiny files), checks it, and the model in use cannot be removed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, extract::Path, routing::get};
use bragnan_agent::embedding_models::Install;
use bragnan_agent::memory::Embedders;
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_queue::{Handler, JobContext, JobError, Queue};
use futures_util::StreamExt;
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

const FILES: [&str; 5] = [
    "tokenizer.json",
    "config.json",
    "special_tokens_map.json",
    "tokenizer_config.json",
    "model.onnx",
];

fn bytes_of(name: &str) -> Vec<u8> {
    format!("the {name} of a tiny test model\n")
        .repeat(50)
        .into_bytes()
}

/// The stand-in for the model host: what it served, and whether it cuts `model.onnx` short.
#[derive(Clone, Default)]
struct Source {
    hits: Arc<Mutex<HashMap<String, usize>>>,
    cut: Arc<AtomicBool>,
}

impl Source {
    fn hits(&self, name: &str) -> usize {
        self.hits.lock().unwrap().get(name).copied().unwrap_or(0)
    }
}

async fn source(s: Source) -> String {
    let app = Router::new().route(
        "/files/{name}",
        get(move |Path(name): Path<String>| {
            let s = s.clone();
            async move {
                *s.hits.lock().unwrap().entry(name.clone()).or_default() += 1;
                let bytes = bytes_of(&name);
                let len = bytes.len();
                let body = if name == "model.onnx" && s.cut.load(Ordering::SeqCst) {
                    // Half the file, then the connection breaks.
                    let half = bytes[..len / 2].to_vec();
                    // The break comes a moment later, once the first half is on its way.
                    let first = futures_util::stream::iter([Ok::<_, std::io::Error>(half)]);
                    let cut = futures_util::stream::once(async {
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        Err(std::io::Error::other("cut"))
                    });
                    Body::from_stream(first.chain(cut))
                } else {
                    Body::from(bytes)
                };
                ([(header::CONTENT_LENGTH, len.to_string())], body)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/files")
}

/// A catalog of tiny models: `tiny`, and `broken`, whose model file is not the one served.
fn catalog(base: &str) -> Value {
    let model = |id: &str, tier: &str, wrong: Option<&str>| {
        json!({
            "id": id, "name": format!("Model {id}"), "tier": tier, "version": "0123456789ab",
            "languages": ["multi"], "dimensions": 8, "license": "MIT", "source": "https://example.org/model",
            "memory_mb": 64, "cores": 1,
            "files": FILES.iter().map(|f| {
                let b = bytes_of(f);
                let sum: String = Sha256::digest(&b).iter().map(|x| format!("{x:02x}")).collect();
                json!({ "name": f, "url": format!("{base}/{f}"), "size": b.len(),
                        "sha256": if wrong == Some(*f) { "0".repeat(64) } else { sum } })
            }).collect::<Vec<_>>(),
        })
    };
    json!({ "models": [model("tiny", "recommended", None), model("broken", "small", Some("model.onnx"))] })
}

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

#[derive(Clone)]
struct Person {
    app: Router,
    session: String,
    csrf: String,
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

    async fn view(&self) -> Value {
        let (s, v) = self.send("GET", "/admin/embeddings", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }
}

fn model<'a>(view: &'a Value, id: &str) -> &'a Value {
    view["local"]["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap_or(&Value::Null)
}

struct Lab {
    db: Db,
    ada: Person,
    bob: Person,
    /// The worker's side.
    embedders: Embedders,
    source: Source,
    dir: std::path::PathBuf,
}

/// An instance with an administrator, Ada, and a member, Bob.
async fn lab() -> Lab {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-models-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let src = Source::default();
    let file = storage.join("catalog.json");
    std::fs::write(&file, catalog(&source(src.clone()).await).to_string()).unwrap();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_TEST_EMBEDDING_CATALOG" => Some(file.to_string_lossy().into_owned()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let embedders = Embedders::from_config(&cfg, envelope.clone());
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
    let person = |h: HeaderMap| Person {
        app: app.clone(),
        session: cookie(&h, "bragnan_session="),
        csrf: cookie(&h, "bragnan_csrf="),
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
    let ada = person(h);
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
    let bob = person(h);
    Lab {
        db,
        ada,
        bob,
        embedders,
        source: src,
        dir: storage.join("models").join("embeddings"),
    }
}

impl Lab {
    /// Runs the installation jobs waiting, as the worker does. Returns their outcomes.
    async fn work(&self) -> Vec<Result<(), String>> {
        let queue = Queue::new(self.db.clone());
        let jobs = queue
            .claim("test-worker", &["memory".into()], 10, 60_000)
            .await
            .unwrap();
        let mut out = Vec::new();
        for job in jobs {
            if job.kind != bragnan_agent::embedding_models::INSTALL_KIND {
                queue.complete(job.id, "test-worker").await.unwrap();
                continue;
            }
            let id = job.id;
            let ctx = JobContext {
                cancel: tokio_util::sync::CancellationToken::new(),
                queue: queue.clone(),
            };
            let r = Install {
                embedders: self.embedders.clone(),
            }
            .handle(job, ctx)
            .await;
            match &r {
                Ok(()) => drop(queue.complete(id, "test-worker").await),
                Err(JobError::Retryable(m)) => drop(queue.fail(id, "test-worker", m, true).await),
                Err(JobError::Permanent(m)) => drop(queue.fail(id, "test-worker", m, false).await),
            }
            out.push(r.map_err(|e| e.to_string()));
        }
        out
    }

    async fn jobs(&self, kind: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = $1")
            .bind(kind)
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn an_administrator_installs_a_model_with_a_button() {
    let lab = lab().await;
    let view = lab.ada.view().await;
    assert_eq!(view["local"]["engine"], "worker", "no worker has reported yet");
    assert_eq!(view["local"]["takes_next"], true);
    assert_eq!(model(&view, "tiny")["state"], "available");
    let size: usize = FILES.iter().map(|f| bytes_of(f).len()).sum();
    assert_eq!(model(&view, "tiny")["size"], size);

    // A member can neither look nor act.
    for (method, uri) in [
        ("GET", "/admin/embeddings"),
        ("POST", "/admin/embeddings/models/tiny"),
        ("POST", "/admin/embeddings/models/tiny/cancel"),
        ("DELETE", "/admin/embeddings/models/tiny"),
    ] {
        let (s, _) = lab.bob.send(method, uri, Value::Null).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    let (s, _) = lab
        .ada
        .send("POST", "/admin/embeddings/models/nothing", Value::Null)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Two administrators click at the same time: one download.
    let (a, b) = tokio::join!(
        lab.ada.send("POST", "/admin/embeddings/models/tiny", Value::Null),
        lab.ada.send("POST", "/admin/embeddings/models/tiny", Value::Null),
    );
    assert_eq!((a.0, b.0), (StatusCode::ACCEPTED, StatusCode::ACCEPTED));
    assert_eq!(model(&b.1, "tiny")["state"], "waiting");
    assert_eq!(lab.jobs("memory.install_model").await, 1);

    // The worker does it: the files are checked and put in place.
    assert_eq!(lab.work().await, vec![Ok(())]);
    let dir = lab.dir.join("tiny");
    assert_eq!(
        std::fs::read(dir.join("model.onnx")).unwrap(),
        bytes_of("model.onnx")
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("VERSION")).unwrap(),
        "0123456789ab\n"
    );
    assert!(!lab.dir.join(".tiny.installing").exists());

    // Memory search had no model: it takes this one, and texts get vectors.
    let view = lab.ada.view().await;
    assert_eq!((&view["mode"], &view["model"]), (&json!("local"), &json!("tiny")));
    assert_eq!(model(&view, "tiny")["state"], "installed");
    assert_eq!(model(&view, "tiny")["in_use"], true);
    assert_eq!(view["local"]["takes_next"], false);
    assert!(lab.jobs("memory.sweep").await >= 1);

    // Installing it again is nothing to do.
    let (s, _) = lab
        .ada
        .send("POST", "/admin/embeddings/models/tiny", Value::Null)
        .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(lab.jobs("memory.install_model").await, 1);

    // The model in use stays; once another choice is made, it goes.
    let (s, v) = lab
        .ada
        .send("DELETE", "/admin/embeddings/models/tiny", Value::Null)
        .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("model_in_use"))
    );
    assert!(dir.join("model.onnx").is_file());
    let (s, v) = lab
        .ada
        .send(
            "PUT",
            "/admin/embeddings",
            json!({ "mode": "off", "allow_remote": false }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = lab
        .ada
        .send("DELETE", "/admin/embeddings/models/tiny", Value::Null)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(model(&v, "tiny")["state"], "available");
    assert!(!dir.exists());

    // Only an installed model can be chosen.
    let (s, v) = lab
        .ada
        .send(
            "PUT",
            "/admin/embeddings",
            json!({ "mode": "local", "model": "tiny", "allow_remote": false }),
        )
        .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("not_installed"))
    );

    // The worker says what it runs on.
    sqlx::query(
        "INSERT INTO worker_heartbeats (worker_id, queues, version, machine)
         VALUES ('w1', '{memory}', '1', '{\"local_models\": \"ready\", \"cores\": 4, \"memory_mb\": 8000}')",
    )
    .execute(lab.db.system())
    .await
    .unwrap();
    let view = lab.ada.view().await;
    assert_eq!(view["local"]["engine"], "ready");
    assert_eq!(view["local"]["machine"]["cores"], 4);
    assert_eq!(model(&view, "tiny")["assessment"]["rating"], "suited");
}

#[tokio::test]
async fn a_file_that_is_not_the_expected_one_is_not_kept() {
    let lab = lab().await;
    let (s, _) = lab
        .ada
        .send("POST", "/admin/embeddings/models/broken", Value::Null)
        .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let out = lab.work().await;
    assert!(
        matches!(&out[..], [Err(e)] if e.starts_with("permanent: checksum")),
        "{out:?}"
    );
    assert!(!lab.dir.join("broken").exists());
    assert!(!lab.dir.join(".broken.installing").exists());
    let view = lab.ada.view().await;
    assert_eq!(
        (&model(&view, "broken")["state"], &model(&view, "broken")["error"]),
        (&json!("failed"), &json!("checksum"))
    );
    // Nothing was put in its place, and memory search still has no model.
    assert_eq!(view["local"]["takes_next"], true);

    // Trying again is possible.
    let (s, v) = lab
        .ada
        .send("POST", "/admin/embeddings/models/broken", Value::Null)
        .await;
    assert_eq!(
        (s, &model(&v, "broken")["state"]),
        (StatusCode::ACCEPTED, &json!("waiting"))
    );
}

#[tokio::test]
async fn an_interrupted_download_goes_on_from_the_files_already_received() {
    let lab = lab().await;
    lab.source.cut.store(true, Ordering::SeqCst);
    let (s, _) = lab
        .ada
        .send("POST", "/admin/embeddings/models/tiny", Value::Null)
        .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let out = lab.work().await;
    assert!(
        matches!(&out[..], [Err(e)] if e.starts_with("retryable: interrupted")),
        "{out:?}"
    );
    // The complete files are kept for the next try; the broken one is not counted as done.
    let staging = lab.dir.join(".tiny.installing");
    assert!(staging.join("tokenizer.json").is_file());
    assert!(!staging.join("model.onnx").exists());
    let view = lab.ada.view().await;
    assert_eq!(model(&view, "tiny")["state"], "waiting");
    assert!(model(&view, "tiny")["received"].as_u64().unwrap() > 0);

    // The line is back: the next try (after the queue's delay) fetches only what is missing.
    lab.source.cut.store(false, Ordering::SeqCst);
    sqlx::query("UPDATE jobs SET run_at = now() WHERE kind = 'memory.install_model'")
        .execute(lab.db.system())
        .await
        .unwrap();
    assert_eq!(lab.work().await, vec![Ok(())]);
    assert_eq!(lab.source.hits("tokenizer.json"), 1);
    assert_eq!(lab.source.hits("model.onnx"), 2);
    assert!(lab.dir.join("tiny").join("model.onnx").is_file());
}

#[tokio::test]
async fn an_installation_can_be_cancelled() {
    let lab = lab().await;
    lab.ada
        .send("POST", "/admin/embeddings/models/tiny", Value::Null)
        .await;
    std::fs::create_dir_all(lab.dir.join(".tiny.installing")).unwrap();
    std::fs::write(lab.dir.join(".tiny.installing").join("config.json"), b"partial").unwrap();
    // Removing it now is refused: it is being installed.
    let (s, v) = lab
        .ada
        .send("DELETE", "/admin/embeddings/models/tiny", Value::Null)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    let (s, v) = lab
        .ada
        .send("POST", "/admin/embeddings/models/tiny/cancel", Value::Null)
        .await;
    assert_eq!(
        (s, &model(&v, "tiny")["state"]),
        (StatusCode::OK, &json!("available"))
    );
    assert_eq!(lab.work().await, vec![]);
    // A worker starting cleans what nobody will finish.
    bragnan_agent::embedding_models::clean(&lab.db, lab.embedders.store())
        .await
        .unwrap();
    assert!(!lab.dir.join(".tiny.installing").exists());
}
