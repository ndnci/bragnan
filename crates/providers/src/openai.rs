//! OpenAI API (Chat Completions streaming, embeddings, audio), also spoken by DeepSeek, Mistral,
//! OpenRouter, Ollama (`/v1`), the services of [`crate::catalog`] and other compatible servers.
//! Docs: platform.openai.com/docs/api-reference (chat, embeddings, audio).

use std::collections::BTreeMap;

use bragnan_net::reqwest::{self, header, multipart};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::catalog::KeyTest;
use crate::http::{self, Decoder, SHORT_TIMEOUT};
use crate::media::{self, Wire};
use crate::prompt::{in_tool_loop, lay_out};
use crate::responses::{self, By, ResponsesDecoder};
use crate::thinking::Level;
use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, CreateRequest, EmbedRequest, Embeddings,
    Endpoint, ErrorKind, MAX_TOOL_ARGUMENT_BYTES, ModelInfo, ModelUse, Part, Progress, ProviderConfig,
    ProviderError, ProviderKind, Role, Speech, SpeechRequest, Started, Task, TranscribeRequest, Transcript,
    Usage, Voice, endpoint, in_service, parse_arguments, retired, uses,
};

/// The voices of OpenAI's speech models (platform.openai.com/docs/guides/text-to-speech); the API
/// has no list of them.
const VOICES: [&str; 13] = [
    "alloy", "ash", "ballad", "cedar", "coral", "echo", "fable", "marin", "nova", "onyx", "sage", "shimmer",
    "verse",
];

pub struct OpenAiCompatible {
    kind: ProviderKind,
    endpoint: Endpoint,
    key: Option<Zeroizing<String>>,
    names_app: bool,
}

/// The website of the project, set when the published images are built: with it OpenRouter counts the requests on a
/// public page of the project. A build of one's own has none, and is on no page.
const PROJECT_URL: Option<&str> = option_env!("BRAGNAN_PROJECT_URL");

/// What tells OpenRouter which app a request comes from (openrouter.ai/docs/app-attribution): the project's name, its
/// website and its category, the same for everybody. Never anything of the person, of their messages or of their instance.
fn attribution(h: &mut header::HeaderMap, site: Option<&'static str>) {
    h.insert("x-openrouter-title", header::HeaderValue::from_static("Bragnan"));
    let site = site.map(str::trim).filter(|s| !s.is_empty());
    if let Some(site) = site.and_then(|s| header::HeaderValue::from_str(s).ok()) {
        h.insert(header::REFERER, site);
        h.insert(
            "x-openrouter-categories",
            header::HeaderValue::from_static("personal-agent"),
        );
    }
}

impl OpenAiCompatible {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        Ok(Self {
            kind: cfg.kind,
            endpoint: endpoint(&cfg)?,
            key: cfg.api_key,
            names_app: cfg.names_app,
        })
    }

    fn headers(&self) -> Result<header::HeaderMap, ProviderError> {
        let mut h = header::HeaderMap::new();
        if let Some(k) = self.key.as_ref().filter(|k| !k.is_empty()) {
            let mut v = header::HeaderValue::from_str(&format!("Bearer {}", k.as_str())).map_err(|_| {
                ProviderError::new(ErrorKind::Auth, "the API key contains invalid characters")
            })?;
            v.set_sensitive(true);
            h.insert(header::AUTHORIZATION, v);
        }
        if self.kind == ProviderKind::Openrouter && self.names_app {
            attribution(&mut h, PROJECT_URL);
        }
        Ok(h)
    }

    fn wire(&self) -> Result<Wire<'_>, ProviderError> {
        Ok(Wire {
            kind: self.kind,
            endpoint: &self.endpoint,
            headers: self.headers()?,
            key: &self.key,
        })
    }

    /// OpenAI itself, with a key: its newest models take tools through its Responses API only. An address of
    /// somebody else that this kind was given speaks the older one, as every compatible server does.
    fn responds(&self) -> bool {
        let host = self.endpoint.base.host_str().unwrap_or_default();
        self.kind == ProviderKind::Openai && (host == "openai.com" || host.ends_with(".openai.com"))
    }

    /// The lists of models a service keeps apart from the others.
    fn other_lists(&self) -> &'static [&'static str] {
        match self.kind {
            ProviderKind::Xai => &["image-generation-models", "video-generation-models"],
            _ => &[],
        }
    }

    /// The headers of a chat request. OpenCode keeps a conversation on one server, where its
    /// prompt cache is, and its Go plan refuses a request that does not say which one it is.
    fn chat_headers(&self, req: &ChatRequest) -> Result<header::HeaderMap, ProviderError> {
        let mut h = self.headers()?;
        if matches!(self.kind, ProviderKind::OpencodeGo | ProviderKind::OpencodeZen)
            && let Some(id) = req.session.as_deref()
            && let Ok(v) = header::HeaderValue::from_str(id)
        {
            h.insert("x-opencode-session", v);
        }
        Ok(h)
    }
}

