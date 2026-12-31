// Sample text in other languages, on purpose. cspell:ignore Salut
//! Voice (VO-001): settings, speech through the instance's voice service (here a stand-in that
//! answers like it) and through a model provider, and the administrator's model actions.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Path, Query},
    http::HeaderMap,
    routing::{delete, get, post},
};
use bragnan_agent::wake;
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "a-long-and-unique-passphrase";
const TOKEN: &str = "voice-test-token-that-is-long-enough-1234";

/// What the stand-in heard: (path, model or voice, language, size).
type Heard = Arc<Mutex<Vec<(String, String, Option<String>, usize)>>>;

fn models() -> Value {
    let m = |id: &str, kind: &str, lang: &str, gender: Option<&str>, installed: bool| {
        json!({ "id": id, "kind": kind, "name": id, "languages": [lang], "gender": gender, "license": "CC0",
                "source": "https://example.org", "size": 1000, "installed": installed, "receiving": null,
                "assessment": { "rating": "suited", "reasons": [] } })
    };
    json!([
        m("whisper-tiny", "stt", "multi", None, true),
        m("whisper-base", "stt", "multi", None, true),
        m("whisper-small", "stt", "multi", None, false),
        m("piper-fr_FR-gilles-low", "tts", "fr", Some("male"), true),
        m("piper-fr_FR-siwis-medium", "tts", "fr", Some("female"), true),
    ])
}

fn authorized(h: &HeaderMap) -> bool {
    h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {TOKEN}"))
}

