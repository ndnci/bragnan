//! Model providers (ADR-0007 for the fake provider).
//!
//! A [`ChatProvider`] turns a [`ChatRequest`] (text, images, tool definitions and tool results) into
//! a stream of [`ChatEvent`]s (text deltas, complete tool calls, usage, completion). Providers that
//! support them also compute embeddings, transcribe audio and synthesize speech. What each provider
//! kind can do is declared in [`Capabilities`]; [`build`] wraps every adapter so that a request
//! needing a capability the provider lacks fails with [`ErrorKind::Unsupported`] before any network
//! call.
//!
//! Adapters speak each vendor's official HTTP API; all traffic goes through the egress guard
//! ([`bragnan_net`]). API keys live in [`zeroize::Zeroizing`] buffers and are only ever sent in
//! headers — never in URLs, logs or errors.

pub mod anthropic;
pub mod catalog;
pub mod chatgpt;
pub mod fake;
pub mod gemini;
mod http;
pub mod left;
mod masked;
pub mod media;
pub mod openai;
mod prompt;
mod responses;
mod retired;
mod sse;
mod studio;
pub mod talk;
#[cfg(feature = "testing")]
pub mod testing;
pub mod thinking;
pub mod uses;

pub use retired::in_service;

use std::pin::Pin;
use std::time::Duration;

use bragnan_net::way_out::{Out, client_by};
use bragnan_net::{Policy, Url};
use futures_core::Stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