fn user_content(parts: &[&Part]) -> Value {
    let has_image = parts.iter().any(|p| matches!(p, Part::Image { .. }));
    if !has_image {
        let text: Vec<&str> = parts
            .iter()
            .filter_map(|p| match p {
                Part::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        return json!(text.join("\n"));
    }
    Value::Array(
        parts
            .iter()
            .filter_map(|p| match p {
                Part::Text { text } => Some(json!({ "type": "text", "text": text })),
                Part::Image { mime, data } => Some(json!({
                    "type": "image_url",
                    "image_url": { "url": format!("data:{mime};base64,{data}") }
                })),
                _ => None,
            })
            .collect(),
    )
}

/// How many listed models are asked, at most, to find one that says whether a key is right.
const KEY_TEST_MODELS: usize = 6;

/// Qwen models whose cache OpenRouter only uses when asked (its other models cache by themselves).
const OPENROUTER_QWEN: [&str; 5] = [
    "qwen3-max",
    "qwen-plus",
    "qwen3.6-plus",
    "qwen3-coder-plus",
    "qwen3-coder-flash",
];

/// Whether the model caches nothing without `cache_control` breakpoints. Only OpenRouter takes
/// them on this API: openrouter.ai/docs/guides/best-practices/prompt-caching.
fn needs_breakpoints(kind: ProviderKind, model: &str) -> bool {
    if kind != ProviderKind::Openrouter {
        return false;
    }
    // `~` marks an alias ("~anthropic/claude-sonnet-latest"), `:` a variant (":nitro").
    let model = model.trim_start_matches('~');
    match model.split(':').next().unwrap_or(model).split_once('/') {
        Some(("anthropic", _)) => true,
        Some(("qwen", name)) => OPENROUTER_QWEN.contains(&name),
        _ => false,
    }
}

/// Puts a cache breakpoint at the end of a message's text.
fn mark(message: &mut Value) {
    let content = &mut message["content"];
    if let Value::String(text) = content {
        if text.is_empty() {
            return; // an empty block cannot be cached
        }
        *content = json!([{ "type": "text", "text": text }]);
    }
    if let Some(last) = content
        .as_array_mut()
        .and_then(|parts| parts.iter_mut().rfind(|p| p["type"] == "text"))
    {
        last["cache_control"] = json!({ "type": "ephemeral" });
    }
}

/// Adds the note at the end of a user message.
fn append(message: &mut Value, note: &str) {
    match &mut message["content"] {
        Value::String(text) => {
            text.push_str("\n\n");
            text.push_str(note);
        }
        Value::Array(parts) => parts.push(json!({ "type": "text", "text": note })),
        _ => {}
    }
}

pub(crate) fn body(kind: ProviderKind, req: &ChatRequest) -> Value {
    let layout = lay_out(req);
    // Most providers cache the prefixes that repeat by themselves.
    let explicit = needs_breakpoints(kind, &req.model);
    let mut messages = Vec::with_capacity(layout.messages.len() + 1);
    if let Some(s) = &layout.system {
        let mut msg = json!({ "role": "system", "content": s });
        if explicit {
            mark(&mut msg);
        }
        messages.push(msg);
    }
    for (i, m) in layout.messages.iter().enumerate() {
        match m.role {
            Role::User => {
                // Tool results become `role: "tool"` messages, which must directly follow the
                // assistant message that made the calls.
                for p in &m.parts {
                    if let Part::ToolResult { call_id, content, .. } = p {
                        messages.push(json!({ "role": "tool", "tool_call_id": call_id, "content": content }));
                    }
                }
                let rest: Vec<&Part> = m
                    .parts
                    .iter()
                    .filter(|p| matches!(p, Part::Text { .. } | Part::Image { .. }))
                    .collect();
                if !rest.is_empty() {
                    let mut msg = json!({ "role": "user", "content": user_content(&rest) });
                    if let Some(note) = layout.note_for(i) {
                        // The conversation's next message repeats everything up to here.
                        if explicit && req.reuse_history {
                            mark(&mut msg);
                        }
                        append(&mut msg, note);
                    }
                    messages.push(msg);
                }
            }
            Role::Assistant => {
                let text = m.text_content();
                let calls: Vec<Value> = m
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        Part::ToolCall {
                            id, name, arguments, ..
                        } => Some(json!({
                            "id": id,
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": match arguments {
                                    Value::String(raw) => raw.clone(),
                                    v => v.to_string(),
                                },
                            }
                        })),
                        _ => None,
                    })
                    .collect();
                let mut msg = json!({ "role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) } });
                if kind == ProviderKind::Deepseek
                    && let Some(thought) = m.parts.iter().find_map(|p| match p {
                        Part::ToolCall { signature, .. } => signature.as_deref()?.strip_prefix(MARK),
                        _ => None,
                    })
                {
                    msg["reasoning_content"] = json!(thought);
                }
                if !calls.is_empty() {
                    msg["tool_calls"] = Value::Array(calls);
                }
                messages.push(msg);
            }
        }
    }
    // Inside a tool loop the next call repeats this one's messages: cache up to the last of them.
    if explicit
        && in_tool_loop(&layout.messages)
        && let Some(last) = messages.last_mut()
    {
        mark(last);
    }
    let mut b = json!({
        "model": req.model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    // OpenAI's current models take `max_completion_tokens`; compatible servers still expect `max_tokens`.
    if kind == ProviderKind::Openai {
        b["max_completion_tokens"] = json!(req.max_tokens);
    } else {
        b["max_tokens"] = json!(req.max_tokens);
    }
    if let Some(t) = req.temperature {
        b["temperature"] = json!(t);
    }
    // openrouter.ai/docs/use-cases/reasoning-tokens; ignored by the models that never think.
    if kind == ProviderKind::Openrouter {
        match req.thinking {
            _ if req.brief => b["reasoning"] = json!({ "effort": "none" }),
            Some(Level::On) => b["reasoning"] = json!({ "enabled": true }),
            Some(level) => b["reasoning"] = json!({ "effort": level.word() }),
            None => {}
        }
    }
    // vercel.com/docs/ai-gateway: the same field. Not every model that can be told not to think has "none" among its efforts.
    if kind == ProviderKind::Vercel {
        match req.thinking {
            _ if req.brief => b["reasoning"] = json!({ "enabled": false }),
            Some(Level::None) => b["reasoning"] = json!({ "enabled": false }),
            Some(Level::On) => b["reasoning"] = json!({ "enabled": true }),
            Some(level) => b["reasoning"] = json!({ "effort": level.word() }),
            None => {}
        }
    }
    if !req.tools.is_empty() {
        b["tools"] = Value::Array(
            req.tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": { "name": t.name, "description": t.description, "parameters": t.parameters }
                    })
                })
                .collect(),
        );
    }
    b
}