/// A stand-in for the voice service, on the loopback.
async fn voice_service(heard: Heard) -> String {
    let (h1, h2, h3) = (heard.clone(), heard.clone(), heard);
    let app = Router::new()
        .route(
            "/v1/status",
            get(|h: HeaderMap| async move {
                assert!(authorized(&h));
                Json(json!({ "hardware": { "arch": "x64", "cores": 4, "memory_mb": 8000, "disk_free_mb": 5000, "gpu": false },
                             "models": models(), "loaded": null, "busy": 0 }))
            }),
        )
        .route(
            "/v1/transcribe",
            post(
                move |h: HeaderMap, Query(q): Query<std::collections::HashMap<String, String>>, body: Bytes| async move {
                    assert!(authorized(&h));
                    h1.lock().unwrap().push((
                        "transcribe".into(),
                        q["model"].clone(),
                        q.get("language").cloned(),
                        body.len(),
                    ));
                    Json(json!({ "text": "bonjour" }))
                },
            ),
        )
        .route(
            "/v1/speak",
            post(move |h: HeaderMap, Json(b): Json<Value>| async move {
                assert!(authorized(&h));
                h2.lock().unwrap().push((
                    "speak".into(),
                    b["voice"].as_str().unwrap_or_default().into(),
                    b["rate"].as_f64().map(|r| r.to_string()),
                    b["text"].as_str().unwrap_or_default().len(),
                ));
                ([(header::CONTENT_TYPE, "audio/wav")], b"RIFF----WAVE".to_vec())
            }),
        )
        .route(
            "/v1/models/{id}",
            delete(move |Path(id): Path<String>| async move {
                h3.lock().unwrap().push(("delete".into(), id, None, 0));
                StatusCode::NO_CONTENT
            }),
        )
        .route(
            "/v1/models/{id}/benchmark",
            post(|| async { Json(json!({ "seconds": 0.6, "audio_seconds": 5.0, "factor": 0.12 })) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Bytes) {
    let res = app.clone().oneshot(req).await.expect("response");
    let (parts, body) = res.into_parts();
    (
        parts.status,
        parts.headers,
        body.collect().await.expect("body").to_bytes(),
    )
}

async fn json_call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let (s, _, b) = call(app, req).await;
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

struct Instance {
    app: Router,
    db: bragnan_db::Db,
    session: String,
    csrf: String,
}

impl Instance {
    fn req(&self, method: &str, uri: &str, content_type: &str, body: Body) -> Request<Body> {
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

    fn web(&self, method: &str, uri: &str, body: Value) -> Request<Body> {
        let body = if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        };
        self.req(method, uri, "application/json", body)
    }

    fn audio(&self, uri: &str, mime: &str) -> Request<Body> {
        self.req("POST", uri, mime, Body::from(vec![1u8, 2, 3]))
    }
}

async fn instance(voice: Option<String>) -> Instance {
    instance_with(voice, "on", "on").await
}

async fn instance_with(voice: Option<String>, wake: &'static str, interpreter: &'static str) -> Instance {
    instance_told(
        voice,
        &[
            ("BRAGNAN_WAKE_PHRASE", wake),
            ("BRAGNAN_FEATURE_INTERPRETER", interpreter),
        ],
    )
    .await
}

/// The API over a database, set up with these variables.
fn api(db: &bragnan_db::Db, voice: Option<&str>, told: &[(&str, &str)]) -> Router {
    let storage = std::env::temp_dir().join(format!("bragnan-voice-{}", Uuid::now_v7()));
    let mut vars: std::collections::HashMap<String, String> = [
        ("BRAGNAN_MODE", "test"),
        ("BRAGNAN_PUBLIC_URL", "http://localhost:3000"),
        ("DATABASE_URL", "postgres://unused"),
        ("BRAGNAN_STORAGE_DIR", &storage.to_string_lossy()),
    ]
    .iter()
    .chain(told)
    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
    .collect();
    if let Some(url) = voice {
        vars.insert("BRAGNAN_VOICE_URL".into(), url.into());
        vars.insert("BRAGNAN_VOICE_TOKEN".into(), TOKEN.into());
    }
    let cfg = Config::from_lookup(move |k| vars.get(k).cloned()).expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    router(AppState::new(cfg, db.clone(), envelope))
}

async fn instance_told(voice: Option<String>, told: &[(&str, &str)]) -> Instance {
    let db = fresh_db().await;
    let app = api(&db, voice.as_deref(), told);
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/setup/bootstrap")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                            "display_name": "Ada", "locale": "en", "timezone": "UTC" })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let h = res.headers().clone();
    Instance {
        app,
        db,
        session: cookie(&h, "bragnan_session").unwrap(),
        csrf: cookie(&h, "bragnan_csrf").unwrap(),
    }
}

#[tokio::test]
async fn speech_goes_where_each_person_chose() {
    let heard: Heard = Arc::default();
    let i = instance(Some(voice_service(heard.clone()).await)).await;

    // The browser's own speech by default: nothing to do on the server.
    let (s, v) = json_call(&i.app, i.web("GET", "/api/v1/voice/settings", Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (
            v["mode"].as_str(),
            v["local_available"].as_bool(),
            v["rate"].as_f64()
        ),
        (Some("system"), Some(true), Some(1.0))
    );
    let (s, _) = json_call(&i.app, i.audio("/api/v1/voice/transcribe", "audio/webm")).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // What the browser does with what they say is read once, and changes nothing they chose.
    assert_eq!(v["system_told"], false);
    for _ in 0..2 {
        let (s, v) = json_call(&i.app, i.web("POST", "/api/v1/voice/system-told", Value::Null)).await;
        assert_eq!((s, &v["system_told"]), (StatusCode::OK, &Value::Bool(true)));
        assert_eq!(
            (v["mode"].as_str(), v["rate"].as_f64()),
            (Some("system"), Some(1.0))
        );
    }

    for bad in [
        json!({ "mode": "system", "rate": 3.0, "speak_replies": false, "conversation": false }),
        json!({ "mode": "system", "rate": 1.0, "speak_replies": false, "conversation": true }),
        json!({ "mode": "provider", "rate": 1.0, "speak_replies": false, "conversation": false }),
    ] {
        let (s, _) = json_call(&i.app, i.web("PUT", "/api/v1/voice/settings", bad)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    }

    // The instance's voice: the best installed model, and a female voice of the language.
    let (s, v) = json_call(
        &i.app,
        i.web(
            "PUT",
            "/api/v1/voice/settings",
            json!({ "mode": "local", "rate": 1.25, "speak_replies": true, "conversation": true }),
        ),
    )
    .await;
    assert_eq!((s, v["mode"].as_str()), (StatusCode::OK, Some("local")));
    assert_eq!(v["system_told"], true, "kept when the settings change");
    let (s, v) = json_call(
        &i.app,
        i.audio("/api/v1/voice/transcribe?language=fr", "audio/webm;codecs=opus"),
    )
    .await;
    assert_eq!((s, v["text"].as_str()), (StatusCode::OK, Some("bonjour")));
    let (s, _) = json_call(&i.app, i.audio("/api/v1/voice/transcribe", "text/plain")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, h, b) = call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/voice/speak",
            json!({ "text": "Bonjour", "language": "fr" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "audio/wav");
    assert!(h[header::CACHE_CONTROL].to_str().unwrap().starts_with("no-store"));
    assert_eq!(&b[..], b"RIFF----WAVE");
    // A chosen voice that is installed wins.
    let (s, _) = json_call(
        &i.app,
        i.web(
            "PUT",
            "/api/v1/voice/settings",
            json!({ "mode": "local", "voice": "piper-fr_FR-gilles-low", "stt_model": "whisper-tiny", "rate": 1.0,
                    "speak_replies": false, "conversation": false }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let _ = call(&i.app, i.audio("/api/v1/voice/transcribe", "audio/ogg")).await;
    let _ = call(
        &i.app,
        i.web("POST", "/api/v1/voice/speak", json!({ "text": "Salut" })),
    )
    .await;
    assert_eq!(
        heard.lock().unwrap().clone(),
        [
            (
                "transcribe".to_owned(),
                "whisper-base".to_owned(),
                Some("fr".to_owned()),
                3
            ),
            (
                "speak".into(),
                "piper-fr_FR-siwis-medium".into(),
                Some("1.25".into()),
                7
            ),
            ("transcribe".into(), "whisper-tiny".into(), None, 3),
            (
                "speak".into(),
                "piper-fr_FR-gilles-low".into(),
                Some("1".into()),
                5
            ),
        ]
    );

    // A model provider, chosen on purpose.
    let (s, p) = json_call(
        &i.app,
        i.web("POST", "/api/v1/providers", json!({ "kind": "fake" })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let (s, _) = json_call(
        &i.app,
        i.web(
            "PUT",
            "/api/v1/voice/settings",
            json!({ "mode": "provider", "provider_id": p["id"], "rate": 1.0, "speak_replies": true, "conversation": false }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = json_call(&i.app, i.audio("/api/v1/voice/transcribe", "audio/webm")).await;
    assert_eq!(
        (s, v["text"].as_str()),
        (
            StatusCode::OK,
            Some("Offline test transcript: 3 bytes of audio/webm received.")
        )
    );
    let (s, h, _) = call(
        &i.app,
        i.web("POST", "/api/v1/voice/speak", json!({ "text": "Hello" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(h[header::CONTENT_TYPE].to_str().unwrap().starts_with("audio/"));
    let (s, _) = json_call(
        &i.app,
        i.web("POST", "/api/v1/voice/speak", json!({ "text": "  " })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

/// What an administrator chose writes down what people say (ADR-0287), until one of them chooses otherwise.
#[tokio::test]
async fn what_writes_speech_down_is_chosen_for_everyone() {
    let heard: Heard = Arc::default();
    let service = voice_service(heard.clone()).await;
    let mut i = instance_told(Some(service.clone()), &[("BRAGNAN_DICTATION", "server")]).await;
    let settings = "/api/v1/voice/settings";
    let (_, v) = json_call(&i.app, i.web("GET", settings, Value::Null)).await;
    assert_eq!(
        (
            &v["as_instance"],
            &v["mode"],
            &v["everyone"]["mode"],
            &v["speak_mode"]
        ),
        (&json!(true), &json!("local"), &json!("local"), &json!("system"))
    );
    let (s, v) = json_call(&i.app, i.audio("/api/v1/voice/transcribe", "audio/webm")).await;
    assert_eq!((s, &v["text"]), (StatusCode::OK, &json!("bonjour")));
    // The words so far, while the person still speaks.
    let (s, _) = json_call(
        &i.app,
        i.audio("/api/v1/voice/transcribe?preview=true", "audio/webm"),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(heard.lock().unwrap().len(), 2);
    // Listening and reading aloud are two choices.
    let hello = json!({ "text": "Bonjour", "language": "fr" });
    let (s, _, _) = call(&i.app, i.web("POST", "/api/v1/voice/speak", hello.clone())).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let aloud = json!({ "as_instance": true, "mode": "system", "speak_mode": "local", "rate": 1.0,
                        "speak_replies": true, "conversation": false });
    let (s, v) = json_call(&i.app, i.web("PUT", settings, aloud)).await;
    assert_eq!(
        (s, &v["mode"], &v["speak_mode"]),
        (StatusCode::OK, &json!("local"), &json!("local"))
    );
    let (s, _, _) = call(&i.app, i.web("POST", "/api/v1/voice/speak", hello)).await;
    assert_eq!(s, StatusCode::OK);

    // One person prefers their own device, and leaves it to the administrators again.
    let mine = |as_instance: bool| {
        json!({ "as_instance": as_instance, "mode": "system", "speak_mode": "system", "rate": 1.0,
                "speak_replies": false, "conversation": false })
    };
    for (as_instance, status) in [(false, StatusCode::CONFLICT), (true, StatusCode::OK)] {
        let (s, _) = json_call(&i.app, i.web("PUT", settings, mine(as_instance))).await;
        assert_eq!(s, StatusCode::OK);
        let (s, _) = json_call(&i.app, i.audio("/api/v1/voice/transcribe", "audio/webm")).await;
        assert_eq!(s, status, "{as_instance}");
    }

    // A provider shared with everyone: nobody needs a key of their own.
    let (_, p) = json_call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/providers",
            json!({ "kind": "fake", "shared": true }),
        ),
    )
    .await;
    let id = p["id"].as_str().unwrap().to_owned();
    let told = [
        ("BRAGNAN_DICTATION", "provider"),
        ("BRAGNAN_DICTATION_PROVIDER", id.as_str()),
    ];
    i.app = api(&i.db, Some(&service), &told);
    let (_, v) = json_call(&i.app, i.web("GET", settings, Value::Null)).await;
    assert_eq!(
        (&v["everyone"]["mode"], &v["everyone"]["provider_id"], &v["mode"]),
        (&json!("provider"), &p["id"], &json!("provider"))
    );
    let (s, v) = json_call(
        &i.app,
        i.audio("/api/v1/voice/transcribe?seconds=12", "audio/webm"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["text"].as_str().unwrap().starts_with("Offline test transcript"));
    // The words so far would be paid each time: only this server gives them.
    let (s, v) = json_call(
        &i.app,
        i.audio("/api/v1/voice/transcribe?preview=true", "audio/webm"),
    )
    .await;
    assert_eq!(
        (s, &v["fields"][0]["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("not_allowed")),
        "{v}"
    );
    // Turned off, it leaves people with their own device rather than with an error.
    sqlx::query("UPDATE model_providers SET enabled = false")
        .execute(i.db.system())
        .await
        .unwrap();
    let (_, v) = json_call(&i.app, i.web("GET", settings, Value::Null)).await;
    assert_eq!(
        (&v["everyone"]["mode"], &v["mode"]),
        (&json!("system"), &json!("system"))
    );
}

#[tokio::test]
async fn administrators_manage_the_instance_voice_models() {
    let heard: Heard = Arc::default();
    let i = instance(Some(voice_service(heard.clone()).await)).await;
    let (s, v) = json_call(&i.app, i.web("GET", "/api/v1/voice/local", Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (
            v["configured"].as_bool(),
            v["reachable"].as_bool(),
            v["can_manage"].as_bool()
        ),
        (Some(true), Some(true), Some(true))
    );
    assert_eq!(v["status"]["hardware"]["cores"].as_u64(), Some(4));
    assert_eq!(v["status"]["models"].as_array().map(Vec::len), Some(5));

    // The download runs in the background, once at a time per model.
    for _ in 0..2 {
        let (s, _, _) = call(
            &i.app,
            i.web("POST", "/api/v1/voice/local/models/whisper-small", Value::Null),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
    }
    let jobs: Vec<Value> = sqlx::query_scalar("SELECT payload FROM jobs WHERE kind = 'voice.install'")
        .fetch_all(i.db.system())
        .await
        .unwrap();
    assert_eq!(jobs, [json!({ "model": "whisper-small" })]);
    let (_, v) = json_call(&i.app, i.web("GET", "/api/v1/voice/local", Value::Null)).await;
    assert_eq!(v["installing"], json!(["whisper-small"]));
    // A failed download says why.
    sqlx::query("UPDATE jobs SET status = 'dead', last_error = 'permanent: The file does not match its checksum.' WHERE kind = 'voice.install'")
        .execute(i.db.system())
        .await
        .unwrap();
    let (_, v) = json_call(&i.app, i.web("GET", "/api/v1/voice/local", Value::Null)).await;
    assert_eq!(
        (v["installing"].clone(), v["failed"].clone()),
        (
            json!([]),
            json!([{ "model": "whisper-small", "error": "The file does not match its checksum." }])
        )
    );

    let (s, _, _) = call(
        &i.app,
        i.web("POST", "/api/v1/voice/local/models/not-a-model", Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = json_call(
        &i.app,
        i.web(
            "POST",
            "/api/v1/voice/local/models/whisper-tiny/benchmark",
            Value::Null,
        ),
    )
    .await;
    assert_eq!((s, v["factor"].as_f64()), (StatusCode::OK, Some(0.12)));
    let (s, _, _) = call(
        &i.app,
        i.web("DELETE", "/api/v1/voice/local/models/whisper-tiny", Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(
        heard
            .lock()
            .unwrap()
            .iter()
            .any(|h| h.0 == "delete" && h.1 == "whisper-tiny")
    );
    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'voice.%' ORDER BY id")
            .fetch_all(i.db.system())
            .await
            .unwrap();
    assert_eq!(actions, ["voice.model.install", "voice.model.removed"]);
}

#[tokio::test]
async fn without_a_voice_service_the_local_mode_is_refused() {
    let i = instance(None).await;
    let (_, v) = json_call(&i.app, i.web("GET", "/api/v1/voice/settings", Value::Null)).await;
    assert_eq!(v["local_available"].as_bool(), Some(false));
    let (s, v) = json_call(
        &i.app,
        i.web(
            "PUT",
            "/api/v1/voice/settings",
            json!({ "mode": "local", "rate": 1.0, "speak_replies": false, "conversation": false }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (_, v) = json_call(&i.app, i.web("GET", "/api/v1/voice/local", Value::Null)).await;
    assert_eq!(
        (v["configured"].as_bool(), v["status"].clone()),
        (Some(false), Value::Null)
    );
    let (s, _, _) = call(
        &i.app,
        i.web("POST", "/api/v1/voice/local/models/whisper-tiny", Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn the_phrase_that_wakes_bragnan_is_kept_for_the_devices_of_its_person() {
    let i = instance(None).await;
    let uri = "/api/v1/voice/wake";
    let (s, v) = json_call(&i.app, i.web("GET", uri, Value::Null)).await;
    assert_eq!(
        (s, v),
        (StatusCode::OK, json!({ "allowed": true, "phrase": null }))
    );

    let phrase = |phrase: &str, sounds: Value| json!({ "phrase": phrase, "sounds": sounds, "model": wake::MODEL, "sensitivity": "normal" });
    let heard = "OW1 K EY1 B R AE1 G N AH0 N";
    for (bad, field) in [
        (phrase("Hé", json!([heard])), "phrase"),
        (phrase("Ok Bragnan", json!([])), "sounds"),
        // Orders to the engine of the devices, not sounds.
        (phrase("Ok Bragnan", json!(["OW1 K EY1 B :9 #0"])), "sounds"),
        (
            json!({ "phrase": "Ok Bragnan", "sounds": [heard], "model": "another", "sensitivity": "normal" }),
            "model",
        ),
    ] {
        let (s, v) = json_call(&i.app, i.web("PUT", uri, bad)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert!(v.to_string().contains(field), "{v}");
    }

    let kept = json!({ "allowed": true, "phrase": { "phrase": "Ok Bragnan", "sounds": [heard],
                       "model": wake::MODEL, "sensitivity": "normal" } });
    let (s, v) = json_call(&i.app, i.web("PUT", uri, phrase(" Ok Bragnan ", json!([heard])))).await;
    assert_eq!((s, &v), (StatusCode::OK, &kept));
    let (_, v) = json_call(&i.app, i.web("GET", uri, Value::Null)).await;
    assert_eq!(v, kept);

    // Another model writes other sounds: a phrase learned with it is asked for again.
    let system = i.db.system();
    sqlx::query("UPDATE wake_phrases SET model = 'older'")
        .execute(system)
        .await
        .unwrap();
    let (_, v) = json_call(&i.app, i.web("GET", uri, Value::Null)).await;
    assert_eq!(v["phrase"], Value::Null);

    let (s, _) = json_call(&i.app, i.web("DELETE", uri, Value::Null)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM wake_phrases")
        .fetch_one(system)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn no_device_listens_where_an_administrator_said_no() {
    let i = instance_with(None, "off", "on").await;
    let uri = "/api/v1/voice/wake";
    let (_, v) = json_call(&i.app, i.web("GET", uri, Value::Null)).await;
    assert_eq!(v, json!({ "allowed": false, "phrase": null }));
    let asked = json!({ "phrase": "Ok Bragnan", "sounds": ["OW1 K EY1 B R AE1 G N AH0 N"], "model": wake::MODEL, "sensitivity": "normal" });
    let (s, _) = json_call(&i.app, i.web("PUT", uri, asked)).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn two_people_talk_each_in_their_language() {
    let heard: Heard = Arc::default();
    let i = instance(Some(voice_service(heard.clone()).await)).await;
    let uri = "/api/v1/voice/interpret";
    let say = |from: &str, to: &str, talk: Value| json!({ "text": "Bonjour", "from": from, "to": to, "conversation_id": talk });
    for (from, to, field, code) in [
        ("fr", "fr", "to", "same_language"),
        ("fr", "xx", "to", "invalid"),
        ("French", "en", "from", "invalid"),
    ] {
        let (s, v) = json_call(&i.app, i.web("POST", uri, say(from, to, Value::Null))).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert_eq!(
            (&v["fields"][0]["field"], &v["fields"][0]["code"]),
            (&json!(field), &json!(code))
        );
    }
    let (s, first) = json_call(&i.app, i.web("POST", uri, say("fr", "pl", Value::Null))).await;
    assert_eq!(s, StatusCode::CREATED, "{first}");
    let talk = first["run"]["conversation_id"].clone();
    let (s, then) = json_call(&i.app, i.web("POST", uri, say("pl", "fr", talk.clone()))).await;
    assert_eq!((s, &then["run"]["conversation_id"]), (StatusCode::CREATED, &talk));

    // Read by a voice of the language, or by none.
    let local = json!({ "mode": "local", "rate": 1.0, "speak_replies": false, "conversation": false });
    let (s, _) = json_call(&i.app, i.web("PUT", "/api/v1/voice/settings", local)).await;
    assert_eq!(s, StatusCode::OK);
    let read = |language: &str| json!({ "text": "Bonjour", "language": language, "only_language": true });
    let (s, _, _) = call(&i.app, i.web("POST", "/api/v1/voice/speak", read("fr-FR"))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = json_call(&i.app, i.web("POST", "/api/v1/voice/speak", read("pl-PL"))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "no_voice_speaks");
    assert_eq!(
        heard.lock().unwrap().len(),
        1,
        "nothing is read with the accent of another"
    );
}

#[tokio::test]
async fn nobody_interprets_where_an_administrator_said_no() {
    let i = instance_with(None, "on", "off").await;
    let asked = json!({ "text": "Bonjour", "from": "fr", "to": "en" });
    let (s, v) = json_call(&i.app, i.web("POST", "/api/v1/voice/interpret", asked)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["fields"][0]["code"], "feature_off");
}