pub use catalog::{Capabilities, ProviderKind, catalog};
pub use media::{CreateRequest, Progress, Started, Task};
pub use thinking::{CanThink, Level, Thinking, Thinks};
pub use uses::ModelUse;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// One piece of a message. Tool results travel in `User` messages (adapters translate them into
/// each vendor's shape, e.g. OpenAI `role: "tool"` messages).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    /// An image given inline, base64-encoded (standard alphabet, no data: prefix).
    Image {
        mime: String,
        data: String,
    },
    /// A tool call previously made by the model (replayed in the history).
    ToolCall {
        id: String,
        name: String,
        arguments: Value,
        /// Opaque provider token that must be sent back with the call (Gemini thought signatures, what a model of
        /// OpenAI thought before it).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    /// The outcome of a tool call, answered to the model.
    ToolResult {
        call_id: String,
        name: String,
        content: String,
        is_error: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub parts: Vec<Part>,
}

impl ChatMessage {
    pub fn text(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            parts: vec![Part::Text { text: text.into() }],
        }
    }

    /// The text parts joined (images, tool calls and results left out).
    pub fn text_content(&self) -> String {
        self.parts
            .iter()
            .filter_map(|p| match p {
                Part::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// A tool the model may call. `parameters` is a JSON Schema object describing the arguments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    /// Instructions that stay the same across calls (a cacheable prefix, with the tools).
    pub system: Option<String>,
    /// What changes per call (date, retrieved memory...). Adapters put it after the conversation,
    /// at the end of the latest request, so that it never breaks the provider's prompt cache
    /// (see [`prompt`]).
    pub context: Option<String>,
    /// The next message of this conversation will most likely repeat this prefix (same tools,
    /// earlier turns): worth a cache write where writes are billed and must be asked for.
    pub reuse_history: bool,
    /// A word or a few are waited for, now: a model that thinks before it answers is asked not to, where
    /// the service has a way to say so. Its thoughts would use up the time and `max_tokens` before the answer.
    pub brief: bool,
    /// How much it thinks before it answers, when the person said it and the model takes it (ADR-0170).
    /// `brief` wins. One the service refuses is a wrong request: the caller asks again without it.
    pub thinking: Option<Level>,
    /// Somebody may read what it thinks (ADR-0236): the services that only show it when asked to are asked.
    /// Like `thinking`, a refusal is a wrong request.
    pub show_thoughts: bool,
    pub messages: Vec<ChatMessage>,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
    /// The conversation this belongs to, as an id that says nothing else: some gateways keep a
    /// conversation on one server, where its prompt cache is, and refuse a request without it.
    pub session: Option<String>,
    /// Tools offered for this turn (empty: plain chat).
    pub tools: Vec<ToolSpec>,
}

impl ChatRequest {
    fn has_images(&self) -> bool {
        self.messages
            .iter()
            .any(|m| m.parts.iter().any(|p| matches!(p, Part::Image { .. })))
    }

    fn uses_tools(&self) -> bool {
        !self.tools.is_empty()
            || self.messages.iter().any(|m| {
                m.parts
                    .iter()
                    .any(|p| matches!(p, Part::ToolCall { .. } | Part::ToolResult { .. }))
            })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Input tokens served from the provider's prompt cache, when reported.
    pub cached_input_tokens: u64,
    /// Input tokens written to the provider's prompt cache, when reported (part of `input_tokens`).
    pub cache_write_input_tokens: u64,
    /// Output tokens spent on hidden reasoning, when reported. Already included in
    /// `output_tokens` (they are billed as output).
    pub reasoning_tokens: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    Delta(String),
    /// A piece of what the model thinks before it says or does something, where its service shows it: for the
    /// person who watches (ADR-0236), never part of the answer nor sent back to a model.
    Thought(String),
    /// What the service says the call cost, in millionths of a US dollar, where it does.
    Cost {
        usd_micros: i64,
    },
    /// A complete tool call (streamed fragments are assembled by the adapter). `arguments` is the
    /// parsed JSON, or the raw string when the model produced invalid JSON (validation rejects it).
    ToolCall {
        id: String,
        name: String,
        arguments: Value,
        signature: Option<String>,
    },
    /// Usage as reported by the provider (may arrive once, at the end).
    Usage(Usage),
    Done {
        finish_reason: Option<String>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
    pub context_window: Option<u64>,
    /// What it is for. A list kept from before this was known has none: see [`uses::by_name`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<ModelUse>,
    /// Whether it sees the pictures it is sent, when the list says it ([`uses::sees_listed`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sees: Option<bool>,
    /// The day its service stops it (`2027-02-10`), when the list says it ([`uses::ends_listed`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    /// The model its service recommends in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<String>,
    /// How much it can be asked to think, when it is known (ADR-0170).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<Thinks>,
}

impl ModelInfo {
    /// What it is for, from its name when nothing else says it.
    pub fn uses(&self) -> Vec<ModelUse> {
        if self.uses.is_empty() {
            uses::by_name(&self.id)
        } else {
            self.uses.clone()
        }
    }
}

#[derive(Debug, Clone)]
pub struct EmbedRequest {
    pub model: String,
    pub inputs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Embeddings {
    /// One vector per input, in input order.
    pub vectors: Vec<Vec<f32>>,
    pub usage: Usage,
}

#[derive(Debug, Clone)]
pub struct TranscribeRequest {
    pub model: String,
    pub audio: Vec<u8>,
    /// e.g. `audio/webm`, `audio/wav`, `audio/mpeg`.
    pub mime: String,
    /// BCP 47 / ISO 639-1 hint, when known.
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transcript {
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct SpeechRequest {
    pub model: String,
    pub text: String,
    pub voice: String,
}

/// A voice a provider reads with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    /// What [`SpeechRequest::voice`] takes.
    pub id: String,
    pub name: String,
    /// In the provider's own words.
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    pub mime: String,
    pub audio: Vec<u8>,
}

/// Limits applied before any network call.
pub const MAX_EMBED_INPUTS: usize = 256;
pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_SPEECH_CHARS: usize = 4096;
pub const MAX_IMAGE_BASE64_BYTES: usize = 20 * 1024 * 1024;
/// Cap on the arguments of one streamed tool call.
pub const MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// Invalid or revoked credentials.
    Auth,
    RateLimited,
    /// Quota/billing exhausted at the provider.
    Quota,
    BadRequest,
    ModelNotFound,
    Unavailable,
    Network,
    /// The egress guard refused the destination.
    Blocked,
    /// The provider answered something we could not understand.
    Protocol,
    /// The provider kind does not offer this capability (tools, vision, embeddings, audio).
    Unsupported,
    /// This very model cannot use tools, whatever its provider can: it answers without them (ADR-0141).
    NoTools,
    /// This very model does not see pictures, whatever its provider can: it answers without them (ADR-0145).
    NoPictures,
    /// The way out the person chose for models let nothing through (ADR-0137).
    WayOut,
}

impl ErrorKind {
    /// Whether the same call may well work a moment later: the provider is busy, down or out of
    /// reach. Anything else (a refused key, a wrong request, a used up quota) fails again.
    pub fn passing(self) -> bool {
        matches!(
            self,
            ErrorKind::RateLimited | ErrorKind::Unavailable | ErrorKind::Network
        )
    }

    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Auth => "provider_auth_failed",
            ErrorKind::RateLimited => "provider_rate_limited",
            ErrorKind::Quota => "provider_quota_exceeded",
            ErrorKind::BadRequest => "provider_bad_request",
            ErrorKind::ModelNotFound => "provider_model_not_found",
            ErrorKind::Unavailable => "provider_unavailable",
            ErrorKind::Network => "provider_network_error",
            ErrorKind::Blocked => "provider_destination_blocked",
            ErrorKind::Protocol => "provider_protocol_error",
            ErrorKind::Unsupported => "provider_capability_unsupported",
            ErrorKind::NoTools => "provider_model_without_tools",
            ErrorKind::NoPictures => "provider_model_without_pictures",
            ErrorKind::WayOut => "provider_way_out",
        }
    }
}

/// Provider failure. `message` is safe to show to the user (no secrets, bounded length).
#[derive(Debug, Clone, thiserror::Error)]
#[error("{kind:?}: {message}")]
pub struct ProviderError {
    pub kind: ErrorKind,
    pub message: String,
    /// How long the provider asked to wait before another call.
    pub retry_after: Option<Duration>,
}

impl ProviderError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after: None,
        }
    }

    pub(crate) fn unsupported(kind: ProviderKind, what: &str) -> Self {
        Self::new(
            ErrorKind::Unsupported,
            format!("{} does not support {what}", kind.label()),
        )
    }

    /// Maps an HTTP error response; the body is truncated and scrubbed of the key before use.
    pub(crate) fn from_status(status: u16, body: &str, key: Option<&str>) -> Self {
        let mut detail: String = body.chars().take(300).collect();
        if let Some(k) = key.filter(|k| k.len() >= 8) {
            detail = detail.replace(k, "[redacted]");
        }
        let detail = bragnan_core::redact::scrub_known_secrets(&detail, &[]);
        let kind = match status {
            _ if refuses_tools(body) => ErrorKind::NoTools,
            _ if refuses_pictures(body) => ErrorKind::NoPictures,
            401 | 403 => ErrorKind::Auth,
            402 => ErrorKind::Quota,
            404 => ErrorKind::ModelNotFound,
            408 | 429 if body.contains("quota") || body.contains("insufficient") => ErrorKind::Quota,
            408 | 429 => ErrorKind::RateLimited,
            400..=499 => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Self::new(kind, format!("HTTP {status}: {detail}"))
    }
}

/// Whether an error says that the model cannot use tools. Nothing but the words tells it: each of these
/// is how one server says it, never a part of a sentence that could be about one wrong tool.
fn refuses_tools(body: &str) -> bool {
    const SAID: [&str; 7] = [
        // Ollama
        "does not support tools",
        // OpenRouter
        "no endpoints found that support tool use",
        // vLLM
        "requires --enable-auto-tool-choice",
        // llama.cpp
        "tools param requires --jinja",
        // Google, for its open models
        "function calling is not enabled for",
        // Groq
        "tool calling is not supported with this model",
        "does not support function calling",
    ];
    says(body, &SAID)
}

/// Whether an error says that the model does not see pictures. A server that says it otherwise is not
/// known here: a request refused with its pictures is then asked again without them all the same.
fn refuses_pictures(body: &str) -> bool {
    const SAID: [&str; 11] = [
        // OpenRouter
        "no endpoints found that support image input",
        // OpenAI
        "image_url is only supported by certain models",
        // Ollama
        "missing data required for image input",
        "does not support image",
        // vLLM
        "is not a multimodal model",
        "at most 0 image(s) may be provided",
        // llama.cpp
        "image input is not supported",
        // Mistral
        "image input is not enabled for this model",
        // Services that read the message as text alone
        "unknown variant image_url",
        "does not support vision",
        "model does not support multimodal",
    ];
    says(body, &SAID)
}

fn says(body: &str, words: &[&str]) -> bool {
    let body = body.replace('`', "").to_lowercase();
    words.iter().any(|said| body.contains(said))
}

impl From<bragnan_net::NetError> for ProviderError {
    fn from(e: bragnan_net::NetError) -> Self {
        let kind = match e {
            bragnan_net::NetError::Unresolvable | bragnan_net::NetError::Client => ErrorKind::Network,
            bragnan_net::NetError::WayOut(why) => {
                return Self::new(
                    ErrorKind::WayOut,
                    format!(
                        "{why}. Nothing was sent to the model directly instead: check it in My Bragnan → Ways out, \
                         or choose there that models go out by the server when it fails."
                    ),
                );
            }
            _ => ErrorKind::Blocked,
        };
        Self::new(kind, e.to_string())
    }
}

pub(crate) fn network_error(e: &bragnan_net::reqwest::Error) -> ProviderError {
    // reqwest errors may include the URL (never secrets: keys are sent in headers only).
    let kind = if e.is_timeout() {
        ErrorKind::Unavailable
    } else {
        ErrorKind::Network
    };
    let msg = if e.is_timeout() {
        "the provider did not answer in time"
    } else {
        "could not reach the provider"
    };
    ProviderError::new(kind, msg)
}

pub type ChatStream = Pin<Box<dyn Stream<Item = Result<ChatEvent, ProviderError>> + Send>>;
pub type BoxFuture<'a, T> = Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

pub trait ChatProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;

    fn capabilities(&self) -> Capabilities {
        self.kind().capabilities()
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>>;

    /// Lists models (a free call on every supported API).
    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>>;

    /// [`Self::models`], once sure that the key works: the connection test. Free as well.
    fn check_key(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        self.models()
    }

    fn embed(&self, _req: EmbedRequest) -> BoxFuture<'_, Result<Embeddings, ProviderError>> {
        let kind = self.kind();
        Box::pin(async move { Err(ProviderError::unsupported(kind, "embeddings")) })
    }

    fn transcribe(&self, _req: TranscribeRequest) -> BoxFuture<'_, Result<Transcript, ProviderError>> {
        let kind = self.kind();
        Box::pin(async move { Err(ProviderError::unsupported(kind, "transcription")) })
    }

    fn speak(&self, _req: SpeechRequest) -> BoxFuture<'_, Result<Speech, ProviderError>> {
        let kind = self.kind();
        Box::pin(async move { Err(ProviderError::unsupported(kind, "speech synthesis")) })
    }

    /// The voices it reads with; empty when the provider has no list of them.
    fn voices(&self) -> BoxFuture<'_, Result<Vec<Voice>, ProviderError>> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    /// Creates an image, a video, music, a sound effect or a spoken file (ADR-0086): at once, or
    /// as a task to [`follow`](Self::follow).
    fn create(&self, req: CreateRequest) -> BoxFuture<'_, Result<Started, ProviderError>> {
        let kind = self.kind();
        Box::pin(async move { Err(ProviderError::unsupported(kind, req.wish.model_use().as_str())) })
    }

    /// Where a task of [`create`](Self::create) is.
    fn follow<'a>(&'a self, _task: &'a Task) -> BoxFuture<'a, Result<Progress, ProviderError>> {
        let kind = self.kind();
        Box::pin(async move { Err(ProviderError::unsupported(kind, "following a creation")) })
    }

    /// Opens the address of a creation for reading ([`media::Source::Url`]).
    fn open<'a>(
        &'a self,
        _url: &'a str,
        _with_key: bool,
    ) -> BoxFuture<'a, Result<bragnan_net::reqwest::Response, ProviderError>> {
        let kind = self.kind();
        Box::pin(async move { Err(ProviderError::unsupported(kind, "creations at an address")) })
    }
}

