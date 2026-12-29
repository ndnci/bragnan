#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Models that run on this server (ADR-0087), with a stand-in for LocalAI on the loopback: an
//! administrator installs one when the server can run it, follows and stops the download, removes
//! it when nobody uses it, and everybody finds what is installed in the provider "This server".

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, RawQuery, State};
use axum::{Json, Router, body::Body, routing::get, routing::post};
use bragnan_agent::local_models::{LocalModels, put_aside};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
const GB: u64 = 1024 * 1024 * 1024;
/// Small models of the catalog: one that answers, one that draws, one that reads for the memory.
const CHAT: &str = "lfm2.5-230m";
const DRAWS: &str = "sd-1.5-ggml";
const READS: &str = "bge-small-en-v1.5-q8-0";

/// What the stand-in has.
#[derive(Default)]
struct Has {
    models: BTreeMap<String, u64>,
    /// Downloads: the model and what it says of its progress.
    jobs: BTreeMap<Uuid, (String, Value)>,
    settings: Value,
    config: Value,
    disk: u64,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Has>>);

type Answer = (StatusCode, Json<Value>);

fn ok(v: Value) -> Answer {
    (StatusCode::OK, Json(v))
}

impl Fake {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Has {
            disk: 200 * GB,
            settings: json!({ "max_active_backends": 1, "watchdog_idle_timeout": "15m0s",
                              "memory_reclaimer_threshold": 0.9 }),
            config: json!({ "name": CHAT, "context_size": 128_000, "options": ["use_jinja:true"] }),
            ..Has::default()
        })))
    }

    fn start(&self, name: &str) -> Uuid {
        let job = Uuid::now_v7();
        let progress =
            json!({ "processed": false, "progress": 25.0, "current_bytes": 10, "total_bytes": 40 });
        self.0
            .lock()
            .unwrap()
            .jobs
            .insert(job, (name.to_owned(), progress));
        job
    }

    /// The models being downloaded.
    fn downloading(&self) -> Vec<String> {
        let has = self.0.lock().unwrap();
        let open = has.jobs.values().filter(|(_, p)| p["processed"] == false);
        open.map(|(n, _)| n.clone()).collect()
    }

    /// Ends every download in progress: they are installed, or they failed with `error`.
    fn finish(&self, error: Option<&str>) {
        let mut has = self.0.lock().unwrap();
        let mut done = Vec::new();
        for (name, p) in has.jobs.values_mut().filter(|(_, p)| p["processed"] == false) {
            *p = json!({ "processed": true, "error": error });
            done.push(name.clone());
        }
        if error.is_none() {
            has.models.extend(done.into_iter().map(|n| (n, 150_000_000)));
        }
    }

    /// LocalAI forgets its downloads when it restarts.
    fn restart(&self) {
        self.0.lock().unwrap().jobs.clear();
    }

    async fn serve(&self) -> String {
        let can = |name: &str| match name {
            DRAWS => json!(["FLAG_IMAGE"]),
            READS => json!(["FLAG_EMBEDDINGS"]),
            _ => json!(["FLAG_CHAT", "FLAG_COMPLETION"]),
        };
        let app = Router::new()
            .route(
                "/api/resources",
                get(|State(f): State<Fake>| async move {
                    ok(
                        json!({ "cpu": { "logical_cores": 8 }, "ram": { "total": 16 * GB },
                               "disk": { "available": f.0.lock().unwrap().disk }, "gpus": [] }),
                    )
                }),
            )
            .route(
                "/api/models/storage",
                get(|State(f): State<Fake>| async move {
                    let has = f.0.lock().unwrap();
                    let models: Vec<Value> = has
                        .models
                        .iter()
                        .map(|(n, s)| json!({ "name": n, "size_bytes": s }))
                        .collect();
                    ok(json!({ "models": models }))
                }),
            )
            .route(
                "/api/models/capabilities",
                get(move |State(f): State<Fake>| async move {
                    let has = f.0.lock().unwrap();
                    let data: Vec<Value> = has
                        .models
                        .keys()
                        .map(|n| json!({ "id": n, "capabilities": can(n), "context_size": 8192 }))
                        .collect();
                    ok(json!({ "data": data }))
                }),
            )
            .route(
                "/api/models/install/{name}",
                post(
                    |State(f): State<Fake>, Path(name): Path<String>, RawQuery(q): RawQuery| async move {
                        // The build of that name, never one LocalAI picks by itself.
                        assert_eq!(q, Some(format!("variant={name}")));
                        ok(json!({ "jobID": f.start(&name) }))
                    },
                ),
            )
            .route(
                "/models/import-uri",
                post(|State(f): State<Fake>, Json(b): Json<Value>| async move {
                    let uri = b["uri"].as_str().unwrap();
                    assert!(uri.starts_with("huggingface://"), "{uri}");
                    ok(json!({ "uuid": f.start(uri.rsplit('/').next().unwrap()) }))
                }),
            )
            .route(
                "/api/models/delete/{name}",
                post(|State(f): State<Fake>, Path(name): Path<String>| async move {
                    let mut has = f.0.lock().unwrap();
                    has.models.remove(&name);
                    let job = Uuid::now_v7();
                    has.jobs.insert(job, (name, json!({ "processed": true })));
                    ok(json!({ "jobID": job }))
                }),
            )
            .route(
                "/models/jobs/{job}",
                get(|State(f): State<Fake>, Path(job): Path<Uuid>| async move {
                    match f.0.lock().unwrap().jobs.get(&job) {
                        Some((_, p)) => ok(p.clone()),
                        None => (StatusCode::NOT_FOUND, Json(json!({}))),
                    }
                }),
            )
            .route(
                "/api/operations/{job}/cancel",
                post(|State(f): State<Fake>, Path(job): Path<Uuid>| async move {
                    f.0.lock().unwrap().jobs.remove(&job);
                    ok(json!({}))
                }),
            )
            .route(
                "/api/models/edit/{name}",
                // JSON is YAML too.
                get(|State(f): State<Fake>| async move {
                    ok(json!({ "config": f.0.lock().unwrap().config.to_string() }))
                }),
            )
            .route(
                "/api/models/config-json/{name}",
                axum::routing::patch(|State(f): State<Fake>, Json(b): Json<Value>| async move {
                    let mut has = f.0.lock().unwrap();
                    for (k, v) in b.as_object().unwrap() {
                        has.config[k] = v.clone();
                    }
                    ok(json!({}))
                }),
            )
            .route("/backend/shutdown", post(|| async { ok(json!({})) }))
            .route(
                "/api/settings",
                get(|State(f): State<Fake>| async move { ok(f.0.lock().unwrap().settings.clone()) }).post(
                    |State(f): State<Fake>, Json(b): Json<Value>| async move {
                        f.0.lock().unwrap().settings = b;
                        ok(json!({}))
                    },
                ),
            )
            .layer(axum::middleware::from_fn(
                |req: axum::extract::Request, next: axum::middleware::Next| async move {
                    let sent = req.headers().get(header::AUTHORIZATION).cloned();
                    if sent.is_none_or(|v| v != format!("Bearer {TOKEN}")) {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    Ok(next.run(req).await)
                },
            ))
            .with_state(self.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("http://{addr}")
    }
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

    async fn get(&self, uri: &str) -> Value {
        let (s, v) = self.send("GET", uri, Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{uri}: {v}");
        v
    }

    async fn view(&self) -> Value {
        self.get("/admin/local-models").await
    }

    async fn install(&self, id: &str) -> (StatusCode, Value) {
        self.send("POST", "/admin/local-models/models", json!({ "id": id }))
            .await
    }

    /// The provider "This server", as this person sees it.
    async fn provider(&self) -> Option<Value> {
        let all = self.get("/providers").await;
        all.as_array()
            .unwrap()
            .iter()
            .find(|p| p["kind"] == "local_models")
            .cloned()
    }
}

struct Lab {
    db: Db,
    ada: Person,
    bob: Person,
    fake: Fake,
    /// The worker's side.
    models: Option<LocalModels>,
}

/// An instance with an administrator, Ada, and a member, Bob; `url` is where its models are.
async fn instance(url: Option<String>, fake: Fake) -> Lab {
    let db = fresh_db().await;
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_FEATURE_LOCAL_MODELS" => Some("on".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_LOCAL_MODELS_URL" => url.clone(),
        "BRAGNAN_LOCAL_MODELS_TOKEN" => Some(TOKEN.into()),
        "BRAGNAN_LOCAL_MODELS_MEMORY" => Some("8g".into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let models = LocalModels::from_config(&cfg, envelope.clone());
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
        fake,
        models,
    }
}

async fn lab() -> Lab {
    let fake = Fake::new();
    instance(Some(fake.serve().await), fake).await
}

impl Lab {
    /// Installs a model to the end.
    async fn have(&self, id: &str) {
        let (s, v) = self.ada.install(id).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{v}");
        self.fake.finish(None);
        let v = self.ada.view().await;
        assert_eq!(v["status"]["installing"], json!([]), "{v}");
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(self.db.system()).await.unwrap()
    }
}

#[tokio::test]
async fn nothing_is_offered_until_the_part_is_installed() {
    let lab = instance(None, Fake::new()).await;
    let v = lab.ada.view().await;
    assert_eq!(v["installed"], false);
    assert_eq!(v["status"], Value::Null);
    assert!(v["catalog"].as_u64().unwrap() > 1000);
    let (s, _) = lab.ada.install(CHAT).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert!(lab.ada.provider().await.is_none());
    let health = lab.ada.get("/health").await;
    let checks = health["checks"].as_array().unwrap();
    let ours = checks.iter().find(|c| c["id"] == "local_models").unwrap();
    assert_eq!(ours["status"], "off");
}

#[tokio::test]
async fn only_administrators_look_and_act() {
    let lab = lab().await;
    for (method, uri, body) in [
        ("GET", "/admin/local-models", Value::Null),
        ("GET", "/admin/local-models/catalog", Value::Null),
        ("POST", "/admin/local-models/models", json!({ "id": CHAT })),
        ("DELETE", "/admin/local-models/models/x", Value::Null),
        ("GET", "/admin/local-models/models/x/settings", Value::Null),
        ("PUT", "/admin/local-models/models/x/settings", json!({})),
        ("DELETE", "/admin/local-models/installs/x", Value::Null),
        (
            "PUT",
            "/admin/local-models/settings",
            json!({ "loaded": 1, "idle_minutes": 5, "memory_percent": 80 }),
        ),
    ] {
        let (s, _) = lab.bob.send(method, uri, body).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    assert!(lab.fake.downloading().is_empty());
}

#[tokio::test]
async fn a_model_is_installed_then_everybody_has_it() {
    let lab = lab().await;
    let v = lab.ada.view().await;
    assert_eq!(v["installed"], true);
    // The limit of its container, not the memory of the machine.
    assert_eq!(v["status"]["machine"]["memory_mb"], 8 * 1024);
    assert!(
        lab.ada.provider().await.is_none(),
        "there is no provider without a model"
    );

    // Two clicks make one download.
    let (a, b) = tokio::join!(lab.ada.install(CHAT), lab.ada.install(CHAT));
    assert_eq!((a.0, b.0), (StatusCode::ACCEPTED, StatusCode::ACCEPTED));
    assert_eq!(lab.fake.downloading(), [CHAT]);
    // The next one waits for its turn.
    let (s, v) = lab.ada.install(DRAWS).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let installing = v["status"]["installing"].as_array().unwrap();
    let states: Vec<(&str, &str)> = installing
        .iter()
        .map(|i| (i["name"].as_str().unwrap(), i["state"].as_str().unwrap()))
        .collect();
    assert_eq!(states, [(CHAT, "downloading"), (DRAWS, "waiting")]);
    assert_eq!(installing[0]["percent"], 25);
    assert_eq!(
        (
            installing[0]["received"].as_u64(),
            installing[0]["total"].as_u64()
        ),
        (Some(10), Some(40))
    );

    // Looking moves things along, as the worker does.
    lab.fake.finish(None);
    let v = lab.ada.view().await;
    assert_eq!(v["status"]["installed"][0]["name"], CHAT);
    assert_eq!(v["status"]["installed"][0]["context"], 8192);
    assert_eq!(
        lab.fake.0.lock().unwrap().config["context_size"],
        Value::Null,
        "the service fits the context to the machine"
    );
    assert_eq!(lab.fake.downloading(), [DRAWS]);
    lab.fake.finish(None);
    let models = lab.models.clone().unwrap();
    assert!(!models.advance(&lab.db).await.unwrap(), "nothing is left to do");

    // A member finds both, without where they run or their key.
    let p = lab.bob.provider().await.unwrap();
    assert_eq!(
        (p["built_in"].as_bool(), p["shared"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(p["editable"], false);
    assert_eq!((&p["base_url"], &p["has_key"]), (&Value::Null, &json!(false)));
    assert_eq!(p["default_model"], CHAT);
    let uses: BTreeMap<&str, &Value> = p["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["id"].as_str().unwrap(), &m["uses"]))
        .collect();
    assert_eq!(uses[CHAT], &json!(["chat"]));
    assert_eq!(uses[DRAWS], &json!(["image"]));
    assert!(!p.to_string().contains(TOKEN));
    // One provider, whatever the times it is brought in line.
    models.sync(&lab.db).await.unwrap();
    assert_eq!(
        lab.count("SELECT count(*) FROM model_providers WHERE kind = 'local_models'")
            .await,
        1
    );
    // Asking for one that is here downloads nothing.
    assert_eq!(lab.ada.install(CHAT).await.0, StatusCode::ACCEPTED);
    assert!(lab.fake.downloading().is_empty());
    assert_eq!(
        lab.count("SELECT count(*) FROM audit_log WHERE action = 'local_models.install'")
            .await,
        2
    );
}

#[tokio::test]
async fn what_this_server_cannot_run_is_refused_with_the_reason() {
    let lab = lab().await;
    // The catalog says it before anybody asks.
    let page = lab
        .ada
        .get("/admin/local-models/catalog?use=chat&sort=largest&limit=1")
        .await;
    let large = &page["models"][0];
    assert_eq!(large["assessment"]["rating"], "cannot_run");
    let (s, v) = lab.ada.install(large["id"].as_str().unwrap()).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["field"], "model", "{v}");
    assert_eq!(v["fields"][0]["code"], "memory_low", "{v}");

    let fits = lab
        .ada
        .get("/admin/local-models/catalog?fits=true&limit=100")
        .await;
    assert!(fits["total"].as_u64().unwrap() < 1930);
    for m in fits["models"].as_array().unwrap() {
        assert_ne!(m["assessment"]["rating"], "cannot_run", "{}", m["id"]);
    }

    lab.fake.0.lock().unwrap().disk = GB;
    let (s, v) = lab.ada.install(CHAT).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["code"], "disk_low", "{v}");
    let (s, _) = lab.ada.install("no-such-model").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(lab.fake.downloading().is_empty());
}

#[tokio::test]
async fn a_download_survives_a_restart_and_can_fail_or_be_stopped() {
    let lab = lab().await;
    let models = lab.models.clone().unwrap();
    lab.ada.install(CHAT).await;
    lab.ada.install(DRAWS).await;
    // The service forgot it: the worker starts it again by itself.
    lab.fake.restart();
    assert!(lab.fake.downloading().is_empty());
    assert!(models.advance(&lab.db).await.unwrap());
    assert_eq!(lab.fake.downloading(), [CHAT]);

    lab.fake.finish(Some("the file is not the one expected"));
    let v = lab.ada.view().await;
    let first = &v["status"]["installing"][0];
    assert_eq!(
        (&first["name"], &first["state"], &first["error"]),
        (
            &json!(CHAT),
            &json!("failed"),
            &json!("the file is not the one expected")
        )
    );
    // The failure does not hold up the next one, which is stopped here.
    assert_eq!(lab.fake.downloading(), [DRAWS]);
    let (s, v) = lab
        .ada
        .send(
            "DELETE",
            &format!("/admin/local-models/installs/{DRAWS}"),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"]["installing"].as_array().unwrap().len(), 1);
    assert!(lab.fake.downloading().is_empty());

    // Asked for again, it starts again.
    let (_, v) = lab.ada.install(CHAT).await;
    assert_eq!(v["status"]["installing"][0]["state"], "downloading");
    assert_eq!(v["status"]["installing"][0]["error"], Value::Null);
    lab.fake.finish(None);
    let v = lab.ada.view().await;
    assert_eq!(v["status"]["installed"][0]["name"], CHAT);
}

#[tokio::test]
async fn a_model_is_added_by_its_address() {
    let lab = lab().await;
    let add = |address: &'static str| {
        let ada = lab.ada.clone();
        async move {
            ada.send(
                "POST",
                "/admin/local-models/models",
                json!({ "address": address }),
            )
            .await
        }
    };
    for bad in [
        "https://evil.example/a/b",
        "http://169.254.169.254/x",
        "nothing",
        "",
    ] {
        let (s, v) = add(bad).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(v["fields"][0]["field"], "address");
    }
    let (s, v) = add("https://huggingface.co/someone/Some-Model-GGUF").await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    let one = &v["status"]["installing"][0];
    assert_eq!(one["name"], "Some-Model-GGUF");
    assert_eq!(one["address"], "huggingface://someone/Some-Model-GGUF");
    lab.fake.finish(None);
    lab.ada.view().await;
    assert_eq!(
        lab.bob.provider().await.unwrap()["default_model"],
        "Some-Model-GGUF"
    );
    // Both or neither is nothing to do.
    let (s, _) = lab
        .ada
        .send("POST", "/admin/local-models/models", json!({}))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_model_in_use_is_not_removed_by_surprise() {
    let lab = lab().await;
    lab.have(CHAT).await;
    lab.have(DRAWS).await;
    let provider = lab.bob.provider().await.unwrap()["id"].clone();
    let route = json!({ "models": [{ "provider_id": provider, "model": CHAT }] });
    let (s, v) = lab
        .bob
        .send("PUT", "/models/profiles/local_private/routes", route)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let route = json!({ "models": [{ "provider_id": provider, "model": DRAWS }] });
    let (s, v) = lab.bob.send("PUT", "/models/uses/image/routes", route).await;
    assert_eq!(s, StatusCode::OK, "{v}");

    let path = format!("/admin/local-models/models/{CHAT}");
    let (s, v) = lab.ada.send("DELETE", &path, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["removed"], false);
    assert_eq!(v["used"]["profiles"], 1);
    assert!(lab.fake.0.lock().unwrap().models.contains_key(CHAT));

    let (_, v) = lab
        .ada
        .send("DELETE", &format!("{path}?force=true"), Value::Null)
        .await;
    assert_eq!((&v["removed"], &v["used"]), (&json!(true), &Value::Null));
    assert_eq!(lab.count("SELECT count(*) FROM model_routes").await, 0);
    assert_eq!(
        lab.count("SELECT count(*) FROM media_routes").await,
        1,
        "the other one stays"
    );
    // What is left only draws: it answers nobody's messages.
    let p = lab.bob.provider().await.unwrap();
    assert_eq!(p["default_model"], Value::Null);
    let thinks = "SELECT count(*) FROM model_providers WHERE kind = 'local_models' AND thinks";
    assert_eq!(lab.count(thinks).await, 0);
}

#[tokio::test]
async fn the_model_memory_search_reads_with_always_stays() {
    let lab = lab().await;
    lab.have(READS).await;
    sqlx::query(
        "INSERT INTO instance_settings (id, embedding_mode, embedding_provider_id, embedding_model)
         SELECT true, 'provider', id, $1 FROM model_providers WHERE kind = 'local_models'
         ON CONFLICT (id) DO UPDATE SET embedding_mode = 'provider', embedding_model = excluded.embedding_model,
                embedding_provider_id = excluded.embedding_provider_id",
    )
    .bind(READS)
    .execute(lab.db.system())
    .await
    .unwrap();
    let path = format!("/admin/local-models/models/{READS}?force=true");
    let (s, v) = lab.ada.send("DELETE", &path, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (&v["removed"], &v["used"]["memory_search"]),
        (&json!(false), &json!(true))
    );
    assert!(lab.fake.0.lock().unwrap().models.contains_key(READS));
}

#[tokio::test]
async fn its_settings_are_bounded_and_kept() {
    let lab = lab().await;
    lab.have(CHAT).await;
    let path = format!("/admin/local-models/models/{CHAT}/settings");
    let v = lab.ada.get(&path).await;
    assert_eq!((&v["context"], &v["parallel"]), (&Value::Null, &Value::Null));
    let (s, v) = lab.ada.send("PUT", &path, json!({ "context": 12 })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["fields"][0]["field"], "context", "{v}");
    let (s, v) = lab
        .ada
        .send("PUT", &path, json!({ "context": 4096, "parallel": 2 }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((&v["context"], &v["parallel"]), (&json!(4096), &json!(2)));
    assert_eq!(
        lab.fake.0.lock().unwrap().config["options"],
        json!(["use_jinja:true", "parallel:2"])
    );

    let put = |body: Value| async { lab.ada.send("PUT", "/admin/local-models/settings", body).await };
    let (s, _) = put(json!({ "loaded": 0, "idle_minutes": 5, "memory_percent": 80 })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let wanted = json!({ "loaded": 2, "idle_minutes": 5, "memory_percent": 80 });
    let (s, v) = put(wanted.clone()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"]["settings"], wanted);
}

#[tokio::test]
async fn choices_wait_for_the_part_to_come_back() {
    let lab = lab().await;
    lab.have(CHAT).await;
    let id = lab.ada.provider().await.unwrap()["id"].clone();
    // Nobody edits, shares otherwise or deletes what the server made of its models.
    let uri = format!("/providers/{}", id.as_str().unwrap());
    let (s, _) = lab.ada.send("DELETE", &uri, Value::Null).await;
    assert!(s.is_client_error(), "{s}");
    let (s, _) = lab
        .ada
        .send("PATCH", &uri, json!({ "base_url": "http://elsewhere.example" }))
        .await;
    assert!(s.is_client_error(), "{s}");

    // The part was uninstalled: its provider goes, with what people chose kept for its return.
    put_aside(&lab.db).await.unwrap();
    assert!(lab.ada.provider().await.is_none());
    lab.models.as_ref().unwrap().sync(&lab.db).await.unwrap();
    assert_eq!(lab.ada.provider().await.unwrap()["id"], id);
}
