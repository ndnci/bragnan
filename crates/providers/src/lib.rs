//! Model providers (ADR-0007 for the fake provider).
//!
//! A [`ChatProvider`] turns a [`ChatRequest`] into a stream of [`ChatEvent`]s (text deltas, usage,
//! completion). Adapters speak each vendor's official HTTP API; all traffic goes through the
//! egress guard ([`bragnan_net`]). API keys live in [`zeroize::Zeroizing`] buffers and are only ever
//! sent in headers — never in URLs, logs or errors.

pub mod anthropic;
pub mod catalog;
pub mod fake;
pub mod gemini;
pub mod openai;
mod sse;

use std::pin::Pin;
use std::time::Duration;

use bragnan_net::{Policy, Url};
use futures_core::Stream;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

pub use catalog::{ProviderKind, catalog};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub system: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Input tokens served from the provider's prompt cache, when reported.
    pub cached_input_tokens: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    Delta(String),
    /// Usage as reported by the provider (may arrive once, at the end).
    Usage(Usage),
    Done {
        finish_reason: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
    pub context_window: Option<u64>,
}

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
}

impl ErrorKind {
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
        }
    }
}

/// Provider failure. `message` is safe to show to the user (no secrets, bounded length).
#[derive(Debug, Clone, thiserror::Error)]
#[error("{kind:?}: {message}")]
pub struct ProviderError {
    pub kind: ErrorKind,
    pub message: String,
}

impl ProviderError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// Maps an HTTP error response; the body is truncated and scrubbed of the key before use.
    pub(crate) fn from_status(status: u16, body: &str, key: Option<&str>) -> Self {
        let mut detail: String = body.chars().take(300).collect();
        if let Some(k) = key.filter(|k| k.len() >= 8) {
            detail = detail.replace(k, "[redacted]");
        }
        let detail = bragnan_core::redact::scrub_known_secrets(&detail, &[]);
        let kind = match status {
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

impl From<bragnan_net::NetError> for ProviderError {
    fn from(e: bragnan_net::NetError) -> Self {
        let kind = match e {
            bragnan_net::NetError::Unresolvable | bragnan_net::NetError::Client => ErrorKind::Network,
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
    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>>;
    /// Lists models (free call on every supported API; used for connectivity tests).
    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>>;
}

/// Connection settings for one configured provider.
pub struct ProviderConfig {
    pub kind: ProviderKind,
    /// Overrides the kind's default base URL (required for `openai_compatible`).
    pub base_url: Option<String>,
    pub api_key: Option<Zeroizing<String>>,
    /// Whether private/loopback destinations are allowed (administrator-approved local servers).
    pub allow_private: bool,
}

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

pub(crate) struct Endpoint {
    pub base: Url,
    pub policy: Policy,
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
    Ok(Endpoint { base, policy })
}

/// Builds a provider. The fake provider is refused outside test/demo mode (ADR-0007).
pub fn build(
    cfg: ProviderConfig,
    mode: bragnan_core::config::Mode,
) -> Result<Box<dyn ChatProvider>, ProviderError> {
    if cfg.kind.requires_key() && cfg.api_key.as_ref().is_none_or(|k| k.trim().is_empty()) {
        return Err(ProviderError::new(
            ErrorKind::Auth,
            "an API key is required for this provider",
        ));
    }
    Ok(match cfg.kind {
        ProviderKind::Anthropic => Box::new(anthropic::Anthropic::new(cfg)?),
        ProviderKind::Gemini => Box::new(gemini::Gemini::new(cfg)?),
        ProviderKind::Fake => Box::new(fake::Fake::new(mode)?),
        _ => Box::new(openai::OpenAiCompatible::new(cfg)?),
    })
}