/// Gives a bearer token for one request, renewed when it expires (a ChatGPT plan's sign-in,
/// ADR-0070). Never log what it returns.
pub type TokenSource =
    std::sync::Arc<dyn Fn() -> BoxFuture<'static, Result<Zeroizing<String>, ProviderError>> + Send + Sync>;

/// Connection settings for one configured provider.
pub struct ProviderConfig {
    pub kind: ProviderKind,
    /// Overrides the kind's default base URL (required for `openai_compatible`).
    pub base_url: Option<String>,
    pub api_key: Option<Zeroizing<String>>,
    /// Whether private/loopback destinations are allowed (administrator-approved local servers).
    pub allow_private: bool,
    /// Where a provider without a key gets its bearer token (a ChatGPT plan).
    pub token: Option<TokenSource>,
    /// Personal data is taken out of the conversations sent to it, and put back in its answers (ADR-0197).
    pub mask: Option<Mask>,
    /// OpenRouter is told that the request comes from Bragnan (ADR-0240). The other services are never told.
    pub names_app: bool,
    /// The way out its requests take (ADR-0137); never those to a private address.
    pub out: Option<Out>,
}

/// What to take out besides what is recognized by itself (addresses, numbers).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mask {
    /// Found whatever their capitals.
    pub words: Vec<String>,
    /// Found as they are written.
    pub names: Vec<String>,
}

