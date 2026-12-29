#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Creating images, videos, music and sounds, against a local server that answers as each service's
//! documentation says (test-only), and that checks what it is sent.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, Method, Uri},
    response::Response,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::config::Mode;
use bragnan_providers::media::{Created, Picture, Shape, Source, Wish};
use bragnan_providers::{
    ChatProvider, CreateRequest, ErrorKind, Progress, ProviderConfig, ProviderKind, Started, build,
};
use serde_json::{Value, json};
use zeroize::Zeroizing;

const KEY: &str = "test-key-0123456789";

/// What was asked: method, path with its query, headers, body.
type Asked = Arc<Mutex<Vec<(Method, String, HeaderMap, Vec<u8>)>>>;

struct Service {
    base: String,
    asked: Asked,
}

impl Service {
    /// A service that gives these answers, in order, whatever it is asked. `{base}` in an answer
    /// is its own address.
    async fn new(answers: Vec<(u16, &'static str, Vec<u8>)>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked: Asked = Arc::default();
        let own = base.clone();
        let answers = Arc::new(Mutex::new(answers.into_iter()));
        let app = Router::new()
            .fallback(
                |State((asked, answers)): State<(Asked, Arc<Mutex<std::vec::IntoIter<_>>>)>,
                 method: Method,
                 uri: Uri,
                 headers: HeaderMap,
                 body: Bytes| async move {
                    asked
                        .lock()
                        .unwrap()
                        .push((method, uri.to_string(), headers, body.to_vec()));
                    let next: Option<(u16, &'static str, Vec<u8>)> = answers.lock().unwrap().next();
                    let (status, mime, body) = next.expect("asked more than expected");
                    let body = match String::from_utf8(body) {
                        Ok(text) => text.replace("{base}", &own).into_bytes(),
                        Err(e) => e.into_bytes(),
                    };
                    Response::builder()
                        .status(status)
                        .header("content-type", mime)
                        .body(Body::from(body))
                        .unwrap()
                },
            )
            .with_state((asked.clone(), answers));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { base, asked }
    }

    async fn json(answers: Vec<Value>) -> Self {
        Self::new(
            answers
                .into_iter()
                .map(|v| (200, "application/json", v.to_string().into_bytes()))
                .collect(),
        )
        .await
    }

    fn provider(&self, kind: ProviderKind) -> Box<dyn ChatProvider> {
        build(
            ProviderConfig {
                kind,
                base_url: Some(format!("{}/v1", self.base)),
                api_key: Some(Zeroizing::new(KEY.into())),
                allow_private: true,
                token: None,
                mask: None,
                names_app: true,
                out: None,
            },
            Mode::Test,
        )
        .unwrap()
    }

    /// The path and the JSON body of the `i`-th request.
    fn asked(&self, i: usize) -> (String, Value) {
        let asked = self.asked.lock().unwrap();
        let (_, uri, _, body) = &asked[i];
        (uri.clone(), serde_json::from_slice(body).unwrap_or(Value::Null))
    }

    fn header(&self, i: usize, name: &str) -> Option<String> {
        let asked = self.asked.lock().unwrap();
        Some(asked[i].2.get(name)?.to_str().unwrap().to_owned())
    }
}

fn picture() -> Picture {
    Picture {
        mime: "image/png".into(),
        bytes: b"from".to_vec(),
    }
}

const PICTURE: &str = "data:image/png;base64,ZnJvbQ==";

fn image(model: &str, count: u8, shape: Option<Shape>, from: Vec<Picture>) -> CreateRequest {
    CreateRequest {
        model: model.into(),
        wish: Wish::Image {
            prompt: "a red boat".into(),
            count,
            shape,
            from,
            transparent: false,
        },
    }
}

fn video(model: &str, from: Option<Picture>) -> CreateRequest {
    CreateRequest {
        model: model.into(),
        wish: Wish::Video {
            prompt: "a red boat sails".into(),
            seconds: Some(8),
            shape: Some(Shape::Wide),
            from,
        },
    }
}

fn music(model: &str) -> CreateRequest {
    CreateRequest {
        model: model.into(),
        wish: Wish::Music {
            prompt: "a calm piano".into(),
            lyrics: None,
            seconds: Some(30),
            instrumental: true,
        },
    }
}

fn done(s: Started) -> Created {
    match s {
        Started::Done(c) => c,
        Started::Working(t) => panic!("still working: {t:?}"),
    }
}

fn working(s: Started) -> bragnan_providers::Task {
    match s {
        Started::Working(t) => t,
        Started::Done(c) => panic!("already done: {c:?}"),
    }
}

fn ready(p: Progress) -> Created {
    match p {
        Progress::Done(c) => c,
        Progress::Working(at) => panic!("still working: {at:?}"),
    }
}

fn bytes(c: &Created) -> Vec<&[u8]> {
    c.files
        .iter()
        .map(|f| match &f.source {
            Source::Bytes(b) => b.as_slice(),
            Source::Url { .. } => panic!("an address"),
        })
        .collect()
}

fn address(c: &Created) -> (String, bool) {
    match &c.files[0].source {
        Source::Url { url, with_key } => (url.clone(), *with_key),
        Source::Bytes(_) => panic!("bytes"),
    }
}

fn b64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

#[tokio::test]
async fn openai_draws_and_changes_images() {
    let answer = json!({
        "data": [{ "b64_json": b64(b"one") }, { "b64_json": b64(b"two") }],
        "usage": { "input_tokens": 50, "output_tokens": 4_000 }
    });
    let s = Service::json(vec![answer.clone(), answer]).await;
    let p = s.provider(ProviderKind::Openai);
    let made = done(
        p.create(image("gpt-image-2.6-flare", 2, Some(Shape::Wide), vec![]))
            .await
            .unwrap(),
    );
    assert_eq!(bytes(&made), [b"one", b"two"]);
    assert_eq!((made.usage.input_tokens, made.usage.output_tokens), (50, 4_000));
    let (path, body) = s.asked(0);
    assert_eq!(path, "/v1/images/generations");
    // Nothing else: the API refuses `response_format` for these models.
    assert_eq!(
        body,
        json!({ "model": "gpt-image-2.6-flare", "prompt": "a red boat", "n": 2, "size": "1536x864" })
    );
    assert_eq!(
        s.header(0, "authorization").as_deref(),
        Some("Bearer test-key-0123456789")
    );

    done(
        p.create(image("gpt-image-2.6-flare", 1, None, vec![picture()]))
            .await
            .unwrap(),
    );
    let (path, body) = s.asked(1);
    assert_eq!(path, "/v1/images/edits");
    assert_eq!(body["images"], json!([{ "image_url": PICTURE }]));
    assert_eq!(body["store"], json!(false));
}

#[tokio::test]
async fn a_server_of_ones_own_may_give_an_address_of_its_own() {
    let s = Service::new(vec![
        (
            200,
            "application/json",
            br#"{"data":[{"url":"{base}/generated/1.png"}]}"#.to_vec(),
        ),
        (200, "image/png", b"drawn".to_vec()),
    ])
    .await;
    let p = s.provider(ProviderKind::OpenaiCompatible);
    let made = done(p.create(image("flux", 1, None, vec![])).await.unwrap());
    let (url, with_key) = address(&made);
    assert!(!with_key);
    let got = p.open(&url, with_key).await.unwrap().bytes().await.unwrap();
    assert_eq!(&got[..], b"drawn");
    assert_eq!(s.header(1, "authorization"), None);
}

#[tokio::test]
async fn a_private_address_is_only_followed_on_the_service_itself() {
    let s = Service::json(vec![]).await;
    let other = Service::json(vec![]).await;
    let p = s.provider(ProviderKind::OpenaiCompatible);
    for url in [
        format!("{}/x", other.base),
        "https://169.254.169.254/latest".into(),
    ] {
        for with_key in [false, true] {
            assert_eq!(
                p.open(&url, with_key).await.unwrap_err().kind,
                ErrorKind::Blocked,
                "{url}"
            );
        }
    }
    assert!(other.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn gemini_draws_once_per_image_and_keeps_its_thoughts_out() {
    let answer = json!({ "candidates": [{ "content": { "parts": [
        { "text": "Here it is." },
        { "thought": true, "inlineData": { "mimeType": "image/png", "data": b64(b"draft") } },
        { "inlineData": { "mimeType": "image/jpeg", "data": b64(b"final") } },
    ] } }], "usageMetadata": { "promptTokenCount": 10, "candidatesTokenCount": 1_120 } });
    let s = Service::json(vec![answer.clone(), answer]).await;
    let p = s.provider(ProviderKind::Gemini);
    let req = image("gemini-nano-banana-3", 2, Some(Shape::Portrait), vec![picture()]);
    let made = done(p.create(req).await.unwrap());
    assert_eq!(bytes(&made), [b"final", b"final"]);
    assert_eq!(made.files[0].mime.as_deref(), Some("image/jpeg"));
    assert_eq!(made.usage.output_tokens, 2_240);
    let (path, body) = s.asked(0);
    assert_eq!(path, "/v1/models/gemini-nano-banana-3:generateContent");
    assert_eq!(
        body,
        json!({
            "contents": [{ "parts": [
                { "inlineData": { "mimeType": "image/png", "data": "ZnJvbQ==" } },
                { "text": "a red boat" },
            ] }],
            "generationConfig": {
                "responseModalities": ["TEXT", "IMAGE"], "imageConfig": { "aspectRatio": "2:3" },
            },
        })
    );
    assert_eq!(s.header(0, "x-goog-api-key").as_deref(), Some(KEY));
}

#[tokio::test]
async fn gemini_says_why_it_refused() {
    let s = Service::json(vec![
        json!({ "promptFeedback": { "blockReason": "PROHIBITED_CONTENT" } }),
    ])
    .await;
    let e = s
        .provider(ProviderKind::Gemini)
        .create(music("lyria-4"))
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadRequest);
    assert!(e.message.contains("PROHIBITED_CONTENT"), "{e}");
    let said = s.asked(0).1["contents"][0]["parts"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        said.contains("30 seconds") && said.contains("no vocals"),
        "{said}"
    );
}

#[tokio::test]
async fn gemini_videos_are_followed_until_they_are_ready() {
    let s = Service::json(vec![
        json!({ "id": "v1_abc", "status": "in_progress" }),
        json!({ "id": "v1_abc", "status": "in_progress" }),
        json!({ "status": "completed", "steps": [
            { "type": "thought", "content": [] },
            { "type": "model_output", "content": [
                { "type": "video", "mime_type": "video/mp4", "data": b64(b"film") },
            ] },
        ], "usage": { "total_output_tokens": 46_000 } }),
        json!({ "status": "failed", "errors": [{ "code": "x", "message": "out of quota" }] }),
    ])
    .await;
    let p = s.provider(ProviderKind::Gemini);
    let task = working(
        p.create(video("gemini-omni-1.2-flash", Some(picture())))
            .await
            .unwrap(),
    );
    let (path, body) = s.asked(0);
    assert_eq!(path, "/v1/interactions");
    assert_eq!(body["background"], json!(true));
    assert_eq!(
        body["response_format"],
        json!({ "type": "video", "aspect_ratio": "16:9", "duration": "8s" })
    );
    assert_eq!(body["input"][0]["type"], "image");
    assert_eq!(p.follow(&task).await.unwrap(), Progress::Working(None));
    assert_eq!(s.asked(1).0, "/v1/interactions/v1_abc");
    let made = ready(p.follow(&task).await.unwrap());
    assert_eq!(bytes(&made), [b"film"]);
    assert_eq!(made.usage.output_tokens, 46_000);
    assert!(
        p.follow(&task)
            .await
            .unwrap_err()
            .message
            .contains("out of quota")
    );
}

#[tokio::test]
async fn xai_says_what_it_cost() {
    let s = Service::json(vec![
        json!({ "data": [{ "b64_json": b64(b"drawn"), "mime_type": "image/jpeg" }],
                "usage": { "cost_in_usd_ticks": 400_000_000_i64 } }),
        json!({ "request_id": "r-1" }),
        json!({ "status": "pending", "progress": 40 }),
        json!({ "status": "done", "video": { "url": "https://vidgen.example/1.mp4" },
                "usage": { "cost_in_usd_ticks": 5_000_000_000_i64 } }),
        json!({ "status": "done", "video": { "url": "", "respect_moderation": false } }),
    ])
    .await;
    let p = s.provider(ProviderKind::Xai);
    let made = done(
        p.create(image("grok-imagine-image-2.0", 1, None, vec![picture()]))
            .await
            .unwrap(),
    );
    assert_eq!(made.usd_micros, Some(40_000));
    let (path, body) = s.asked(0);
    assert_eq!(path, "/v1/images/edits");
    assert_eq!(body["image"], json!({ "url": PICTURE, "type": "image_url" }));
    let task = working(p.create(video("grok-imagine-video-1.5", None)).await.unwrap());
    assert_eq!(
        s.asked(1).1,
        json!({ "model": "grok-imagine-video-1.5", "prompt": "a red boat sails", "duration": 8,
                "resolution": "720p", "aspect_ratio": "16:9" })
    );
    assert_eq!(p.follow(&task).await.unwrap(), Progress::Working(Some(40)));
    let made = ready(p.follow(&task).await.unwrap());
    assert_eq!(made.usd_micros, Some(500_000));
    assert_eq!(address(&made), ("https://vidgen.example/1.mp4".into(), false));
    assert_eq!(p.follow(&task).await.unwrap_err().kind, ErrorKind::BadRequest);
}

#[tokio::test]
async fn openrouter_makes_images_videos_and_music() {
    let heard = [
        json!({ "choices": [{ "delta": { "audio": { "data": b64(b"la ") } } }] }),
        json!({ "choices": [{ "delta": { "audio": { "data": b64(b"la la") } } }] }),
        json!({ "choices": [], "usage": { "cost": 0.04 } }),
    ]
    .map(|v| format!("data: {v}\n\n"))
    .concat();
    let json = |v: Value| (200, "application/json", v.to_string().into_bytes());
    let s = Service::new(vec![
        json(
            json!({ "data": [{ "b64_json": b64(b"drawn"), "media_type": "image/png" }],
                     "usage": { "completion_tokens": 4_175, "cost": 0.0401 } }),
        ),
        json(json!({ "id": "abc123", "status": "pending" })),
        json(json!({ "status": "completed", "usage": { "cost": 0.5 },
                     "unsigned_urls": ["{base}/v1/videos/abc123/content?index=0"] })),
        (200, "video/mp4", b"film".to_vec()),
        (200, "text/event-stream", heard.into_bytes()),
    ])
    .await;
    let p = s.provider(ProviderKind::Openrouter);
    let made = done(
        p.create(image("openai/gpt-image-2.6-flare", 1, None, vec![picture()]))
            .await
            .unwrap(),
    );
    assert_eq!(made.usd_micros, Some(40_100));
    let (path, body) = s.asked(0);
    assert_eq!(path, "/v1/images");
    assert_eq!(
        body,
        json!({ "model": "openai/gpt-image-2.6-flare", "prompt": "a red boat",
                "input_references": [{ "type": "image_url", "image_url": { "url": PICTURE } }] })
    );
    let task = working(p.create(video("alibaba/wan-3.0", Some(picture()))).await.unwrap());
    assert_eq!(s.asked(1).1["frame_images"][0]["frame_type"], "first_frame");
    let made = ready(p.follow(&task).await.unwrap());
    let (url, with_key) = address(&made);
    assert!(with_key);
    assert_eq!(
        &p.open(&url, with_key).await.unwrap().bytes().await.unwrap()[..],
        b"film"
    );
    assert_eq!(
        s.header(3, "authorization").as_deref(),
        Some("Bearer test-key-0123456789")
    );
    let made = done(p.create(music("google/lyria-4")).await.unwrap());
    assert_eq!(
        (bytes(&made), made.usd_micros),
        (vec![b"la la la".as_slice()], Some(40_000))
    );
}

#[tokio::test]
async fn what_a_service_does_not_make_is_refused_before_any_request() {
    let s = Service::json(vec![]).await;
    let refused = |kind, req| {
        let p = s.provider(kind);
        async move { p.create(req).await.unwrap_err().kind }
    };
    assert_eq!(
        refused(ProviderKind::Openai, video("sora", None)).await,
        ErrorKind::Unsupported
    );
    assert_eq!(
        refused(ProviderKind::Xai, music("m")).await,
        ErrorKind::Unsupported
    );
    assert_eq!(
        refused(ProviderKind::Groq, image("m", 1, None, vec![])).await,
        ErrorKind::Unsupported
    );
    assert_eq!(
        refused(ProviderKind::Gemini, image("../files", 1, None, vec![])).await,
        ErrorKind::BadRequest
    );
    assert!(s.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_key_never_comes_back_in_an_error() {
    let s = Service::new(vec![(401, "text/plain", format!("wrong key {KEY}").into_bytes())]).await;
    let e = s
        .provider(ProviderKind::Openrouter)
        .create(image("a/b", 1, None, vec![]))
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Auth);
    assert!(!e.message.contains(KEY), "{e}");
}

#[tokio::test]
async fn the_offline_provider_creates_everything() {
    let s = Service::json(vec![]).await;
    let p = s.provider(ProviderKind::Fake);
    let drawn = done(
        p.create(image("bragnan-offline-image", 2, None, vec![]))
            .await
            .unwrap(),
    );
    assert_eq!(drawn.files.len(), 2);
    assert!(bytes(&drawn)[0].starts_with(b"\x89PNG"));
    assert_ne!(bytes(&drawn)[0], bytes(&drawn)[1]);
    let task = working(p.create(video("bragnan-offline-video", None)).await.unwrap());
    assert_eq!(&bytes(&ready(p.follow(&task).await.unwrap()))[0][4..8], b"ftyp");
    assert!(bytes(&done(p.create(music("bragnan-offline-music")).await.unwrap()))[0].starts_with(b"RIFF"));
}

/// Asks until the task is done, whatever the waits.
async fn followed(p: &dyn ChatProvider, req: CreateRequest) -> Created {
    let task = working(p.create(req).await.unwrap());
    // What another process goes on from.
    let task: bragnan_providers::Task = serde_json::from_value(serde_json::to_value(&task).unwrap()).unwrap();
    loop {
        if let Progress::Done(made) = p.follow(&task).await.unwrap() {
            return made;
        }
    }
}

fn wish(model: &str, wish: Wish) -> CreateRequest {
    CreateRequest {
        model: model.into(),
        wish,
    }
}

fn sound(model: &str) -> CreateRequest {
    wish(
        model,
        Wish::Sound {
            prompt: "a door".into(),
            seconds: Some(3),
        },
    )
}

fn fal_model(id: &str, input: Value) -> Value {
    json!({ "models": [{ "endpoint_id": id, "openapi": {
        "components": { "schemas": { "Sent": input } },
        "paths": {
            "/x/requests/{request_id}": { "get": {} },
            "/x": { "post": { "requestBody": { "content": { "application/json": {
                "schema": { "$ref": "#/components/schemas/Sent" } } } } } },
        },
    } }] })
}

#[tokio::test]
async fn fal_fills_in_what_the_model_says_it_takes() {
    let words = json!({ "required": ["prompt"], "properties": { "prompt": { "type": "string" },
        "num_images": { "type": "integer", "maximum": 4 } } });
    let pictures = json!({ "required": ["prompt", "image_urls"], "properties": { "prompt": { "type": "string" },
        "image_urls": { "type": "array", "items": { "type": "string" } },
        "num_images": { "type": "integer", "maximum": 4 },
        "aspect_ratio": { "anyOf": [{ "type": "string", "enum": ["auto", "16:9", "1:1"] }, { "type": "null" }] } } });
    let s = Service::json(vec![
        fal_model("google/nano-banana-3", words),
        fal_model("google/nano-banana-3/edit", pictures),
        json!({ "cost_total": "0.08" }),
        json!({ "status": "IN_QUEUE", "request_id": "r1",
                "status_url": "{base}/requests/r1/status", "response_url": "{base}/requests/r1" }),
        json!({ "status": "IN_PROGRESS" }),
        json!({ "status": "COMPLETED" }),
        json!({ "images": [{ "url": "https://v3b.fal.media/a.png" }, { "url": "https://v3b.fal.media/b.png" }] }),
    ])
    .await;
    let p = s.provider(ProviderKind::Fal);
    let made = followed(
        p.as_ref(),
        image("google/nano-banana-3", 2, Some(Shape::Wide), vec![picture()]),
    )
    .await;
    assert_eq!((made.files.len(), made.usd_micros), (2, Some(80_000)));
    assert_eq!(
        s.asked(1).0,
        "/v1/models?endpoint_id=google/nano-banana-3/edit&expand=openapi-3.0"
    );
    // The price is asked without the picture.
    assert_eq!(
        s.asked(2).1,
        json!({ "items": [{ "endpoint_id": "google/nano-banana-3/edit",
            "input": { "prompt": "a red boat", "num_images": 2, "aspect_ratio": "16:9" } }] })
    );
    assert_eq!(
        s.asked(3),
        (
            "/v1/google/nano-banana-3/edit".into(),
            json!({ "prompt": "a red boat", "num_images": 2, "aspect_ratio": "16:9", "image_urls": [PICTURE] })
        )
    );
    assert_eq!(
        s.header(3, "authorization").as_deref(),
        Some("Key test-key-0123456789")
    );
}

#[tokio::test]
async fn fal_says_completed_when_it_failed_too() {
    let words = json!({ "properties": { "prompt": { "type": "string" } } });
    let s = Service::json(vec![
        fal_model("a/b", words),
        json!({}),
        json!({ "request_id": "r1", "status_url": "{base}/s", "response_url": "{base}/r" }),
        json!({ "status": "COMPLETED", "error": "the content was refused", "error_type": "bad_request" }),
    ])
    .await;
    let p = s.provider(ProviderKind::Fal);
    let task = working(p.create(image("a/b", 1, None, vec![])).await.unwrap());
    let e = p.follow(&task).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::BadRequest);
    assert!(e.message.contains("the content was refused"));
}

#[tokio::test]
async fn a_key_never_follows_a_task_to_another_server() {
    let s = Service::json(vec![]).await;
    let other = Service::json(vec![]).await;
    for (kind, more) in [
        (
            ProviderKind::Fal,
            json!({ "status": other.base, "response": other.base }),
        ),
        (
            ProviderKind::Fal,
            json!({ "status": "https://fal.run.example/s" }),
        ),
        (
            ProviderKind::Bfl,
            json!({ "url": "https://notbfl.ai/v1/get_result?id=1" }),
        ),
        (
            ProviderKind::Bfl,
            json!({ "url": "http://api.bfl.ai/v1/get_result?id=1" }),
        ),
    ] {
        let task = bragnan_providers::Task {
            model: "m".into(),
            id: "r1".into(),
            more,
        };
        let e = s.provider(kind).follow(&task).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Blocked, "{kind:?}");
    }
    assert!(other.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn replicate_runs_a_model_by_its_schema() {
    let about = json!({ "is_official": true, "latest_version": { "id": "v1", "openapi_schema": {
        "components": { "schemas": {
            "duration": { "type": "integer", "enum": [5, 10] },
            "Input": { "required": ["prompt"], "properties": { "prompt": { "type": "string" },
                "start_image": { "type": "string", "format": "uri" },
                "duration": { "allOf": [{ "$ref": "#/components/schemas/duration" }], "default": 5 } } },
        } } } } });
    let s = Service::json(vec![
        about,
        json!({ "id": "p1", "status": "starting" }),
        json!({ "id": "p1", "status": "processing" }),
        json!({ "id": "p1", "status": "succeeded", "output": "https://replicate.delivery/x/out.mp4" }),
    ])
    .await;
    let p = s.provider(ProviderKind::Replicate);
    let made = followed(p.as_ref(), video("kwaivgi/kling-v4.0", Some(picture()))).await;
    assert_eq!(
        address(&made),
        ("https://replicate.delivery/x/out.mp4".into(), true)
    );
    assert_eq!(
        s.asked(1),
        (
            "/v1/models/kwaivgi/kling-v4.0/predictions".into(),
            json!({ "input": { "prompt": "a red boat sails", "duration": 10, "start_image": PICTURE } })
        )
    );
    assert_eq!(s.asked(3).0, "/v1/predictions/p1");
}

#[tokio::test]
async fn black_forest_labs_makes_one_image_per_task() {
    let s = Service::json(vec![
        json!({ "id": "a", "polling_url": "{base}/v1/get_result?id=a", "cost": 3 }),
        json!({ "id": "a", "polling_url": "{base}/v1/get_result?id=a", "cost": 3 }),
        json!({ "status": "Ready", "result": { "sample": "https://delivery.bfl.ai/a.png" } }),
        json!({ "status": "Content Moderated" }),
    ])
    .await;
    let p = s.provider(ProviderKind::Bfl);
    let made = followed(
        p.as_ref(),
        image("flux-2-pro", 2, Some(Shape::Tall), vec![picture()]),
    )
    .await;
    // One was held back: the other is kept, and only it is paid.
    assert_eq!((made.files.len(), made.usd_micros), (1, Some(30_000)));
    assert_eq!(
        s.asked(0),
        (
            "/v1/v1/flux-2-pro".into(),
            json!({ "prompt": "a red boat", "input_image": "ZnJvbQ==", "width": 768, "height": 1344 })
        )
    );
    assert_eq!(s.header(0, "x-key").as_deref(), Some(KEY));
}

#[tokio::test]
async fn stability_gives_the_sound_itself_when_it_is_ready() {
    let json = "application/json";
    let s = Service::new(vec![
        (200, json, br#"{"id":"abc"}"#.to_vec()),
        (202, json, br#"{"id":"abc","status":"in-progress"}"#.to_vec()),
        (200, "audio/mpeg", b"sound".to_vec()),
        (200, "audio/mpeg", b"older".to_vec()),
    ])
    .await;
    let p = s.provider(ProviderKind::Stability);
    let made = followed(p.as_ref(), sound("stable-audio-3")).await;
    assert_eq!(bytes(&made), [b"sound"]);
    assert_eq!(s.asked(1).0, "/v1/v2beta/audio/results/abc");
    let sent = String::from_utf8_lossy(&s.asked.lock().unwrap()[0].3.clone()).into_owned();
    for part in ["name=\"prompt\"", "a door", "name=\"duration\"", "stable-audio-3"] {
        assert!(sent.contains(part), "{part}");
    }
    let made = done(p.create(sound("stable-audio-2.5")).await.unwrap());
    assert_eq!(bytes(&made), [b"older"]);
}

#[tokio::test]
async fn elevenlabs_lists_its_voices_page_after_page() {
    let s = Service::new(vec![
        (
            200,
            "application/json",
            br#"{"voices":[{"voice_id":"v1","name":"Alice","description":"Clear",
                 "labels":{"gender":"female","accent":"british"}}],"has_more":true,"next_page_token":"abc"}"#
                .to_vec(),
        ),
        (
            200,
            "application/json",
            br#"{"voices":[{"voice_id":"v2","name":"Bob"}],"has_more":false}"#.to_vec(),
        ),
    ])
    .await;
    let voices = s.provider(ProviderKind::Elevenlabs).voices().await.unwrap();
    let said: Vec<_> = voices
        .iter()
        .map(|v| (v.id.as_str(), v.name.as_str(), v.description.as_deref()))
        .collect();
    assert_eq!(
        said,
        [
            ("v1", "Alice", Some("female · british · Clear")),
            ("v2", "Bob", None)
        ]
    );
    assert!(s.asked(1).0.ends_with("&next_page_token=abc"), "{}", s.asked(1).0);
}

#[tokio::test]
async fn elevenlabs_sings_speaks_and_films() {
    let s = Service::new(vec![
        (200, "audio/mpeg", b"song".to_vec()),
        (
            200,
            "application/json",
            br#"{"voices":[{"voice_id":"21m00Tcm4TlvDq8ikWAM"}]}"#.to_vec(),
        ),
        (200, "audio/mpeg", b"words".to_vec()),
        (
            200,
            "application/json",
            br#"{"id":"g1","status":"pending"}"#.to_vec(),
        ),
        (
            200,
            "application/json",
            br#"{"id":"g1","status":"completed","content_url":"https://storage.example/g1.mp4"}"#.to_vec(),
        ),
    ])
    .await;
    let p = s.provider(ProviderKind::Elevenlabs);
    let made = done(p.create(music("music_v2_5")).await.unwrap());
    assert_eq!(bytes(&made), [b"song"]);
    assert_eq!(
        s.asked(0),
        (
            "/v1/v1/music?output_format=mp3_44100_128".into(),
            json!({ "prompt": "a calm piano", "music_length_ms": 30_000, "force_instrumental": true,
                    "model_id": "music_v2_5" })
        )
    );
    assert_eq!(s.header(0, "xi-api-key").as_deref(), Some(KEY));
    let said = wish(
        "eleven_v3",
        Wish::Speech {
            text: "hello".into(),
            voice: None,
        },
    );
    assert_eq!(bytes(&done(p.create(said).await.unwrap())), [b"words"]);
    assert_eq!(
        s.asked(2),
        (
            "/v1/v1/text-to-speech/21m00Tcm4TlvDq8ikWAM?output_format=mp3_44100_128".into(),
            json!({ "text": "hello", "model_id": "eleven_v3" })
        )
    );
    let elsewhere = wish(
        "eleven_v3",
        Wish::Speech {
            text: "hello".into(),
            voice: Some("../user".into()),
        },
    );
    assert_eq!(p.create(elsewhere).await.unwrap_err().kind, ErrorKind::BadRequest);
    followed(p.as_ref(), video("veo-3.1-generate-001", Some(picture()))).await;
    assert_eq!(
        s.asked(3).1["start_frame"],
        json!({ "type": "inline_base64", "content_base64": "ZnJvbQ==", "mime_type": "image/png" })
    );
    assert_eq!(s.asked(4).0, "/v1/v1/flows/video/g1");
}

#[tokio::test]
async fn runway_has_an_address_for_each_way_to_start() {
    let s = Service::json(vec![
        json!({ "id": "t1", "estimatedCost": { "credits": 40 } }),
        json!({ "status": "RUNNING", "progress": 0.5 }),
        json!({ "status": "SUCCEEDED", "output": ["https://dnznrvs05pmza.cloudfront.net/v.mp4"],
                "cost": { "credits": 40 } }),
    ])
    .await;
    let p = s.provider(ProviderKind::Runway);
    let made = followed(p.as_ref(), video("veo3.1", Some(picture()))).await;
    assert_eq!(made.usd_micros, Some(400_000));
    assert_eq!(
        s.asked(0),
        (
            "/v1/v1/image_to_video".into(),
            json!({ "model": "veo3.1", "promptText": "a red boat sails", "promptImage": PICTURE,
                    "ratio": "1280:720", "duration": 8 })
        )
    );
    assert_eq!(s.header(0, "x-runway-version").as_deref(), Some("2024-11-06"));
}

#[tokio::test]
async fn luma_changes_one_picture_and_films_from_it() {
    let s = Service::json(vec![
        json!({ "id": "a", "state": "queued" }),
        json!({ "id": "b", "state": "queued" }),
        json!({ "state": "completed", "output": [{ "url": "https://storage.example/b.mp4" }] }),
    ])
    .await;
    let p = s.provider(ProviderKind::Luma);
    let source = json!({ "data": "ZnJvbQ==", "media_type": "image/png" });
    working(p.create(image("uni-1", 1, None, vec![picture()])).await.unwrap());
    assert_eq!(
        s.asked(0),
        (
            "/v1/generations".into(),
            json!({ "model": "uni-1", "type": "image_edit", "prompt": "a red boat", "source": source,
                    "output_format": "png" })
        )
    );
    followed(p.as_ref(), video("ray-3.2", Some(picture()))).await;
    assert_eq!(
        s.asked(1).1,
        json!({ "model": "ray-3.2", "type": "video", "prompt": "a red boat sails", "aspect_ratio": "16:9",
                "video": { "resolution": "720p", "duration": "5s", "start_frame": source } })
    );
}

#[tokio::test]
async fn ideogram_says_its_price_first() {
    let s = Service::json(vec![
        json!({ "object": "price_quote", "usd_micros": 60_000 }),
        json!({ "generation_id": "g1" }),
        json!({ "status": "pending" }),
        json!({ "status": "completed", "data": [{ "url": "" }, { "url": "https://ideogram.example/1.png" }] }),
    ])
    .await;
    let p = s.provider(ProviderKind::Ideogram);
    let made = followed(p.as_ref(), image("ideogram-4-6", 2, Some(Shape::Wide), vec![])).await;
    // The image its filter held back is not one.
    assert_eq!((made.files.len(), made.usd_micros), (1, Some(60_000)));
    let body = json!({ "prompt": "a red boat", "size": "2688x1504", "num_images": 2, "async": true });
    assert_eq!(
        s.asked(0),
        (
            "/v1/v2/image/generate/ideogram-4-6?dry_run=true".into(),
            body.clone()
        )
    );
    assert_eq!(s.asked(1), ("/v1/v2/image/generate/ideogram-4-6".into(), body));
    assert_eq!(s.header(1, "api-key").as_deref(), Some(KEY));
}

#[tokio::test]
async fn recraft_and_deepinfra_answer_like_openai() {
    let s = Service::json(vec![
        json!({ "credits": 35, "data": [{ "url": "https://img.recraft.ai/1" }] }),
        json!({ "data": [{ "b64_json": b64(b"one") }] }),
    ])
    .await;
    let made = done(
        s.provider(ProviderKind::Recraft)
            .create(image("recraftv4_1", 1, Some(Shape::Portrait), vec![]))
            .await
            .unwrap(),
    );
    assert_eq!(made.usd_micros, Some(35_000));
    assert_eq!(
        s.asked(0),
        (
            "/v1/images/generations".into(),
            json!({ "model": "recraftv4_1", "prompt": "a red boat", "size": "2:3" })
        )
    );
    let p = s.provider(ProviderKind::Deepinfra);
    done(p.create(image("x/edit", 1, None, vec![picture()])).await.unwrap());
    assert_eq!(s.asked(1).0, "/v1/images/edits");
    assert!(
        s.header(1, "content-type")
            .unwrap()
            .starts_with("multipart/form-data")
    );
}

#[tokio::test]
async fn minimax_and_zai_create_beside_their_conversations() {
    let s = Service::json(vec![
        json!({ "task_id": "t1" }),
        json!({ "task": { "status": "running" } }),
        json!({ "task": { "status": "succeeded", "content": { "url": "https://files.example/v.mp4" } } }),
        json!({ "data": [{ "error": { "code": "1026", "message": "sensitive content" } }] }),
        json!({ "id": "z1", "task_status": "PROCESSING" }),
        json!({ "task_status": "SUCCESS", "video_result": [{ "url": "https://files.example/z.mp4" }] }),
        json!({ "data": [{ "id": "MiniMax-M3" }] }),
    ])
    .await;
    let p = s.provider(ProviderKind::Minimax);
    followed(p.as_ref(), video("MiniMax-H3", Some(picture()))).await;
    assert_eq!(
        s.asked(0),
        (
            "/v2/video_generation".into(),
            json!({ "model": "MiniMax-H3", "resolution": "768P", "duration": 8, "ratio": "adaptive", "content": [
                { "type": "text", "text": "a red boat sails" },
                { "type": "image_url", "image_url": { "url": PICTURE }, "role": "first_frame" },
            ] })
        )
    );
    assert_eq!(s.asked(1).0, "/v2/query/video_generation/t1");
    let e = p
        .create(image("MiniMax-H3-Image", 1, None, vec![]))
        .await
        .unwrap_err();
    assert!(e.message.contains("sensitive content"));
    let made = followed(s.provider(ProviderKind::Zai).as_ref(), video("cogvideox-3", None)).await;
    assert_eq!(address(&made).0, "https://files.example/z.mp4");
    assert_eq!(
        s.asked(4),
        (
            "/v1/videos/generations".into(),
            json!({ "model": "cogvideox-3", "prompt": "a red boat sails", "duration": 10, "size": "1280x720" })
        )
    );
    // Its list only holds the models that write.
    let models = p.models().await.unwrap();
    assert!(models.iter().any(|m| m.id == "MiniMax-M3"));
    assert!(models.iter().any(|m| m.id == "MiniMax-H3-Image"));
}

#[tokio::test]
async fn venice_is_only_told_what_the_model_knows() {
    let json = "application/json";
    let list = |m: Value| (200, json, json!({ "data": [m] }).to_string().into_bytes());
    let s = Service::new(vec![
        list(
            json!({ "id": "x-image-to-video", "type": "video", "model_spec": { "constraints": {
            "model_type": "image-to-video", "aspect_ratios": [], "durations": ["5s", "10s"] } } }),
        ),
        (200, json, br#"{"quote":0.69}"#.to_vec()),
        (
            200,
            json,
            br#"{"model":"x-image-to-video","queue_id":"q1"}"#.to_vec(),
        ),
        (200, json, br#"{"status":"PROCESSING"}"#.to_vec()),
        (200, "video/mp4", b"film".to_vec()),
        list(json!({ "id": "fx", "type": "music", "model_spec": { "supports_lyrics": false } })),
        (200, json, br#"{}"#.to_vec()),
        (200, json, br#"{"queue_id":"q2"}"#.to_vec()),
        (200, "audio/mpeg", b"door".to_vec()),
    ])
    .await;
    let p = s.provider(ProviderKind::Venice);
    let made = followed(p.as_ref(), video("x-text-to-video", Some(picture()))).await;
    assert_eq!(
        (bytes(&made), made.usd_micros),
        (vec![&b"film"[..]], Some(690_000))
    );
    assert_eq!(
        s.asked(2),
        (
            "/v1/video/queue".into(),
            json!({ "model": "x-image-to-video", "prompt": "a red boat sails", "duration": "10s",
                    "image_url": PICTURE })
        )
    );
    let made = followed(p.as_ref(), sound("fx")).await;
    assert_eq!(bytes(&made), [b"door"]);
    assert_eq!(s.asked(7).1, json!({ "model": "fx", "prompt": "a door" }));
}

#[tokio::test]
async fn the_services_that_create_say_whether_a_key_works() {
    let refused = || {
        (
            401,
            "application/json",
            br#"{"detail":{"status":"invalid_api_key"}}"#.to_vec(),
        )
    };
    for kind in ProviderKind::ALL.into_iter().filter(|k| !k.thinks()) {
        let s = Service::new(vec![refused()]).await;
        let e = s.provider(kind).check_key().await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Auth, "{kind:?}");
    }
    // Runway's models are known: one free request is enough.
    let s = Service::json(vec![json!({ "creditBalance": 10 })]).await;
    let models = s.provider(ProviderKind::Runway).check_key().await.unwrap();
    assert!(models.len() > 60);
    assert_eq!(s.asked(0).0, "/v1/v1/organization");
    // A key limited to some of ElevenLabs is a good key.
    let limited = br#"{"detail":{"status":"missing_permissions","message":"user_read"}}"#;
    let s = Service::new(vec![
        (401, "application/json", limited.to_vec()),
        (401, "application/json", limited.to_vec()),
    ])
    .await;
    let models = s.provider(ProviderKind::Elevenlabs).check_key().await.unwrap();
    assert!(models.iter().any(|m| m.id == "music_v2_5"));
}

#[tokio::test]
async fn a_service_that_creates_answers_no_message() {
    let s = Service::json(vec![]).await;
    let p = s.provider(ProviderKind::Fal);
    let e = p
        .chat(bragnan_providers::ChatRequest {
            model: "fal-ai/flux-2-pro".into(),
            system: None,
            context: None,
            reuse_history: false,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages: vec![bragnan_providers::ChatMessage::text(
                bragnan_providers::Role::User,
                "hi",
            )],
            max_tokens: 10,
            temperature: None,
            tools: vec![],
        })
        .await
        .err()
        .unwrap();
    assert_eq!(e.kind, ErrorKind::Unsupported);
}

#[tokio::test]
async fn the_models_of_this_server_draw_change_film_and_speak() {
    let s = Service::new(vec![
        (
            200,
            "application/json",
            json!({ "data": [{ "b64_json": b64(b"drawn") }] })
                .to_string()
                .into_bytes(),
        ),
        (
            200,
            "application/json",
            json!({ "data": [{ "b64_json": b64(b"changed") }] })
                .to_string()
                .into_bytes(),
        ),
        (
            200,
            "application/json",
            json!({ "data": [{ "b64_json": b64(b"filmed") }] })
                .to_string()
                .into_bytes(),
        ),
        (200, "audio/wav", b"sung".to_vec()),
        (200, "audio/mpeg", b"said".to_vec()),
    ])
    .await;
    let p = s.provider(ProviderKind::LocalModels);

    let made = done(
        p.create(image("flux", 1, Some(Shape::Wide), vec![]))
            .await
            .unwrap(),
    );
    assert_eq!(bytes(&made), [b"drawn"]);
    let (path, body) = s.asked(0);
    assert_eq!(path, "/v1/images/generations");
    assert_eq!(
        body,
        json!({ "model": "flux", "prompt": "a red boat", "n": 1, "response_format": "b64_json", "size": "1024x576" })
    );

    let made = done(p.create(image("flux", 1, None, vec![picture()])).await.unwrap());
    assert_eq!(bytes(&made), [b"changed"]);
    assert_eq!(s.asked(1).0, "/v1/images/edits");
    assert!(
        s.header(1, "content-type")
            .unwrap()
            .starts_with("multipart/form-data")
    );

    let made = done(p.create(video("wan", Some(picture()))).await.unwrap());
    assert_eq!(bytes(&made), [b"filmed"]);
    let (path, body) = s.asked(2);
    assert_eq!((path.as_str(), body["start_image"].is_string()), ("/video", true));

    let made = done(p.create(music("ace-step")).await.unwrap());
    assert_eq!(bytes(&made), [b"sung"]);
    let (path, body) = s.asked(3);
    assert_eq!(
        (path.as_str(), &body["model_id"]),
        ("/v1/sound-generation", &json!("ace-step"))
    );

    let speech = Wish::Speech {
        text: "Hello".into(),
        voice: None,
    };
    let made = done(p.create(wish("kokoro", speech)).await.unwrap());
    assert_eq!(bytes(&made), [b"said"]);
    let (path, body) = s.asked(4);
    assert_eq!(path, "/v1/audio/speech");
    assert_eq!(
        body,
        json!({ "model": "kokoro", "input": "Hello", "response_format": "mp3" })
    );
}
