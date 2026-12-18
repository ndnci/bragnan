//! Supported provider kinds and their defaults. Models are fetched live from each provider
//! (`ChatProvider::models`); nothing here claims prices or model lists.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Openai,
    Anthropic,
    Gemini,
    Deepseek,
    Mistral,
    Openrouter,
    /// Any server implementing the OpenAI chat completions API (vLLM, LM Studio, LiteLLM, ...).
    OpenaiCompatible,
    /// A person's ChatGPT plan, through their ChatGPT sign-in (ADR-0070): no key.
    Chatgpt,
    Ollama,
    /// Deterministic offline provider, only available in test/demo mode.
    Fake,
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 10] = [
        ProviderKind::Openai,
        ProviderKind::Anthropic,
        ProviderKind::Gemini,
        ProviderKind::Deepseek,
        ProviderKind::Mistral,
        ProviderKind::Openrouter,
        ProviderKind::OpenaiCompatible,
        ProviderKind::Chatgpt,
        ProviderKind::Ollama,
        ProviderKind::Fake,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Openai => "openai",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::Gemini => "gemini",
            ProviderKind::Deepseek => "deepseek",
            ProviderKind::Mistral => "mistral",
            ProviderKind::Openrouter => "openrouter",
            ProviderKind::OpenaiCompatible => "openai_compatible",
            ProviderKind::Chatgpt => "chatgpt",
            ProviderKind::Ollama => "ollama",
            ProviderKind::Fake => "fake",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            ProviderKind::Openai => "OpenAI",
            ProviderKind::Anthropic => "Anthropic",
            ProviderKind::Gemini => "Google Gemini",
            ProviderKind::Deepseek => "DeepSeek",
            ProviderKind::Mistral => "Mistral AI",
            ProviderKind::Openrouter => "OpenRouter",
            ProviderKind::OpenaiCompatible => "OpenAI-compatible server",
            ProviderKind::Chatgpt => "ChatGPT plan",
            ProviderKind::Ollama => "Ollama (local)",
            ProviderKind::Fake => "Offline test model",
        }
    }

    pub fn default_base_url(self) -> Option<&'static str> {
        match self {
            ProviderKind::Openai | ProviderKind::Chatgpt => Some("https://api.openai.com/v1/"),
            ProviderKind::Anthropic => Some("https://api.anthropic.com/v1/"),
            ProviderKind::Gemini => Some("https://generativelanguage.googleapis.com/v1beta/"),
            ProviderKind::Deepseek => Some("https://api.deepseek.com/v1/"),
            ProviderKind::Mistral => Some("https://api.mistral.ai/v1/"),
            ProviderKind::Openrouter => Some("https://openrouter.ai/api/v1/"),
            ProviderKind::Ollama => Some("http://127.0.0.1:11434/v1/"),
            ProviderKind::OpenaiCompatible | ProviderKind::Fake => None,
        }
    }

    pub fn requires_key(self) -> bool {
        !matches!(
            self,
            ProviderKind::Ollama
                | ProviderKind::OpenaiCompatible
                | ProviderKind::Fake
                | ProviderKind::Chatgpt
        )
    }

    /// Connected by signing in at the service rather than by pasting a key: `chatgpt` (the only
    /// way) or `openrouter` (a key OpenRouter makes, or one pasted) (ADR-0070).
    pub fn sign_in(self) -> Option<&'static str> {
        match self {
            ProviderKind::Chatgpt => Some("chatgpt"),
            ProviderKind::Openrouter => Some("openrouter"),
            _ => None,
        }
    }

    /// Whether the base URL may be changed by the user.
    pub fn custom_base_url(self) -> bool {
        matches!(self, ProviderKind::OpenaiCompatible | ProviderKind::Ollama)
    }

    /// The vendor's page where an API key is made, for the "get a key" step of the setup guide.
    pub fn key_url(self) -> Option<&'static str> {
        match self {
            ProviderKind::Openai => Some("https://platform.openai.com/api-keys"),
            ProviderKind::Anthropic => Some("https://platform.claude.com/settings/keys"),
            ProviderKind::Gemini => Some("https://aistudio.google.com/apikey"),
            ProviderKind::Deepseek => Some("https://platform.deepseek.com/api_keys"),
            ProviderKind::Mistral => Some("https://console.mistral.ai/api-keys"),
            ProviderKind::Openrouter => Some("https://openrouter.ai/settings/keys"),
            ProviderKind::Ollama
            | ProviderKind::OpenaiCompatible
            | ProviderKind::Fake
            | ProviderKind::Chatgpt => None,
        }
    }

    /// Runs on the user's own machine/network (private mode compatible).
    pub fn is_local(self) -> bool {
        matches!(self, ProviderKind::Ollama | ProviderKind::Fake)
    }

    /// What the vendor's official API offers through this adapter. For generic OpenAI-compatible
    /// servers every endpoint of that protocol is attempted; the server reports what it lacks.
    pub fn capabilities(self) -> Capabilities {
        let chat = Capabilities {
            chat: true,
            streaming: true,
            tools: true,
            ..Capabilities::default()
        };
        match self {
            ProviderKind::Openai | ProviderKind::OpenaiCompatible | ProviderKind::Fake => Capabilities {
                vision: true,
                embeddings: true,
                transcription: true,
                speech: true,
                ..chat
            },
            ProviderKind::Anthropic | ProviderKind::Openrouter | ProviderKind::Chatgpt => {
                Capabilities { vision: true, ..chat }
            }
            // Gemini transcribes audio through generateContent with inline audio.
            ProviderKind::Gemini => Capabilities {
                vision: true,
                embeddings: true,
                transcription: true,
                ..chat
            },
            ProviderKind::Mistral => Capabilities {
                vision: true,
                embeddings: true,
                transcription: true,
                ..chat
            },
            ProviderKind::Ollama => Capabilities {
                vision: true,
                embeddings: true,
                ..chat
            },
            ProviderKind::Deepseek => chat,
        }
    }
}