/// How long one answer may take, from the request to its last byte.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
/// The same for a model on a computer of one's own: without a graphics card, loading it, reading a
/// long conversation or drawing takes minutes.
const OWN_REQUEST_TIMEOUT: Duration = Duration::from_secs(30 * 60);

pub(crate) struct Endpoint {
    pub base: Url,
    pub policy: Policy,
    pub patience: Duration,
    pub out: Option<Out>,
}

impl Endpoint {
    /// A client for one address of the service, by the way out if there is one.
    pub(crate) async fn client(
        &self,
        url: &Url,
        wait: Duration,
    ) -> Result<bragnan_net::reqwest::Client, ProviderError> {
        Ok(client_by(url, self.policy, wait, self.out.as_ref()).await?)
    }

    /// Why a request failed: the way out first, as the client only knows that nothing came through.
    pub(crate) fn failed(&self, e: &bragnan_net::reqwest::Error) -> ProviderError {
        match self.out.as_ref().and_then(Out::why) {
            Some(why) => bragnan_net::NetError::WayOut(why).into(),
            None => network_error(e),
        }
    }

    pub(crate) fn join(&self, path: &str) -> Result<Url, ProviderError> {
        self.base
            .join(path)
            .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "invalid base URL"))
    }
}

pub(crate) fn endpoint(cfg: &ProviderConfig) -> Result<Endpoint, ProviderError> {
    let raw = cfg
        .base_url
        .clone()
        .or_else(|| cfg.kind.default_base_url().map(str::to_string))
        .ok_or_else(|| {
            ProviderError::new(ErrorKind::BadRequest, "a base URL is required for this provider")
        })?;
    let mut base = bragnan_net::validate_url(&raw)?;
    if base.query().is_some() {
        return Err(ProviderError::new(
            ErrorKind::BadRequest,
            "the base URL must not contain a query string",
        ));
    }
    if !base.path().ends_with('/') {
        let p = format!("{}/", base.path());
        base.set_path(&p);
    }
    let policy = if cfg.allow_private {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    };
    let patience = if cfg.kind.is_local() {
        OWN_REQUEST_TIMEOUT
    } else {
        REQUEST_TIMEOUT
    };
    Ok(Endpoint {
        base,
        policy,
        patience,
        out: cfg.out.clone(),
    })
}

