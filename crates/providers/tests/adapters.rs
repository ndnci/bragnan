#![allow(clippy::unwrap_used, clippy::expect_used)]
// Sample text in other languages, on purpose. cspell:ignore Salut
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
    ChatEvent, ChatMessage, ChatRequest, EmbedRequest, ErrorKind, Level, ModelUse, ProviderConfig,
    ProviderKind, Role, SpeechRequest, ToolSpec, TranscribeRequest, Usage, build,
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
            "/tools/v1/chat/completions",
            post(|body: String| async move {
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["tools"][0]["function"]["name"], "get_weather");
                sse(concat!(
                    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"ci\"}}]}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"ty\\\":\\\"Oslo\\\"}\"}}]}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
                    "data: [DONE]\n\n"
                ))
            }),
        )
        .route(
            "/openai/v1/embeddings",
            post(|body: String| async move {
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["input"], serde_json::json!(["a", "b"]));
                r#"{"data":[{"index":1,"embedding":[0.0,1.0]},{"index":0,"embedding":[1.0,0.0]}],"usage":{"prompt_tokens":2}}"#
            }),
        )
        .route(
            "/openai/v1/audio/transcriptions",
            post(|h: HeaderMap, body: axum::body::Bytes| async move {
                let ct = h.get("content-type").unwrap().to_str().unwrap().to_string();
                assert!(ct.starts_with("multipart/form-data; boundary="));
                let text = String::from_utf8_lossy(&body);
                assert!(text.contains("name=\"model\"") && text.contains("whisper-test"));
                assert!(text.contains("filename=\"audio.webm\"") && text.contains("RIFFAUDIO"));
                r#"{"text":" Bonjour tout le monde "}"#
            }),
        )
        .route(
            "/openai/v1/audio/speech",
            post(|body: String| async move {
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                assert_eq!((v["voice"].as_str(), v["input"].as_str()), (Some("alloy"), Some("Salut")));
                Response::builder().header("content-type", "audio/mpeg").body(Body::from(vec![0xFFu8, 0xFB, 1, 2])).unwrap()
            }),
        )
        .route(
            "/openai-voice/v1/audio/transcriptions",
            post(|body: axum::body::Bytes| async move {
                let text = String::from_utf8_lossy(&body);
                assert!(text.contains("gpt-transcribe") && text.contains("name=\"languages[]\""));
                assert!(!text.contains("name=\"language\"") && !text.contains("whisper"));
                r#"{"text":"Bonjour","languages":[{"code":"fr"}]}"#
            }),
        )
        .route(
            "/openai-voice/v1/chat/completions",
            post(|body: String| async move {
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["audio"], serde_json::json!({ "voice": "marin", "format": "mp3" }));
                assert_eq!(v["modalities"], serde_json::json!(["text", "audio"]));
                assert_eq!(v["store"], false);
                assert!(v["messages"][1]["content"].as_str().unwrap().contains("<text>\nSalut\n</text>"));
                r#"{"choices":[{"message":{"role":"assistant","audio":{"data":"SUQz","transcript":"Salut"}}}]}"#
            }),
        )
        .route(
            "/anthropic-tools/v1/messages",
            post(|| async {
                sse(concat!(
                    "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_9\",\"name\":\"get_weather\",\"input\":{}}}\n\n",
                    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"city\\\":\\\"Lima\\\"}\"}}\n\n",
                    "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                    "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":5}}\n\n"
                ))
            }),
        )
        .route(
            "/gemini/v1beta/models/{call}",
            post(|Path(call): Path<String>, RawQuery(q): RawQuery, h: HeaderMap, body: String| async move {
                assert!(has(&h, "x-goog-api-key", KEY));
                // The key must never be in the URL: only `alt=sse` for streaming, nothing otherwise.
                let streaming = call.ends_with(":streamGenerateContent");
                assert_eq!(q.as_deref(), if streaming { Some("alt=sse") } else { None });
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                match call.as_str() {
                    "gemini-test:streamGenerateContent" => sse("data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Ciao\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":4,\"candidatesTokenCount\":1}}\n\n"),
                    "embed-test:batchEmbedContents" => {
                        assert_eq!(v["requests"][0]["model"], "models/embed-test");
                        Response::new(Body::from(r#"{"embeddings":[{"values":[0.5,0.5]}]}"#))
                    }
                    "gemini-test:generateContent" => {
                        assert_eq!(v["contents"][0]["parts"][0]["inlineData"]["mimeType"], "audio/wav");
                        Response::new(Body::from(r#"{"candidates":[{"content":{"parts":[{"text":"Hola"}]}}]}"#))
                    }
                    other => panic!("unexpected call {other}"),
                }
            }),
        )
        // A gateway whose list is public: only a chat request reads the key.
        .route(
            "/gateway/v1/models",
            get(|| async {
                r#"{"data":[
                    {"id":"lab/writes","name":"Writes","type":"language","context_window":200000},
                    {"id":"lab/chats","type":"chat","limit":{"context":64000}},
                    {"id":"lab/paints","type":"image"},
                    {"id":"lab/films","metadata":{"tags":["video-gen"],"context_length":null}},
                    {"id":"lab/anywhere","providers":[{"context_length":262144},{"context_length":131072},{}]}
                ]}"#
            }),
        )
        .route(
            "/gateway/v1/chat/completions",
            post(|h: HeaderMap, body: String| async move {
                let answer = |status: u16, text: &str| {
                    Response::builder().status(status).body(Body::from(text.to_string())).unwrap()
                };
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                // Listed, but gone: said before the key is read, as NVIDIA does.
                if v["model"] == "lab/anywhere" {
                    return answer(404, "404 page not found");
                }
                if !has(&h, "authorization", &format!("Bearer {KEY}")) {
                    return answer(401, "Invalid credential");
                }
                if v["messages"].as_array().unwrap().is_empty() {
                    assert_eq!(v["model"], "lab/chats");
                    return answer(400, "At least one message is required");
                }
                match h.get("x-opencode-session").and_then(|v| v.to_str().ok()) {
                    Some(id) => sse(&format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{id}\"}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n")),
                    None => answer(400, "MissingSessionID"),
                }
            }),
        )
        .route(
            "/bare/v1/models",
            get(|h: HeaderMap| async move {
                if has(&h, "authorization", &format!("Bearer {KEY}")) {
                    Response::new(Body::from(r#"[{"id":"b","type":"chat","context_length":8192},{"id":"a","type":"moderation"}]"#))
                } else {
                    Response::builder().status(400).body(Body::from("Incorrect API key provided")).unwrap()
                }
            }),
        )
        // Says how it was asked to think; one of its models always does.
        .route(
            "/thinks/v1/chat/completions",
            post(|body: String| async move {
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                let asked = match v["reasoning"]["enabled"].as_bool() {
                    Some(false) => "off",
                    Some(true) => "on",
                    None => v["reasoning"]["effort"].as_str().unwrap_or("as it likes"),
                };
                if v["model"] == "lab/always" && ["none", "off"].contains(&asked) {
                    return Response::builder()
                        .status(400)
                        .body(Body::from("Reasoning is mandatory for this endpoint and cannot be disabled."))
                        .unwrap();
                }
                sse(&format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{asked}\"}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n"))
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
        token: None,
        mask: None,
        names_app: true,
        out: None,
    }
}

fn req(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.into(),
        system: Some("You are Nova.".into()),
        context: None,
        reuse_history: false,
        brief: false,
        thinking: None,
        show_thoughts: false,
        session: None,
        messages: vec![ChatMessage::text(Role::User, "Hi")],
        max_tokens: 256,
        temperature: None,
        tools: vec![],
    }
}

async fn collect(p: &dyn bragnan_providers::ChatProvider, r: ChatRequest) -> (String, Usage, bool) {
    let (text, usage, done, _) = collect_all(p, r).await;
    (text, usage, done)
}

type Call = (String, String, serde_json::Value);

async fn collect_all(
    p: &dyn bragnan_providers::ChatProvider,
    r: ChatRequest,
) -> (String, Usage, bool, Vec<Call>) {
    let mut s = p.chat(r).await.unwrap();
    let (mut text, mut usage, mut done, mut calls) = (String::new(), Usage::default(), false, vec![]);
    while let Some(e) = s.next().await {
        match e.unwrap() {
            ChatEvent::Delta(t) => text.push_str(&t),
            ChatEvent::Usage(u) => {
                usage.input_tokens += u.input_tokens;
                usage.output_tokens += u.output_tokens;
            }
            ChatEvent::ToolCall {
                id, name, arguments, ..
            } => {
                assert!(!done, "tool calls must come before Done");
                calls.push((id, name, arguments));
            }
            ChatEvent::Cost { .. } | ChatEvent::Thought(_) => {}
            ChatEvent::Done { .. } => {
                assert!(!done, "exactly one Done");
                done = true;
            }
        }
    }
    (text, usage, done, calls)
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
                token: None,
                mask: None,
                names_app: true,
                out: None,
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

fn tool_req(model: &str) -> ChatRequest {
    let mut r = req(model);
    r.tools.push(ToolSpec {
        name: "get_weather".into(),
        description: "Current weather for a city".into(),
        parameters: serde_json::json!({"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}),
    });
    r
}

#[tokio::test]
async fn tool_calls_stream_from_openai_and_anthropic() {
    let base = server().await;
    let o = build(
        cfg(ProviderKind::OpenaiCompatible, format!("{base}/tools/v1"), None),
        Mode::Production,
    )
    .unwrap();
    let (_, _, done, calls) = collect_all(o.as_ref(), tool_req("m")).await;
    assert!(done);
    assert_eq!(
        calls,
        vec![(
            "call_1".into(),
            "get_weather".into(),
            serde_json::json!({"city": "Oslo"})
        )]
    );

    let a = build(
        cfg(
            ProviderKind::Anthropic,
            format!("{base}/anthropic-tools/v1"),
            Some(KEY),
        ),
        Mode::Production,
    )
    .unwrap();
    let (_, usage, done, calls) = collect_all(a.as_ref(), tool_req("claude-x")).await;
    assert!(done && usage.output_tokens == 5);
    assert_eq!(
        calls,
        vec![(
            "toolu_9".into(),
            "get_weather".into(),
            serde_json::json!({"city": "Lima"})
        )]
    );
}

#[tokio::test]
async fn embeddings_transcription_and_speech() {
    let base = server().await;
    let o = build(
        cfg(
            ProviderKind::OpenaiCompatible,
            format!("{base}/openai/v1"),
            Some(KEY),
        ),
        Mode::Production,
    )
    .unwrap();
    let e = o
        .embed(EmbedRequest {
            model: "embed".into(),
            inputs: vec!["a".into(), "b".into()],
        })
        .await
        .unwrap();
    assert_eq!(e.vectors, vec![vec![1.0, 0.0], vec![0.0, 1.0]]);
    assert_eq!(e.usage.input_tokens, 2);

    let t = o
        .transcribe(TranscribeRequest {
            model: "whisper-test".into(),
            audio: b"RIFFAUDIO".to_vec(),
            mime: "audio/webm".into(),
            language: Some("fr".into()),
        })
        .await
        .unwrap();
    assert_eq!(t.text, "Bonjour tout le monde");
    let bad = o
        .transcribe(TranscribeRequest {
            model: "w".into(),
            audio: b"x".to_vec(),
            mime: "text/plain".into(),
            language: None,
        })
        .await
        .unwrap_err();
    assert_eq!(bad.kind, ErrorKind::BadRequest);

    let s = o
        .speak(SpeechRequest {
            model: "tts".into(),
            text: "Salut".into(),
            voice: "alloy".into(),
        })
        .await
        .unwrap();
    assert_eq!((s.mime.as_str(), s.audio.len()), ("audio/mpeg", 4));

    // OpenAI's own service stops these models: the ones that replace them are asked, in their own ways.
    let openai = build(
        cfg(ProviderKind::Openai, format!("{base}/openai-voice/v1"), Some(KEY)),
        Mode::Production,
    )
    .unwrap();
    let s = openai
        .speak(SpeechRequest {
            model: "gpt-4o-mini-tts".into(),
            text: "Salut".into(),
            voice: "marin".into(),
        })
        .await
        .unwrap();
    assert_eq!((s.mime.as_str(), s.audio.as_slice()), ("audio/mpeg", &b"ID3"[..]));
    let t = openai
        .transcribe(TranscribeRequest {
            model: "whisper-1".into(),
            audio: b"RIFFAUDIO".to_vec(),
            mime: "audio/webm".into(),
            language: Some("fr".into()),
        })
        .await
        .unwrap();
    assert_eq!(t.text, "Bonjour");

    let g = build(
        cfg(ProviderKind::Gemini, format!("{base}/gemini/v1beta"), Some(KEY)),
        Mode::Production,
    )
    .unwrap();
    let e = g
        .embed(EmbedRequest {
            model: "embed-test".into(),
            inputs: vec!["x".into()],
        })
        .await
        .unwrap();
    assert_eq!(e.vectors, vec![vec![0.5, 0.5]]);
    let t = g
        .transcribe(TranscribeRequest {
            model: "gemini-test".into(),
            audio: vec![1, 2, 3],
            mime: "audio/wav".into(),
            language: None,
        })
        .await
        .unwrap();
    assert_eq!(t.text, "Hola");
    // Gemini has no speech synthesis through this adapter: refused before any request.
    let err = g
        .speak(SpeechRequest {
            model: "x".into(),
            text: "hi".into(),
            voice: "v".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Unsupported);
}

#[tokio::test]
async fn fake_provider_covers_every_capability() {
    let p = build(
        ProviderConfig {
            kind: ProviderKind::Fake,
            base_url: None,
            api_key: None,
            allow_private: false,
            token: None,
            mask: None,
            names_app: true,
            out: None,
        },
        Mode::Test,
    )
    .unwrap();
    let mut r = tool_req(bragnan_providers::fake::MODEL);
    r.messages = vec![ChatMessage::text(
        Role::User,
        r#"[[tool:get_weather {"city":"Nice"}]]"#,
    )];
    let (_, _, done, calls) = collect_all(p.as_ref(), r).await;
    assert!(done);
    assert_eq!(calls[0].1, "get_weather");
    assert_eq!(calls[0].2, serde_json::json!({"city": "Nice"}));
    let e = p
        .embed(EmbedRequest {
            model: "x".into(),
            inputs: vec!["a b".into()],
        })
        .await
        .unwrap();
    assert_eq!(e.vectors[0].len(), bragnan_providers::fake::EMBEDDING_DIM);
    assert!(
        p.speak(SpeechRequest {
            model: "x".into(),
            text: "hi".into(),
            voice: "v".into()
        })
        .await
        .unwrap()
        .audio
        .starts_with(b"RIFF")
    );
}

/// Some gateways show their models to anybody: listing them proves nothing about a key.
#[tokio::test]
async fn a_wrong_key_is_refused_even_when_the_list_of_models_is_public() {
    let base = format!("{}/gateway/v1", server().await);
    for kind in [
        ProviderKind::Openrouter,
        ProviderKind::Huggingface,
        ProviderKind::Nvidia,
        ProviderKind::OllamaCloud,
    ] {
        // An image model is listed where images can be made.
        let listed = if kind == ProviderKind::Openrouter { 4 } else { 3 };
        let wrong = build(cfg(kind, base.clone(), Some("not-the-right-key")), Mode::Test).unwrap();
        assert_eq!(wrong.models().await.unwrap().len(), listed, "{kind:?}");
        assert_eq!(
            wrong.check_key().await.unwrap_err().kind,
            ErrorKind::Auth,
            "{kind:?}"
        );
        let right = build(cfg(kind, base.clone(), Some(KEY)), Mode::Test).unwrap();
        assert_eq!(right.check_key().await.unwrap().len(), listed, "{kind:?}");
    }
}

#[tokio::test]
async fn gateways_list_their_models_with_what_each_is_for_and_can_read() {
    let base = format!("{}/gateway/v1", server().await);
    let p = build(cfg(ProviderKind::Vercel, base, Some(KEY)), Mode::Test).unwrap();
    let models: Vec<_> = p
        .models()
        .await
        .unwrap()
        .into_iter()
        .map(|m| (m.id, m.display_name, m.context_window, m.uses))
        .collect();
    let writes = || vec![ModelUse::Chat];
    assert_eq!(
        models,
        [
            ("lab/anywhere".to_string(), None, Some(131_072), writes()),
            ("lab/chats".to_string(), None, Some(64_000), writes()),
            ("lab/paints".to_string(), None, None, vec![ModelUse::Image]),
            (
                "lab/writes".to_string(),
                Some("Writes".to_string()),
                Some(200_000),
                writes()
            ),
        ]
    );
    // Where no image can be made, an image model is of no use.
    let base = format!("{}/gateway/v1", server().await);
    let p = build(cfg(ProviderKind::Groq, base, Some(KEY)), Mode::Test).unwrap();
    let models = p.models().await.unwrap();
    assert!(models.iter().all(|m| m.uses == writes()) && models.len() == 3);
}

#[tokio::test]
async fn a_bare_list_is_read_and_its_bad_request_is_about_the_key() {
    let base = format!("{}/bare/v1", server().await);
    let p = build(cfg(ProviderKind::Together, base.clone(), Some(KEY)), Mode::Test).unwrap();
    let models = p.check_key().await.unwrap();
    assert_eq!((models.len(), models[0].id.as_str()), (1, "b"));
    let wrong = build(
        cfg(ProviderKind::Xai, base, Some("not-the-right-key")),
        Mode::Test,
    )
    .unwrap();
    assert_eq!(wrong.check_key().await.unwrap_err().kind, ErrorKind::Auth);
}

#[tokio::test]
async fn opencode_is_told_which_conversation_it_is() {
    let base = format!("{}/gateway/v1", server().await);
    let ask = |session: Option<&str>| ChatRequest {
        session: session.map(Into::into),
        ..req("lab/chats")
    };
    let go = build(cfg(ProviderKind::OpencodeGo, base.clone(), Some(KEY)), Mode::Test).unwrap();
    let mut answer = go.chat(ask(Some("conversation-7"))).await.unwrap();
    assert_eq!(
        answer.next().await.unwrap().unwrap(),
        ChatEvent::Delta("conversation-7".into())
    );
    // The others are never told.
    let other = build(cfg(ProviderKind::Openrouter, base, Some(KEY)), Mode::Test).unwrap();
    assert!(other.chat(ask(Some("conversation-7"))).await.is_err());
}

#[tokio::test]
async fn a_brief_answer_is_asked_for_without_thinking() {
    let base = format!("{}/thinks/v1", server().await);
    let asked = async |kind: ProviderKind, model: &str, brief: bool| {
        let p = build(cfg(kind, base.clone(), Some(KEY)), Mode::Test).unwrap();
        let (text, _, _) = collect(p.as_ref(), ChatRequest { brief, ..req(model) }).await;
        text
    };
    assert_eq!(asked(ProviderKind::Openrouter, "lab/some", true).await, "none");
    // A model that always thinks refuses: asked again without it, it answers.
    assert_eq!(
        asked(ProviderKind::Openrouter, "lab/always", true).await,
        "as it likes"
    );
    assert_eq!(asked(ProviderKind::Vercel, "lab/some", true).await, "off");
    assert_eq!(
        asked(ProviderKind::Vercel, "lab/always", true).await,
        "as it likes"
    );
    assert_eq!(
        asked(ProviderKind::Vercel, "lab/some", false).await,
        "as it likes"
    );
    // An ordinary answer, and a service that has no such setting, are left alone.
    assert_eq!(
        asked(ProviderKind::Openrouter, "lab/some", false).await,
        "as it likes"
    );
    assert_eq!(asked(ProviderKind::Groq, "lab/some", true).await, "as it likes");
}

#[tokio::test]
async fn how_much_to_think_is_said_and_a_refusal_is_left_to_the_caller() {
    let base = format!("{}/thinks/v1", server().await);
    let p = build(cfg(ProviderKind::Openrouter, base.clone(), Some(KEY)), Mode::Test).unwrap();
    let with = |model: &str, level: Level| ChatRequest {
        thinking: Some(level),
        show_thoughts: false,
        ..req(model)
    };
    let (text, _, _) = collect(p.as_ref(), with("lab/some", Level::Max)).await;
    assert_eq!(text, "max");
    // The person asked for it: who called says that it was not followed, instead of asking again unseen.
    let refused = p.chat(with("lab/always", Level::None)).await.err().unwrap();
    assert_eq!(refused.kind, ErrorKind::BadRequest);
    let vercel = build(cfg(ProviderKind::Vercel, base.clone(), Some(KEY)), Mode::Test).unwrap();
    for (level, said) in [(Level::None, "off"), (Level::On, "on"), (Level::High, "high")] {
        let (text, _, _) = collect(vercel.as_ref(), with("lab/some", level)).await;
        assert_eq!(text, said);
    }
    // A service without such a setting is not told.
    let other = build(cfg(ProviderKind::Groq, base, Some(KEY)), Mode::Test).unwrap();
    let (text, _, _) = collect(other.as_ref(), with("lab/some", Level::High)).await;
    assert_eq!(text, "as it likes");
}

#[tokio::test]
async fn a_way_out_that_lets_nothing_through_is_said_and_nothing_goes_directly() {
    use bragnan_net::way_out::{Failure, Out, Sites};
    // An address of the internet, which nothing here reaches.
    let by = |sites: Sites| ProviderConfig {
        allow_private: false,
        out: Some(Out::closed(Failure::DeviceOff, sites)),
        ..cfg(
            ProviderKind::OpenaiCompatible,
            "https://93.184.216.34/v1".into(),
            Some(KEY),
        )
    };
    let p = build(by(Sites::All), Mode::Test).unwrap();
    let e = p.chat(req("m")).await.err().unwrap();
    assert_eq!((e.kind, e.kind.code()), (ErrorKind::WayOut, "provider_way_out"));
    assert!(e.message.contains("the device to go out by is off"), "{e}");
    assert!(!e.kind.passing(), "trying again at once changes nothing");
    let e = p.models().await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::WayOut);

    // A model of one's own network is reached from here, whatever the way out.
    let own = ProviderConfig {
        out: Some(Out::closed(Failure::DeviceOff, Sites::All)),
        ..cfg(
            ProviderKind::Openai,
            format!("{}/openai/v1", server().await),
            Some(KEY),
        )
    };
    assert!(build(own, Mode::Test).unwrap().chat(req("m")).await.is_ok());
}