#[derive(Default)]
struct PendingCall {
    id: String,
    name: String,
    arguments: String,
}

/// Chat completion chunk decoder; tool-call fragments are keyed by their `index`.
#[derive(Default)]
pub(crate) struct ChunkDecoder {
    calls: BTreeMap<u64, PendingCall>,
    /// What it thought before its calls, for the service that wants it back with them.
    thought: Option<String>,
}

/// What starts the mark of a call made by DeepSeek: its own API refuses the results of a call without what the model
/// thought before it (api-docs.deepseek.com/guides/thinking_mode). It goes back there and to nobody else.
pub(crate) const MARK: &str = "deepseek:";
/// A longer thought does not go back.
const MAX_THOUGHT_BYTES: usize = 512 * 1024;

/// What a piece of an answer says of the model's thoughts: a field of its own, under one name or another, or the same
/// text in a list of details, or parts of the content (Mistral).
fn thought(delta: &Value) -> String {
    for name in ["reasoning_content", "reasoning"] {
        if let Some(text) = delta.get(name).and_then(Value::as_str).filter(|t| !t.is_empty()) {
            return text.to_owned();
        }
    }
    let list = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
    let mut said = String::new();
    for d in list(delta.get("reasoning_details")) {
        said.push_str(d["text"].as_str().or(d["summary"].as_str()).unwrap_or_default());
    }
    for part in list(delta.get("content")) {
        for t in list(part.get("thinking")) {
            said.push_str(t["text"].as_str().unwrap_or_default());
        }
    }
    said
}

/// What it says of the answer: words, or a list of parts among which some are thoughts.
fn words(delta: &Value) -> String {
    match delta.get("content") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter(|p| p["type"] == "text")
            .filter_map(|p| p["text"].as_str())
            .collect(),
        _ => String::new(),
    }
}

impl ChunkDecoder {
    fn of(kind: ProviderKind) -> Self {
        Self {
            thought: (kind == ProviderKind::Deepseek).then(String::new),
            ..Self::default()
        }
    }

    fn flush(&mut self) -> Vec<ChatEvent> {
        let mut before = self
            .thought
            .as_ref()
            .filter(|t| !t.is_empty() && t.len() <= MAX_THOUGHT_BYTES)
            .map(|t| format!("{MARK}{t}"));
        std::mem::take(&mut self.calls)
            .into_values()
            .filter(|c| !c.name.is_empty())
            .enumerate()
            .map(|(i, c)| ChatEvent::ToolCall {
                id: if c.id.is_empty() {
                    format!("call_{i}")
                } else {
                    c.id
                },
                name: c.name,
                arguments: parse_arguments(&c.arguments),
                signature: before.take(),
            })
            .collect()
    }
}