/// Builds a provider. The fake provider is refused outside test/demo mode (ADR-0007). The result
/// enforces the kind's [`Capabilities`] and the request limits before delegating to the adapter.
pub fn build(
    cfg: ProviderConfig,
    mode: bragnan_core::config::Mode,
) -> Result<Box<dyn ChatProvider>, ProviderError> {
    build_in(cfg, mode, bragnan_core::isolation::current())
}

/// [`build`] as if this process ran in `isolation`: in development and demo modes, only the
/// offline model runs outside the dev VM (ADR-0037).
pub fn build_in(
    mut cfg: ProviderConfig,
    mode: bragnan_core::config::Mode,
    isolation: bragnan_core::isolation::Isolation,
) -> Result<Box<dyn ChatProvider>, ProviderError> {
    if cfg.kind != ProviderKind::Fake && !bragnan_core::isolation::real_models_allowed(mode, isolation) {
        return Err(ProviderError::new(
            ErrorKind::Blocked,
            bragnan_core::isolation::REAL_MODELS_NEED_THE_VM,
        ));
    }
    if cfg.kind.requires_key() && cfg.api_key.as_ref().is_none_or(|k| k.trim().is_empty()) {
        return Err(ProviderError::new(
            ErrorKind::Auth,
            "an API key is required for this provider",
        ));
    }
    let mask = cfg.mask.take();
    let inner: Box<dyn ChatProvider> = match cfg.kind {
        ProviderKind::Chatgpt => Box::new(chatgpt::ChatgptPlan::new(cfg)?),
        ProviderKind::Anthropic => Box::new(anthropic::Anthropic::new(cfg)?),
        ProviderKind::Gemini => Box::new(gemini::Gemini::new(cfg)?),
        ProviderKind::Fake => Box::new(fake::Fake::new(mode)?),
        kind if !kind.thinks() => Box::new(studio::Studio::new(cfg)?),
        _ => Box::new(openai::OpenAiCompatible::new(cfg)?),
    };
    Ok(Box::new(Guarded { inner, mask }))
}