/// Features a provider kind offers. Individual models may still lack one (e.g. a text-only model
/// given an image): the provider's error is then reported as is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    pub chat: bool,
    pub streaming: bool,
    pub tools: bool,
    pub vision: bool,
    pub embeddings: bool,
    pub transcription: bool,
    pub speech: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogEntry {
    pub kind: ProviderKind,
    pub label: &'static str,
    pub requires_key: bool,
    pub custom_base_url: bool,
    pub default_base_url: Option<&'static str>,
    /// Where an API key is made, see [`ProviderKind::key_url`].
    pub key_url: Option<&'static str>,
    pub local: bool,
    pub capabilities: Capabilities,
    /// How it is connected without a key, see [`ProviderKind::sign_in`].
    pub sign_in: Option<&'static str>,
    /// Why this kind cannot be used here, when it cannot: `dev_vm_only` for real models in
    /// development on a workstation (ADR-0037). Listed anyway, so the UI can say why.
    pub unavailable: Option<&'static str>,
}

/// Provider kinds offered in the UI. The fake provider is listed only in test/demo mode.
pub fn catalog(mode: bragnan_core::config::Mode) -> Vec<CatalogEntry> {
    catalog_in(mode, bragnan_core::isolation::current())
}

/// [`catalog`] as if this process ran in `isolation`.
pub fn catalog_in(
    mode: bragnan_core::config::Mode,
    isolation: bragnan_core::isolation::Isolation,
) -> Vec<CatalogEntry> {
    let real_models = bragnan_core::isolation::real_models_allowed(mode, isolation);
    ProviderKind::ALL
        .into_iter()
        .filter(|k| *k != ProviderKind::Fake || crate::fake::allowed(mode))
        .map(|kind| CatalogEntry {
            kind,
            label: kind.label(),
            requires_key: kind.requires_key(),
            custom_base_url: kind.custom_base_url(),
            default_base_url: kind.default_base_url(),
            key_url: kind.key_url(),
            local: kind.is_local(),
            capabilities: kind.capabilities(),
            sign_in: kind.sign_in(),
            unavailable: (kind != ProviderKind::Fake && !real_models).then_some("dev_vm_only"),
        })
        .collect()
}