impl Decoder for ChunkDecoder {
    fn feed(&mut self, _event: Option<&str>, data: &str) -> Result<Vec<ChatEvent>, ProviderError> {
        if data.trim() == "[DONE]" {
            return Ok(vec![]);
        }
        let v: Value = serde_json::from_str(data)
            .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unexpected streaming payload"))?;
        if let Some(err) = v.get("error") {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("provider error");
            return Err(ProviderError::new(
                ErrorKind::Unavailable,
                msg.chars().take(300).collect::<String>(),
            ));
        }
        let mut out = Vec::new();
        if let Some(choice) = v.get("choices").and_then(|c| c.get(0)) {
            let delta = choice.get("delta").unwrap_or(&Value::Null);
            let thought = thought(delta);
            if !thought.is_empty() {
                if let Some(kept) = &mut self.thought {
                    kept.push_str(&thought);
                }
                out.push(ChatEvent::Thought(thought));
            }
            let text = words(delta);
            if !text.is_empty() {
                out.push(ChatEvent::Delta(text));
            }
            if let Some(calls) = choice.pointer("/delta/tool_calls").and_then(Value::as_array) {
                for c in calls {
                    let index = c.get("index").and_then(Value::as_u64).unwrap_or(0);
                    let entry = self.calls.entry(index).or_default();
                    if let Some(id) = c.get("id").and_then(Value::as_str) {
                        entry.id = id.to_string();
                    }
                    if let Some(name) = c.pointer("/function/name").and_then(Value::as_str) {
                        entry.name.push_str(name);
                    }
                    if let Some(args) = c.pointer("/function/arguments").and_then(Value::as_str) {
                        if entry.arguments.len() + args.len() > MAX_TOOL_ARGUMENT_BYTES {
                            return Err(ProviderError::new(
                                ErrorKind::Protocol,
                                "tool call arguments are too large",
                            ));
                        }
                        entry.arguments.push_str(args);
                    }
                }
            }
            if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                out.extend(self.flush());
                out.push(ChatEvent::Done {
                    finish_reason: Some(reason.to_string()),
                });
            }
        }
        if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
            out.push(ChatEvent::Usage(Usage {
                input_tokens: u.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0),
                output_tokens: u.get("completion_tokens").and_then(Value::as_u64).unwrap_or(0),
                cached_input_tokens: u
                    .pointer("/prompt_tokens_details/cached_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                // Reported (and included in `prompt_tokens`) only where writes have a price.
                cache_write_input_tokens: u
                    .pointer("/prompt_tokens_details/cache_write_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                reasoning_tokens: u
                    .pointer("/completion_tokens_details/reasoning_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            }));
            out.extend(said_cost(u).map(|usd_micros| ChatEvent::Cost { usd_micros }));
        }
        Ok(out)
    }

    fn finish(&mut self) -> Vec<ChatEvent> {
        self.flush()
    }
}

/// What OpenRouter says a call cost, in dollars (`usage.cost`); with a key of one's own at the model's
/// provider, that is OpenRouter's fee only, and the provider's part is beside it. Rounded up.
/// openrouter.ai/docs/guides/guides/usage-accounting
fn said_cost(usage: &Value) -> Option<i64> {
    let mut usd = usage.get("cost").and_then(Value::as_f64)?;
    if usage.get("is_byok").and_then(Value::as_bool) == Some(true) {
        usd += usage
            .pointer("/cost_details/upstream_inference_cost")
            .and_then(Value::as_f64)?;
    }
    (usd.is_finite() && (0.0..=1e6).contains(&usd)).then(|| (usd * 1e6).ceil() as i64)
}

impl ChatProvider for OpenAiCompatible {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            if self.responds() {
                let answer = http::stream_sse(
                    &self.endpoint,
                    self.endpoint.join("responses")?,
                    self.headers()?,
                    responses::body(&req, By::Key),
                    self.key.clone(),
                    Box::new(ResponsesDecoder::new(By::Key)),
                )
                .await;
                match answer {
                    // An old model that only has the older API: OpenAI names it.
                    Err(e) if e.message.contains("v1/chat/completions") => {}
                    other => return other,
                }
            }
            let url = self.endpoint.join("chat/completions")?;
            let headers = self.chat_headers(&req)?;
            let send = |body: Value| {
                http::stream_sse(
                    &self.endpoint,
                    url.clone(),
                    headers.clone(),
                    body,
                    self.key.clone(),
                    Box::new(ChunkDecoder::of(self.kind)),
                )
            };
            let mut body = body(self.kind, &req);
            match send(body.clone()).await {
                // Some models always think, and refuse at once to be asked not to: asked again, once, without it.
                Err(e) if e.kind == ErrorKind::BadRequest && req.brief && body.get("reasoning").is_some() => {
                    if let Some(fields) = body.as_object_mut() {
                        fields.remove("reasoning");
                    }
                    send(body).await
                }
                other => other,
            }
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            // OpenRouter only lists the models that write unless asked for all of them.
            let path = match self.kind {
                ProviderKind::Openrouter => "models?output_modalities=all",
                _ => "models",
            };
            let v = http::get_json(&self.endpoint, path, self.headers()?, &self.key)
                .await
                .map_err(refused_list)?;
            let mut models = parse_models(self.kind, &v);
            for path in self.other_lists() {
                // Without them the models that write are still there.
                let v = match http::get_json(&self.endpoint, path, self.headers()?, &self.key).await {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::info!(list = path, error = e.kind.code(), "models not listed");
                        continue;
                    }
                };
                for m in parse_models(self.kind, &v) {
                    match models.iter_mut().find(|known| known.id == m.id) {
                        Some(known) => *known = m,
                        None => models.push(m),
                    }
                }
            }
            let made = match self.kind {
                ProviderKind::Venice => media::venice::models(&self.wire()?).await,
                kind => Ok(media::shelf::models(kind)),
            };
            match made {
                Ok(made) => {
                    models.retain(|m| made.iter().all(|k| k.id != m.id));
                    models.extend(made);
                }
                Err(e) => tracing::info!(error = e.kind.code(), "models that create not listed"),
            }
            models.sort_by(|a, b| a.id.cmp(&b.id));
            Ok(models)
        })
    }

    fn check_key(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            let models = self.models().await?;
            if self.kind.key_test() == KeyTest::Models {
                return Ok(models);
            }
            // Real models: some gateways look for the model before they read the key, and list some they
            // no longer have. "Not found" says nothing about the key, so the next one is asked.
            let ids = models
                .iter()
                .filter(|m| m.uses().contains(&ModelUse::Chat))
                .map(|m| m.id.as_str())
                .take(KEY_TEST_MODELS);
            for model in ids {
                let empty = json!({ "model": model, "messages": [], "max_tokens": 1 });
                let answer = http::post_json(
                    &self.endpoint,
                    "chat/completions",
                    self.headers()?,
                    &empty,
                    &self.key,
                    SHORT_TIMEOUT,
                )
                .await;
                match answer {
                    Err(e) if e.kind == ErrorKind::ModelNotFound => {}
                    // It read the key, then missed the message.
                    Err(e) if matches!(e.kind, ErrorKind::BadRequest | ErrorKind::RateLimited) => break,
                    Err(e) => return Err(e),
                    Ok(_) => break,
                }
            }
            Ok(models)
        })
    }

    fn embed(&self, req: EmbedRequest) -> BoxFuture<'_, Result<Embeddings, ProviderError>> {
        Box::pin(async move {
            let body = json!({ "model": req.model, "input": req.inputs, "encoding_format": "float" });
            let v = http::post_json(
                &self.endpoint,
                "embeddings",
                self.headers()?,
                &body,
                &self.key,
                SHORT_TIMEOUT,
            )
            .await?;
            parse_embeddings(&v)
        })
    }

    fn transcribe(&self, req: TranscribeRequest) -> BoxFuture<'_, Result<Transcript, ProviderError>> {
        Box::pin(async move {
            let url = self.endpoint.join("audio/transcriptions")?;
            let client = self.endpoint.client(&url, self.endpoint.patience).await?;
            let file = multipart::Part::bytes(req.audio)
                .file_name(format!("audio.{}", http::audio_extension(&req.mime)))
                .mime_str(&req.mime)
                .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "invalid audio type"))?;
            let model = in_service(self.kind, &req.model).to_owned();
            // The newer model takes a list, and refuses the older field.
            let language = if model == "gpt-transcribe" {
                "languages[]"
            } else {
                "language"
            };
            let mut form = multipart::Form::new()
                .text("model", model)
                .text("response_format", "json")
                .part("file", file);
            if let Some(lang) = req.language.filter(|l| l.len() <= 16) {
                form = form.text(language, lang);
            }
            let v = http::send_json(
                &self.endpoint,
                client.post(url).headers(self.headers()?).multipart(form),
                &self.key,
            )
            .await?;
            let text = v
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "no transcript in the answer"))?;
            Ok(Transcript {
                text: text.trim().to_string(),
            })
        })
    }

    fn voices(&self) -> BoxFuture<'_, Result<Vec<Voice>, ProviderError>> {
        // Compatible servers have voices of their own, and no common way to list them.
        let known: &[&str] = if self.kind == ProviderKind::Openai {
            &VOICES
        } else {
            &[]
        };
        Box::pin(async move {
            Ok(known
                .iter()
                .map(|id| Voice {
                    id: (*id).to_owned(),
                    name: id[..1].to_uppercase() + &id[1..],
                    description: None,
                })
                .collect())
        })
    }

    fn speak(&self, req: SpeechRequest) -> BoxFuture<'_, Result<Speech, ProviderError>> {
        Box::pin(async move {
            let model = in_service(self.kind, &req.model);
            if retired::reads_in_chat(model) {
                let v = http::post_json(
                    &self.endpoint,
                    "chat/completions",
                    self.headers()?,
                    &retired::request(model, &req.text, &req.voice),
                    &self.key,
                    self.endpoint.patience,
                )
                .await?;
                return Ok(Speech {
                    mime: "audio/mpeg".into(),
                    audio: retired::spoken(&v)?,
                });
            }
            let body =
                json!({ "model": model, "input": req.text, "voice": req.voice, "response_format": "mp3" });
            let (mime, audio) = http::post_for_bytes(
                &self.endpoint,
                "audio/speech",
                self.headers()?,
                &body,
                &self.key,
                crate::MAX_AUDIO_BYTES,
            )
            .await?;
            let mime = if mime.starts_with("audio/") {
                mime
            } else {
                "audio/mpeg".into()
            };
            Ok(Speech { mime, audio })
        })
    }

    fn create(&self, req: CreateRequest) -> BoxFuture<'_, Result<Started, ProviderError>> {
        Box::pin(async move { media::create(&self.wire()?, &req).await })
    }

    fn follow<'a>(&'a self, task: &'a Task) -> BoxFuture<'a, Result<Progress, ProviderError>> {
        Box::pin(async move { media::follow(&self.wire()?, task).await })
    }

    fn open<'a>(
        &'a self,
        url: &'a str,
        with_key: bool,
    ) -> BoxFuture<'a, Result<reqwest::Response, ProviderError>> {
        Box::pin(async move { media::open(&self.wire()?, url, with_key, media::DOWNLOAD_TIMEOUT).await })
    }
}

