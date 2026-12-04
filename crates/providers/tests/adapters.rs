#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Adapters against a local HTTP server that reproduces each vendor's wire format (test-only).

use axum::{
    Router,
    body::Body,
    extract::{Path, RawQuery},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
};
use bragnan_core::config::Mode;
use bragnan_providers::{
    ChatEvent, ChatMessage, ChatRequest, ErrorKind, ProviderConfig, ProviderKind, Role, Usage, build,
};
use futures_util::StreamExt;
use zeroize::Zeroizing;

const KEY: &str = "test-key-0123456789";

fn sse(body: &str) -> Response {
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn has(h: &HeaderMap, name: &str, value: &str) -> bool {
    h.get(name).and_then(|v| v.to_str().ok()) == Some(value)
}

async fn server() -> String {
    let app = Router::new()
        .route(
            "/openai/v1/chat/completions",
            post(|h: HeaderMap, body: String| async move {
                if !has(&h, "authorization", &format!("Bearer {KEY}")) {
                    return Response::builder().status(401).body(Body::from(format!("bad key {KEY}"))).unwrap();
                }
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["stream"], true);
                assert_eq!(v["messages"][0]["role"], "system");
                sse(concat!(
                    "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}]}\n\n",
                    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":2}}\n\n",
                    "data: [DONE]\n\n"
                ))
            }),
        )
        .route(
            "/openai/v1/models",
            get(|| async { r#"{"data":[{"id":"model-b"},{"id":"model-a"}]}"# }),
        )
        .route(
            "/anthropic/v1/messages",
            post(|h: HeaderMap| async move {
                assert!(has(&h, "x-api-key", KEY) && has(&h, "anthropic-version", "2023-06-01"));
                sse(concat!(
                    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":7}}}\n\n",
                    "event: ping\ndata: {\"type\":\"ping\"}\n\n",
                    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Bonjour\"}}\n\n",
                    "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n",
                    "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                ))
            }),
        )
        .route(
            "/gemini/v1beta/models/{call}",
            post(|Path(call): Path<String>, RawQuery(q): RawQuery, h: HeaderMap| async move {
                assert_eq!(call, "gemini-test:streamGenerateContent");
                assert_eq!(q.as_deref(), Some("alt=sse"), "the key must never be in the URL");
                assert!(has(&h, "x-goog-api-key", KEY));
                sse("data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Ciao\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":4,\"candidatesTokenCount\":1}}\n\n")
            }),
        )
        .route("/slow/v1/chat/completions", post(|| async { StatusCode::TOO_MANY_REQUESTS }))
        .route(
            "/echo/v1/chat/completions",
            post(|| async { Response::builder().status(400).body(Body::from(format!("invalid request for key {KEY}"))).unwrap() }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

fn cfg(kind: ProviderKind, base: String, key: Option<&str>) -> ProviderConfig {
    ProviderConfig {
        kind,
        base_url: Some(base),
        api_key: key.map(|k| Zeroizing::new(k.into())),
        allow_private: true,
    }
}

fn req(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.into(),
        system: Some("You are Nova.".into()),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "Hi".into(),
        }],
        max_tokens: 256,
        temperature: None,
    }
}

async fn collect(p: &dyn bragnan_providers::ChatProvider, r: ChatRequest) -> (String, Usage, bool) {
    let mut s = p.chat(r).await.unwrap();
    let (mut text, mut usage, mut done) = (String::new(), Usage::default(), false);
    while let Some(e) = s.next().await {
        match e.unwrap() {
            ChatEvent::Delta(t) => text.push_str(&t),
            ChatEvent::Usage(u) => {
                usage.input_tokens += u.input_tokens;
                usage.output_tokens += u.output_tokens;
            }
            ChatEvent::Done { .. } => done = true,
        }
    }
    (text, usage, done)
}

#[tokio::test]
async fn openai_compatible_streams_and_lists_models() {
    let base = server().await;
    let p = build(
        cfg(
            ProviderKind::OpenaiCompatible,
            format!("{base}/openai/v1"),
            Some(KEY),
        ),
        Mode::Production,
    )
    .unwrap();
    let (text, usage, done) = collect(p.as_ref(), req("m")).await;
    assert_eq!(
        (text.as_str(), usage.input_tokens, usage.output_tokens, done),
        ("Hello", 11, 2, true)
    );
    let models = p.models().await.unwrap();
    assert_eq!(
        models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        vec!["model-a", "model-b"]
    );
}

#[tokio::test]
async fn anthropic_and_gemini_stream() {
    let base = server().await;
    let a = build(
        cfg(ProviderKind::Anthropic, format!("{base}/anthropic/v1"), Some(KEY)),
        Mode::Production,
    )
    .unwrap();
    let (text, usage, done) = collect(a.as_ref(), req("claude-x")).await;
    assert_eq!(
        (text.as_str(), usage.input_tokens, usage.output_tokens, done),
        ("Bonjour", 7, 3, true)
    );

    let g = build(
        cfg(ProviderKind::Gemini, format!("{base}/gemini/v1beta"), Some(KEY)),
        Mode::Production,
    )
    .unwrap();
    let (text, usage, done) = collect(g.as_ref(), req("models/gemini-test")).await;
    assert_eq!(
        (text.as_str(), usage.input_tokens, usage.output_tokens, done),
        ("Ciao", 4, 1, true)
    );
}

#[tokio::test]
async fn errors_are_classified_and_never_leak_the_key() {
    let base = server().await;
    let wrong = build(
        cfg(
            ProviderKind::OpenaiCompatible,
            format!("{base}/openai/v1"),
            Some("wrong-key-abcdef"),
        ),
        Mode::Production,
    )
    .unwrap();
    let err = wrong.chat(req("m")).await.err().unwrap();
    assert_eq!(err.kind, ErrorKind::Auth);

    // The server echoes the real key in its error body: it must be redacted.
    let echo = build(
        cfg(
            ProviderKind::OpenaiCompatible,
            format!("{base}/echo/v1"),
            Some(KEY),
        ),
        Mode::Production,
    )
    .unwrap();
    let e = echo.chat(req("m")).await.err().unwrap();
    assert_eq!(e.kind, ErrorKind::BadRequest);
    assert!(
        e.message.contains("[redacted]") && !e.message.contains(KEY),
        "{}",
        e.message
    );

    let slow = build(
        cfg(ProviderKind::OpenaiCompatible, format!("{base}/slow/v1"), None),
        Mode::Production,
    )
    .unwrap();
    assert_eq!(
        slow.chat(req("m")).await.err().unwrap().kind,
        ErrorKind::RateLimited
    );

    // Keys are required where the vendor requires them.
    assert_eq!(
        build(cfg(ProviderKind::Anthropic, base.clone(), None), Mode::Production)
            .err()
            .unwrap()
            .kind,
        ErrorKind::Auth
    );
}

#[tokio::test]
async fn egress_guard_blocks_private_targets_unless_allowed() {
    let base = server().await;
    let mut c = cfg(
        ProviderKind::OpenaiCompatible,
        format!("{base}/openai/v1"),
        Some(KEY),
    );
    c.allow_private = false;
    let p = build(c, Mode::Production).unwrap();
    let err = p.chat(req("m")).await.err().unwrap();
    assert_eq!(err.kind, ErrorKind::Blocked);
    let mut meta = cfg(
        ProviderKind::OpenaiCompatible,
        "http://169.254.169.254/v1".into(),
        None,
    );
    meta.allow_private = true;
    assert_eq!(
        build(meta, Mode::Production)
            .unwrap()
            .models()
            .await
            .err()
            .unwrap()
            .kind,
        ErrorKind::Blocked
    );
}

#[tokio::test]
async fn fake_provider_only_in_test_or_demo() {
    let fake = |mode| {
        build(
            ProviderConfig {
                kind: ProviderKind::Fake,
                base_url: None,
                api_key: None,
                allow_private: false,
            },
            mode,
        )
    };
    assert!(fake(Mode::Production).is_err());
    let p = fake(Mode::Test).unwrap();
    let (text, usage, done) = collect(p.as_ref(), req("bragnan-offline-echo")).await;
    assert!(text.starts_with("Offline test model") && text.contains("“Hi”"));
    assert!(usage.output_tokens > 0 && done);
}
