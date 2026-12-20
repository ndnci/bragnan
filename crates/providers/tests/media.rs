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