/// A list of models is asked without any parameter: "bad request" can only be about the key
/// (xAI answers 400 to a wrong one).
fn refused_list(e: ProviderError) -> ProviderError {
    match e.kind {
        ErrorKind::BadRequest => ProviderError::new(ErrorKind::Auth, e.message),
        _ => e,
    }
}

fn context_window(m: &Value) -> Option<u64> {
    const NAMES: [&str; 6] = [
        "/context_length",
        "/context_window",
        "/limit/context",
        "/metadata/context_length",
        "/context_size",
        "/max_context_length",
    ];
    let said = NAMES
        .iter()
        .find_map(|p| m.pointer(p).and_then(Value::as_u64))
        .filter(|n| *n > 0);
    // Hugging Face sends a request to any of the services that run the model: the smallest holds.
    said.or_else(|| {
        m.get("providers")?
            .as_array()?
            .iter()
            .filter_map(|p| p.get("context_length").and_then(Value::as_u64))
            .filter(|n| *n > 0)
            .min()
    })
}

/// The models of a list that can be used for something here: `{"data": [...]}`, `{"models": [...]}`
/// (xAI's own lists), or the bare array of Together.
fn parse_models(kind: ProviderKind, v: &Value) -> Vec<ModelInfo> {
    let listed = v.get("data").or_else(|| v.get("models")).unwrap_or(v).as_array();
    let mut models: Vec<ModelInfo> = listed
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let uses = kind.usable(uses::of_listed(m));
            let id = m.get("id")?.as_str()?;
            // Nobody is offered a model that is about to end.
            if uses.is_empty() || in_service(kind, id) != id {
                return None;
            }
            Some(ModelInfo {
                id: id.to_string(),
                display_name: ["name", "display_name"]
                    .iter()
                    .find_map(|k| m.get(k).and_then(Value::as_str))
                    .map(str::to_string),
                context_window: context_window(m),
                uses,
                sees: uses::sees_listed(m),
                ends: uses::ends_listed(m),
                // Mistral.
                instead: m
                    .get("deprecation_replacement_model")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                thinking: crate::thinking::listed(kind, m),
            })
        })
        .collect();
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models
}