/// Capability and limit checks shared by every adapter.
struct Guarded {
    inner: Box<dyn ChatProvider>,
    mask: Option<Mask>,
}

fn require(ok: bool, kind: ProviderKind, what: &str) -> Result<(), ProviderError> {
    if ok {
        Ok(())
    } else {
        Err(ProviderError::unsupported(kind, what))
    }
}

fn check_chat(kind: ProviderKind, caps: Capabilities, req: &ChatRequest) -> Result<(), ProviderError> {
    if req.has_images() {
        require(caps.vision, kind, "images")?;
        let too_big = req
            .messages
            .iter()
            .flat_map(|m| &m.parts)
            .any(|p| matches!(p, Part::Image { data, .. } if data.len() > MAX_IMAGE_BASE64_BYTES));
        if too_big {
            return Err(ProviderError::new(ErrorKind::BadRequest, "an image is too large"));
        }
    }
    if req.uses_tools() {
        require(caps.tools, kind, "tools")?;
    }
    for t in &req.tools {
        let valid_name = !t.name.is_empty()
            && t.name.len() <= 64
            && t.name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !valid_name || !t.parameters.is_object() {
            return Err(ProviderError::new(
                ErrorKind::BadRequest,
                format!(
                    "invalid tool definition: {}",
                    t.name.chars().take(64).collect::<String>()
                ),
            ));
        }
    }
    Ok(())
}

impl ChatProvider for Guarded {
    fn kind(&self) -> ProviderKind {
        self.inner.kind()
    }

    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            require(self.capabilities().chat, self.kind(), "conversations")?;
            check_chat(self.kind(), self.capabilities(), &req)?;
            let Some(mask) = &self.mask else {
                return self.inner.chat(req).await;
            };
            let (req, aside) = masked::hide(req, mask);
            let answer = self.inner.chat(req).await.map_err(|e| masked::error(e, &aside))?;
            Ok(masked::show(answer, aside))
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        self.inner.models()
    }

    fn check_key(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        self.inner.check_key()
    }

    fn embed(&self, req: EmbedRequest) -> BoxFuture<'_, Result<Embeddings, ProviderError>> {
        Box::pin(async move {
            require(self.capabilities().embeddings, self.kind(), "embeddings")?;
            if req.inputs.is_empty() {
                return Ok(Embeddings {
                    vectors: vec![],
                    usage: Usage::default(),
                });
            }
            if req.inputs.len() > MAX_EMBED_INPUTS {
                return Err(ProviderError::new(
                    ErrorKind::BadRequest,
                    format!("at most {MAX_EMBED_INPUTS} inputs per embedding request"),
                ));
            }
            let n = req.inputs.len();
            let out = self.inner.embed(req).await?;
            if out.vectors.len() != n {
                return Err(ProviderError::new(
                    ErrorKind::Protocol,
                    "the provider returned a different number of embeddings than requested",
                ));
            }
            Ok(out)
        })
    }

    fn transcribe(&self, req: TranscribeRequest) -> BoxFuture<'_, Result<Transcript, ProviderError>> {
        Box::pin(async move {
            require(self.capabilities().transcription, self.kind(), "transcription")?;
            if req.audio.is_empty() || req.audio.len() > MAX_AUDIO_BYTES {
                return Err(ProviderError::new(
                    ErrorKind::BadRequest,
                    "the audio is empty or larger than 25 MB",
                ));
            }
            if !req.mime.starts_with("audio/") && req.mime != "video/webm" {
                return Err(ProviderError::new(ErrorKind::BadRequest, "not an audio file"));
            }
            self.inner.transcribe(req).await
        })
    }

    fn speak(&self, req: SpeechRequest) -> BoxFuture<'_, Result<Speech, ProviderError>> {
        Box::pin(async move {
            require(self.capabilities().speech, self.kind(), "speech synthesis")?;
            if req.text.trim().is_empty() || req.text.chars().count() > MAX_SPEECH_CHARS {
                return Err(ProviderError::new(
                    ErrorKind::BadRequest,
                    format!("the text must be 1 to {MAX_SPEECH_CHARS} characters"),
                ));
            }
            self.inner.speak(req).await
        })
    }

    fn voices(&self) -> BoxFuture<'_, Result<Vec<Voice>, ProviderError>> {
        self.inner.voices()
    }

    fn create(&self, req: CreateRequest) -> BoxFuture<'_, Result<Started, ProviderError>> {
        Box::pin(async move {
            let wanted = req.wish.model_use();
            require(
                media::makes(self.kind()).contains(&wanted),
                self.kind(),
                wanted.as_str(),
            )?;
            media::check(&req)?;
            self.inner.create(req).await
        })
    }

    fn follow<'a>(&'a self, task: &'a Task) -> BoxFuture<'a, Result<Progress, ProviderError>> {
        self.inner.follow(task)
    }

    fn open<'a>(
        &'a self,
        url: &'a str,
        with_key: bool,
    ) -> BoxFuture<'a, Result<bragnan_net::reqwest::Response, ProviderError>> {
        self.inner.open(url, with_key)
    }
}

/// Whether the mark of a call was made here for one service, which alone takes it back.
pub(crate) fn marked(signature: &str) -> bool {
    signature.starts_with(responses::MARK) || signature.starts_with(openai::MARK)
}