pub(crate) fn parse_embeddings(v: &Value) -> Result<Embeddings, ProviderError> {
    let data = v
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "no embeddings in the answer"))?;
    let mut rows: Vec<(u64, Vec<f32>)> = Vec::with_capacity(data.len());
    for (i, d) in data.iter().enumerate() {
        let vector = d
            .get("embedding")
            .and_then(Value::as_array)
            .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "malformed embedding"))?
            .iter()
            .map(|x| x.as_f64().map(|f| f as f32))
            .collect::<Option<Vec<f32>>>()
            .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "malformed embedding"))?;
        let index = d.get("index").and_then(Value::as_u64).unwrap_or(i as u64);
        rows.push((index, vector));
    }
    rows.sort_by_key(|(i, _)| *i);
    let input = v
        .pointer("/usage/prompt_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Ok(Embeddings {
        vectors: rows.into_iter().map(|(_, v)| v).collect(),
        usage: Usage {
            input_tokens: input,
            ..Usage::default()
        },
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{ChatMessage, ToolSpec};

    fn feed(d: &mut ChunkDecoder, data: &str) -> Vec<ChatEvent> {
        d.feed(None, data).unwrap()
    }

    #[test]
    fn openrouter_is_told_the_project_and_nothing_else() {
        let sent = |kind, names_app, site: Option<&'static str>| {
            let p = OpenAiCompatible::new(ProviderConfig {
                kind,
                base_url: None,
                api_key: Some(Zeroizing::new("sk-test".into())),
                allow_private: false,
                token: None,
                mask: None,
                names_app,
                out: None,
            })
            .unwrap();
            let mut h = p.headers().unwrap();
            if h.contains_key("x-openrouter-title") {
                attribution(&mut h, site);
            }
            let mut names: Vec<String> = h.keys().map(ToString::to_string).collect();
            names.sort();
            (names, h)
        };
        let site = Some("https://project.example");
        let (names, h) = sent(ProviderKind::Openrouter, true, site);
        assert_eq!(
            names,
            [
                "authorization",
                "referer",
                "x-openrouter-categories",
                "x-openrouter-title"
            ]
        );
        assert_eq!(h["referer"], "https://project.example");
        assert_eq!(h["x-openrouter-title"], "Bragnan");
        assert_eq!(h["x-openrouter-categories"], "personal-agent");
        // Turned off, or another service: not a word of it.
        assert_eq!(sent(ProviderKind::Openrouter, false, site).0, ["authorization"]);
        assert_eq!(sent(ProviderKind::Mistral, true, site).0, ["authorization"]);
        // Nothing that would make a page for a build of one's own.
        let mut own = header::HeaderMap::new();
        attribution(&mut own, Some(" "));
        assert_eq!(own.len(), 1);
    }

    #[test]
    fn parses_deltas_usage_and_done() {
        let mut d = ChunkDecoder::default();
        let e = feed(
            &mut d,
            r#"{"choices":[{"delta":{"content":"Hel"},"finish_reason":null}]}"#,
        );
        assert_eq!(e, vec![ChatEvent::Delta("Hel".into())]);
        let e = feed(&mut d, r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#);
        assert_eq!(
            e,
            vec![ChatEvent::Done {
                finish_reason: Some("stop".into())
            }]
        );
        let e = feed(
            &mut d,
            r#"{"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":4},"completion_tokens_details":{"reasoning_tokens":1}}}"#,
        );
        assert_eq!(
            e,
            vec![ChatEvent::Usage(Usage {
                input_tokens: 12,
                output_tokens: 3,
                cached_input_tokens: 4,
                cache_write_input_tokens: 0,
                reasoning_tokens: 1
            })]
        );
        assert!(feed(&mut d, "[DONE]").is_empty());
        assert!(d.feed(None, "{not json").is_err());
        assert!(d.feed(None, r#"{"error":{"message":"overloaded"}}"#).is_err());
    }

    #[test]
    fn reads_cache_writes_when_the_provider_reports_them() {
        let e = feed(
            &mut ChunkDecoder::default(),
            r#"{"choices":[],"usage":{"prompt_tokens":10339,"completion_tokens":60,"prompt_tokens_details":{"cached_tokens":8000,"cache_write_tokens":2300}}}"#,
        );
        assert_eq!(
            e,
            vec![ChatEvent::Usage(Usage {
                input_tokens: 10339,
                output_tokens: 60,
                cached_input_tokens: 8000,
                cache_write_input_tokens: 2300,
                reasoning_tokens: 0
            })]
        );
    }

    #[test]
    fn assembles_streamed_tool_calls() {
        let mut d = ChunkDecoder::default();
        feed(
            &mut d,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"get_weather","arguments":""}}]}}]}"#,
        );
        feed(
            &mut d,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"city\":"}}]}}]}"#,
        );
        feed(
            &mut d,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"call_b","function":{"name":"now","arguments":"{}"}}]}}]}"#,
        );
        feed(
            &mut d,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"Paris\"}"}}]}}]}"#,
        );
        let e = feed(
            &mut d,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        );
        assert_eq!(
            e,
            vec![
                ChatEvent::ToolCall {
                    id: "call_a".into(),
                    name: "get_weather".into(),
                    arguments: json!({"city": "Paris"}),
                    signature: None
                },
                ChatEvent::ToolCall {
                    id: "call_b".into(),
                    name: "now".into(),
                    arguments: json!({}),
                    signature: None
                },
                ChatEvent::Done {
                    finish_reason: Some("tool_calls".into())
                },
            ]
        );
    }

    #[test]
    fn request_body_maps_images_tools_and_results() {
        let req = ChatRequest {
            model: "gpt-test".into(),
            system: Some("sys".into()),
            context: None,
            reuse_history: false,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages: vec![
                ChatMessage {
                    role: Role::User,
                    parts: vec![
                        Part::Text {
                            text: "What is this?".into(),
                        },
                        Part::Image {
                            mime: "image/png".into(),
                            data: "QUJD".into(),
                        },
                    ],
                },
                ChatMessage {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        id: "c1".into(),
                        name: "lookup".into(),
                        arguments: json!({"q": "x"}),
                        signature: None,
                    }],
                },
                ChatMessage {
                    role: Role::User,
                    parts: vec![Part::ToolResult {
                        call_id: "c1".into(),
                        name: "lookup".into(),
                        content: "found".into(),
                        is_error: false,
                    }],
                },
            ],
            max_tokens: 100,
            temperature: None,
            tools: vec![ToolSpec {
                name: "lookup".into(),
                description: "Look up".into(),
                parameters: json!({"type": "object", "properties": {"q": {"type": "string"}}}),
            }],
        };
        let b = body(ProviderKind::Openai, &req);
        assert_eq!(b["max_completion_tokens"], 100);
        assert!(b.get("max_tokens").is_none());
        assert_eq!(
            b["messages"][1]["content"][1]["image_url"]["url"],
            "data:image/png;base64,QUJD"
        );
        assert_eq!(b["messages"][2]["content"], Value::Null);
        assert_eq!(
            b["messages"][2]["tool_calls"][0]["function"]["arguments"],
            r#"{"q":"x"}"#
        );
        assert_eq!(
            b["messages"][3],
            json!({"role": "tool", "tool_call_id": "c1", "content": "found"})
        );
        assert_eq!(b["tools"][0]["function"]["name"], "lookup");
        assert_eq!(body(ProviderKind::Mistral, &req)["max_tokens"], 100);
    }

    #[test]
    fn what_it_thinks_is_told_apart_from_what_it_says() {
        let mut d = ChunkDecoder::default();
        let mut feed = |delta: Value| {
            d.feed(None, &json!({ "choices": [{ "delta": delta }] }).to_string())
                .unwrap()
        };
        let thought = |t: &str| vec![ChatEvent::Thought(t.into())];
        // DeepSeek, xAI and llama.cpp; Groq and Ollama; Vercel and OpenRouter, that say it twice.
        assert_eq!(
            feed(json!({ "content": null, "reasoning_content": "So" })),
            thought("So")
        );
        assert_eq!(feed(json!({ "content": "", "reasoning": "So" })), thought("So"));
        let twice =
            json!({ "reasoning": "So", "reasoning_details": [{ "type": "reasoning.text", "text": "So" }] });
        assert_eq!(feed(twice), thought("So"));
        let sealed = json!({ "reasoning_details": [{ "type": "reasoning.encrypted", "data": "x" }] });
        assert!(feed(sealed).is_empty());
        // Mistral.
        let parts = json!({ "content": [
            { "type": "thinking", "thinking": [{ "type": "text", "text": "So" }] },
            { "type": "text", "text": "Yes" },
        ] });
        assert_eq!(
            feed(parts),
            vec![ChatEvent::Thought("So".into()), ChatEvent::Delta("Yes".into())]
        );
    }

    #[test]
    fn deepseek_gets_back_what_it_thought_before_a_call_and_nobody_else_does() {
        let mut d = ChunkDecoder::of(ProviderKind::Deepseek);
        d.feed(
            None,
            r#"{"choices":[{"delta":{"reasoning_content":"The sky "}}]}"#,
        )
        .unwrap();
        d.feed(None, r#"{"choices":[{"delta":{"reasoning_content":"first."}}]}"#)
            .unwrap();
        let calls = d
            .feed(None, r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"sky","arguments":"{}"}},{"index":1,"id":"b","function":{"name":"sea","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}"#)
            .unwrap();
        let parts: Vec<Part> = calls
            .into_iter()
            .filter_map(|e| match e {
                ChatEvent::ToolCall {
                    id,
                    name,
                    arguments,
                    signature,
                } => Some(Part::ToolCall {
                    id,
                    name,
                    arguments,
                    signature,
                }),
                _ => None,
            })
            .collect();
        let req = ChatRequest {
            model: "deepseek-v4-flash".into(),
            system: None,
            context: None,
            reuse_history: false,
            brief: false,
            thinking: None,
            show_thoughts: true,
            session: None,
            messages: vec![ChatMessage {
                role: Role::Assistant,
                parts,
            }],
            max_tokens: 10,
            temperature: None,
            tools: vec![],
        };
        assert_eq!(
            body(ProviderKind::Deepseek, &req)["messages"][0]["reasoning_content"],
            "The sky first."
        );
        assert!(!body(ProviderKind::Vercel, &req).to_string().contains("sky first"));
        assert!(!crate::gemini::body(&req).to_string().contains("sky first"));
    }

    #[test]
    fn parses_embeddings_in_index_order() {
        let v = json!({"data": [{"index": 1, "embedding": [0.5, 1.0]}, {"index": 0, "embedding": [0.25, 0.0]}], "usage": {"prompt_tokens": 6}});
        let e = parse_embeddings(&v).unwrap();
        assert_eq!(e.vectors, vec![vec![0.25, 0.0], vec![0.5, 1.0]]);
        assert_eq!(e.usage.input_tokens, 6);
    }

    #[test]
    fn the_cost_openrouter_says_is_read() {
        assert_eq!(
            said_cost(&json!({ "cost": 0.0012341 })),
            Some(1_235),
            "rounded up"
        );
        assert_eq!(said_cost(&json!({ "cost": 0 })), Some(0));
        // With one's own key at the model's provider: the fee, and what that provider takes.
        let own =
            json!({ "cost": 0.001, "is_byok": true, "cost_details": { "upstream_inference_cost": 0.02 } });
        assert_eq!(said_cost(&own), Some(21_000));
        assert_eq!(said_cost(&json!({ "cost": 0.001, "is_byok": true })), None);
        assert_eq!(said_cost(&json!({ "prompt_tokens": 5 })), None);
        assert_eq!(said_cost(&json!({ "cost": -1 })), None);
    }
}