/// Parses tool-call arguments; invalid JSON is kept as a string so validation can explain it.
pub(crate) fn parse_arguments(raw: &str) -> Value {
    if raw.trim().is_empty() {
        return Value::Object(Default::default());
    }
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use bragnan_core::config::Mode;
    use serde_json::json;

    #[test]
    fn a_model_that_cannot_use_tools_says_so_in_its_own_words() {
        let kind = |status, body: &str| ProviderError::from_status(status, body, None).kind;
        for (status, body) in [
            (
                400,
                r#"{"error":{"message":"registry.ollama.ai/library/gemma:2b does not support tools"}}"#,
            ),
            (
                404,
                r#"{"error":{"message":"No endpoints found that support tool use. To learn more…","code":404}}"#,
            ),
            (
                400,
                r#"{"message":"\"auto\" tool choice requires --enable-auto-tool-choice and --tool-call-parser to be set"}"#,
            ),
            (
                500,
                r#"{"error":{"code":500,"message":"tools param requires --jinja flag"}}"#,
            ),
            (
                400,
                r#"{"error":{"message":"`tool calling` is not supported with this model"}}"#,
            ),
        ] {
            assert_eq!(kind(status, body), ErrorKind::NoTools, "{body}");
        }
        // One wrong tool, or a model that is not there, is something else.
        for (status, body, other) in [
            (
                400,
                "Invalid schema for function 'x': 'anyOf' is not supported in tools[0]",
                ErrorKind::BadRequest,
            ),
            (
                404,
                "No endpoints found for some/model.",
                ErrorKind::ModelNotFound,
            ),
        ] {
            assert_eq!(kind(status, body), other, "{body}");
        }
    }

    #[test]
    fn a_model_that_does_not_see_pictures_is_told_apart() {
        let kind = |status, body: &str| ProviderError::from_status(status, body, None).kind;
        for (status, body) in [
            // OpenRouter, as a person got it.
            (
                404,
                r#"{"error":{"message":"No endpoints found that support image input","code":404,"metadata":{"failed_routing_step":"Filter by Image Support"}}}"#,
            ),
            (
                400,
                "Invalid content type. image_url is only supported by certain models.",
            ),
            (
                400,
                r#"{"error":"this model is missing data required for image input"}"#,
            ),
            (
                400,
                r#"{"message":"At most 0 image(s) may be provided in one prompt."}"#,
            ),
            (422, "messages[0]: unknown variant `image_url`, expected `text`"),
            (
                500,
                r#"{"error":{"message":"image input is not supported - hint: provide the mmproj"}}"#,
            ),
        ] {
            assert_eq!(kind(status, body), ErrorKind::NoPictures, "{body}");
        }
        assert_eq!(kind(400, "Could not process image"), ErrorKind::BadRequest);
    }

    fn deepseek() -> Box<dyn ChatProvider> {
        build(
            ProviderConfig {
                kind: ProviderKind::Deepseek,
                base_url: None,
                api_key: Some(Zeroizing::new("sk-test-0123456789".into())),
                allow_private: false,
                token: None,
                mask: None,
                names_app: true,
                out: None,
            },
            Mode::Test,
        )
        .unwrap()
    }

    #[test]
    fn real_models_in_development_run_only_in_the_dev_vm() {
        use bragnan_core::isolation::Isolation;
        let real = || ProviderConfig {
            kind: ProviderKind::Openai,
            base_url: None,
            api_key: Some(Zeroizing::new("sk-test-0123456789".into())),
            allow_private: false,
            token: None,
            mask: None,
            names_app: true,
            out: None,
        };
        let fake = || ProviderConfig {
            kind: ProviderKind::Fake,
            base_url: None,
            api_key: None,
            allow_private: false,
            token: None,
            mask: None,
            names_app: true,
            out: None,
        };
        for mode in [Mode::Development, Mode::Demo] {
            let e = build_in(real(), mode, Isolation::Host).err().unwrap();
            assert_eq!(e.kind, ErrorKind::Blocked);
            assert!(e.to_string().contains("make dev-vm"), "{e}");
            assert!(build_in(real(), mode, Isolation::Vm).is_ok());
        }
        assert!(build_in(fake(), Mode::Demo, Isolation::Host).is_ok());
        for mode in [Mode::Production, Mode::Test] {
            assert!(build_in(real(), mode, Isolation::Host).is_ok());
        }
        let listed = catalog::catalog_in(Mode::Demo, Isolation::Host);
        assert!(
            listed
                .iter()
                .all(|c| (c.kind == ProviderKind::Fake) == c.unavailable.is_none())
        );
        assert!(
            catalog::catalog_in(Mode::Demo, Isolation::Vm)
                .iter()
                .all(|c| c.unavailable.is_none())
        );
        assert!(
            catalog::catalog_in(Mode::Production, Isolation::Host)
                .iter()
                .all(|c| c.unavailable.is_none())
        );
    }

    #[tokio::test]
    async fn unsupported_capabilities_fail_before_any_request() {
        let p = deepseek();
        let e = p
            .embed(EmbedRequest {
                model: "x".into(),
                inputs: vec!["a".into()],
            })
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unsupported);
        assert_eq!(e.kind.code(), "provider_capability_unsupported");
        let e = p
            .speak(SpeechRequest {
                model: "x".into(),
                text: "hi".into(),
                voice: "alloy".into(),
            })
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unsupported);
    }

    #[tokio::test]
    async fn invalid_tool_definitions_are_refused() {
        let p = deepseek();
        let req = ChatRequest {
            model: "deepseek-chat".into(),
            system: None,
            context: None,
            reuse_history: false,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages: vec![ChatMessage::text(Role::User, "hi")],
            max_tokens: 10,
            temperature: None,
            tools: vec![ToolSpec {
                name: "bad name; rm".into(),
                description: "x".into(),
                parameters: json!({"type": "object"}),
            }],
        };
        assert_eq!(p.chat(req).await.err().unwrap().kind, ErrorKind::BadRequest);
    }

    #[test]
    fn arguments_keep_invalid_json_for_validation() {
        assert_eq!(parse_arguments(""), json!({}));
        assert_eq!(parse_arguments(r#"{"a":1}"#), json!({"a": 1}));
        assert_eq!(parse_arguments("{oops"), json!("{oops"));
    }
}
