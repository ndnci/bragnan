//! Supported provider kinds and their defaults. Models are fetched live from each provider
//! (`ChatProvider::models`); nothing here claims prices or model lists.

use serde::{Deserialize, Serialize};

use crate::uses::ModelUse;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Openai,
    Anthropic,
    Gemini,
    Deepseek,
    Mistral,
    Openrouter,
    Vercel,
    OpencodeZen,
    OpencodeGo,
    Huggingface,
    Xai,
    Moonshot,
    Zai,
    Minimax,
    Cohere,
    Groq,
    Cerebras,
    Together,
    Fireworks,
    Deepinfra,
    Nvidia,
    Novita,
    Venice,
    OllamaCloud,
    Scaleway,
    Ovhcloud,
    Nebius,
    /// Services that only create images, videos and sounds (ADR-0086).
    Fal,
    Replicate,
    Bfl,
    Stability,
    Elevenlabs,
    Runway,
    Luma,
    Ideogram,
    Recraft,
    /// Any server implementing the OpenAI chat completions API (vLLM, LM Studio, LiteLLM, ...).
    OpenaiCompatible,
    /// The models that run on this server (LocalAI, ADR-0087): set up by Bragnan, never by hand.
    LocalModels,
    /// A person's ChatGPT plan, through their ChatGPT sign-in (ADR-0070): no key.
    Chatgpt,
    Ollama,
    /// Deterministic offline provider, only available in test/demo mode.
    Fake,
}

/// Where a provider stands among the others, to find it in a long list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderGroup {
    /// Makes the models it serves.
    Lab,
    /// One key for the models of many others.
    Gateway,
    /// Runs open models on its own servers.
    Host,
    /// Creates images, videos and sounds, and answers no message.
    Studio,
    /// A server of one's own.
    Own,
    /// A plan one already pays for, without a key.
    Plan,
}

impl ProviderGroup {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderGroup::Lab => "lab",
            ProviderGroup::Gateway => "gateway",
            ProviderGroup::Host => "host",
            ProviderGroup::Studio => "studio",
            ProviderGroup::Own => "own",
            ProviderGroup::Plan => "plan",
        }
    }
}

/// How a key is known to work, without spending anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTest {
    /// The list of models refuses a wrong key.
    Models,
    /// The list of models is public and answers any key. A chat request without a message is sent
    /// too: a wrong key is refused before the request is read, a good one gets "no message".
    EmptyRequest,
    /// A free request of the service's own (its balance, its account, a price).
    Own,
}

/// A service at one address: those of the [`ProviderGroup::Studio`] group have an API of their own,
/// the others speak the OpenAI chat completions API.
///
/// The addresses, the pages where keys are made and the answers to a wrong key were checked on the
/// services themselves in December 2026.
struct Service {
    kind: ProviderKind,
    id: &'static str,
    label: &'static str,
    base_url: &'static str,
    key_url: &'static str,
    group: ProviderGroup,
    key_test: KeyTest,
    /// Something to know before using it, as a code the app has words for.
    notice: Option<&'static str>,
}

const SERVICES: [Service; 30] = [
    Service {
        kind: ProviderKind::Vercel,
        id: "vercel",
        label: "Vercel AI Gateway",
        base_url: "https://ai-gateway.vercel.sh/v1/",
        key_url: "https://vercel.com/d?to=%2F%5Bteam%5D%2F%7E%2Fai-gateway%2Fapi-keys",
        group: ProviderGroup::Gateway,
        key_test: KeyTest::Models,
        notice: Some("token_pass"),
    },
    Service {
        kind: ProviderKind::OpencodeZen,
        id: "opencode_zen",
        label: "OpenCode Zen",
        base_url: "https://opencode.ai/inference/openai/v1/",
        key_url: "https://opencode.ai/auth",
        group: ProviderGroup::Gateway,
        key_test: KeyTest::Models,
        notice: Some("opencode_zen"),
    },
    Service {
        kind: ProviderKind::OpencodeGo,
        id: "opencode_go",
        label: "OpenCode Go",
        base_url: "https://opencode.ai/inference/go/openai/v1/",
        key_url: "https://opencode.ai/auth",
        group: ProviderGroup::Gateway,
        key_test: KeyTest::Models,
        notice: Some("opencode_go"),
    },
    Service {
        kind: ProviderKind::Huggingface,
        id: "huggingface",
        label: "Hugging Face",
        base_url: "https://router.huggingface.co/v1/",
        key_url: "https://huggingface.co/settings/tokens",
        group: ProviderGroup::Gateway,
        key_test: KeyTest::EmptyRequest,
        notice: None,
    },
    Service {
        kind: ProviderKind::Xai,
        id: "xai",
        label: "xAI (Grok)",
        base_url: "https://api.x.ai/v1/",
        key_url: "https://console.x.ai/",
        group: ProviderGroup::Lab,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Moonshot,
        id: "moonshot",
        label: "Moonshot AI (Kimi)",
        base_url: "https://api.moonshot.ai/v1/",
        key_url: "https://platform.kimi.ai/console/api-keys",
        group: ProviderGroup::Lab,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Zai,
        id: "zai",
        label: "Z.AI (GLM)",
        base_url: "https://api.z.ai/api/paas/v4/",
        key_url: "https://z.ai/manage-apikey/apikey-list",
        group: ProviderGroup::Lab,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Minimax,
        id: "minimax",
        label: "MiniMax",
        base_url: "https://api.minimax.io/v1/",
        key_url: "https://platform.minimax.io/console/keys",
        group: ProviderGroup::Lab,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Cohere,
        id: "cohere",
        label: "Cohere",
        base_url: "https://api.cohere.ai/compatibility/v1/",
        key_url: "https://dashboard.cohere.com/api-keys",
        group: ProviderGroup::Lab,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Groq,
        id: "groq",
        label: "Groq",
        base_url: "https://api.groq.com/openai/v1/",
        key_url: "https://console.groq.com/keys",
        group: ProviderGroup::Host,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Cerebras,
        id: "cerebras",
        label: "Cerebras",
        base_url: "https://api.cerebras.ai/v1/",
        key_url: "https://cloud.cerebras.ai/platform",
        group: ProviderGroup::Host,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Together,
        id: "together",
        label: "Together AI",
        base_url: "https://api.together.ai/v1/",
        key_url: "https://api.together.ai/settings/api-keys",
        group: ProviderGroup::Host,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Fireworks,
        id: "fireworks",
        label: "Fireworks AI",
        base_url: "https://api.fireworks.ai/inference/v1/",
        key_url: "https://app.fireworks.ai/settings/users/api-keys",
        group: ProviderGroup::Host,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Deepinfra,
        id: "deepinfra",
        label: "DeepInfra",
        base_url: "https://api.deepinfra.com/v1/openai/",
        key_url: "https://deepinfra.com/dash/keys",
        group: ProviderGroup::Host,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Nvidia,
        id: "nvidia",
        label: "NVIDIA",
        base_url: "https://integrate.api.nvidia.com/v1/",
        key_url: "https://build.nvidia.com/settings/api-keys",
        group: ProviderGroup::Host,
        key_test: KeyTest::EmptyRequest,
        notice: None,
    },
    Service {
        kind: ProviderKind::Novita,
        id: "novita",
        label: "Novita AI",
        base_url: "https://api.novita.ai/openai/v1/",
        key_url: "https://novita.ai/settings/key-management",
        group: ProviderGroup::Host,
        key_test: KeyTest::EmptyRequest,
        notice: None,
    },
    Service {
        kind: ProviderKind::Venice,
        id: "venice",
        label: "Venice AI",
        base_url: "https://api.venice.ai/api/v1/",
        key_url: "https://venice.ai/settings/api",
        group: ProviderGroup::Host,
        key_test: KeyTest::EmptyRequest,
        notice: None,
    },
    Service {
        kind: ProviderKind::OllamaCloud,
        id: "ollama_cloud",
        label: "Ollama Cloud",
        base_url: "https://ollama.com/v1/",
        key_url: "https://ollama.com/settings/keys",
        group: ProviderGroup::Host,
        key_test: KeyTest::EmptyRequest,
        notice: None,
    },
    Service {
        kind: ProviderKind::Scaleway,
        id: "scaleway",
        label: "Scaleway",
        base_url: "https://api.scaleway.ai/v1/",
        key_url: "https://console.scaleway.com/iam/api-keys",
        group: ProviderGroup::Host,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Ovhcloud,
        id: "ovhcloud",
        label: "OVHcloud AI Endpoints",
        base_url: "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1/",
        key_url: "https://www.ovh.com/manager/",
        group: ProviderGroup::Host,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Nebius,
        id: "nebius",
        label: "Nebius Token Factory",
        base_url: "https://api.tokenfactory.nebius.com/v1/",
        key_url: "https://tokenfactory.nebius.com/project/api-keys",
        group: ProviderGroup::Host,
        key_test: KeyTest::Models,
        notice: None,
    },
    Service {
        kind: ProviderKind::Fal,
        id: "fal",
        label: "fal",
        base_url: "https://queue.fal.run/",
        key_url: "https://fal.ai/dashboard/keys",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
    Service {
        kind: ProviderKind::Replicate,
        id: "replicate",
        label: "Replicate",
        base_url: "https://api.replicate.com/v1/",
        key_url: "https://replicate.com/account/api-tokens",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
    Service {
        kind: ProviderKind::Bfl,
        id: "bfl",
        label: "Black Forest Labs (FLUX)",
        base_url: "https://api.bfl.ai/",
        key_url: "https://dashboard.bfl.ai",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
    Service {
        kind: ProviderKind::Stability,
        id: "stability",
        label: "Stability AI",
        base_url: "https://api.stability.ai/",
        key_url: "https://platform.stability.ai/dashboard/api-keys",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
    Service {
        kind: ProviderKind::Elevenlabs,
        id: "elevenlabs",
        label: "ElevenLabs",
        base_url: "https://api.elevenlabs.io/",
        key_url: "https://elevenlabs.io/app/api/api-keys",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
    Service {
        kind: ProviderKind::Runway,
        id: "runway",
        label: "Runway",
        base_url: "https://api.dev.runwayml.com/",
        key_url: "https://dev.runway.com",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
    Service {
        kind: ProviderKind::Luma,
        id: "luma",
        label: "Luma",
        base_url: "https://agents.lumalabs.ai/v1/",
        key_url: "https://platform.lumalabs.ai",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
    Service {
        kind: ProviderKind::Ideogram,
        id: "ideogram",
        label: "Ideogram",
        base_url: "https://api.ideogram.ai/",
        key_url: "https://ideogram.ai/platform",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
    Service {
        kind: ProviderKind::Recraft,
        id: "recraft",
        label: "Recraft",
        base_url: "https://external.api.recraft.ai/v1/",
        key_url: "https://www.recraft.ai/app/api/api-keys",
        group: ProviderGroup::Studio,
        key_test: KeyTest::Own,
        notice: None,
    },
];

impl ProviderKind {
    pub const ALL: [ProviderKind; 41] = [
        ProviderKind::Openai,
        ProviderKind::Anthropic,
        ProviderKind::Gemini,
        ProviderKind::Deepseek,
        ProviderKind::Mistral,
        ProviderKind::Openrouter,
        ProviderKind::Vercel,
        ProviderKind::OpencodeZen,
        ProviderKind::OpencodeGo,
        ProviderKind::Huggingface,
        ProviderKind::Xai,
        ProviderKind::Moonshot,
        ProviderKind::Zai,
        ProviderKind::Minimax,
        ProviderKind::Cohere,
        ProviderKind::Groq,
        ProviderKind::Cerebras,
        ProviderKind::Together,
        ProviderKind::Fireworks,
        ProviderKind::Deepinfra,
        ProviderKind::Nvidia,
        ProviderKind::Novita,
        ProviderKind::Venice,
        ProviderKind::OllamaCloud,
        ProviderKind::Scaleway,
        ProviderKind::Ovhcloud,
        ProviderKind::Nebius,
        ProviderKind::Fal,
        ProviderKind::Replicate,
        ProviderKind::Bfl,
        ProviderKind::Stability,
        ProviderKind::Elevenlabs,
        ProviderKind::Runway,
        ProviderKind::Luma,
        ProviderKind::Ideogram,
        ProviderKind::Recraft,
        ProviderKind::OpenaiCompatible,
        ProviderKind::LocalModels,
        ProviderKind::Chatgpt,
        ProviderKind::Ollama,
        ProviderKind::Fake,
    ];

    fn service(self) -> Option<&'static Service> {
        SERVICES.iter().find(|s| s.kind == self)
    }

    /// Whether it answers messages: everything but the services that only create.
    pub fn thinks(self) -> bool {
        self.group() != ProviderGroup::Studio
    }

    pub fn group(self) -> ProviderGroup {
        match self {
            ProviderKind::Openrouter => ProviderGroup::Gateway,
            ProviderKind::Chatgpt => ProviderGroup::Plan,
            ProviderKind::OpenaiCompatible
            | ProviderKind::LocalModels
            | ProviderKind::Ollama
            | ProviderKind::Fake => ProviderGroup::Own,
            _ => self.service().map_or(ProviderGroup::Lab, |s| s.group),
        }
    }

    pub fn key_test(self) -> KeyTest {
        match self {
            ProviderKind::Openrouter => KeyTest::EmptyRequest,
            _ => self.service().map_or(KeyTest::Models, |s| s.key_test),
        }
    }

    /// Something to know before using it: `token_pass`, `opencode_zen` or `opencode_go`.
    pub fn notice(self) -> Option<&'static str> {
        self.service().and_then(|s| s.notice)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Openai => "openai",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::Gemini => "gemini",
            ProviderKind::Deepseek => "deepseek",
            ProviderKind::Mistral => "mistral",
            ProviderKind::Openrouter => "openrouter",
            ProviderKind::OpenaiCompatible => "openai_compatible",
            ProviderKind::LocalModels => "local_models",
            ProviderKind::Chatgpt => "chatgpt",
            ProviderKind::Ollama => "ollama",
            ProviderKind::Fake => "fake",
            _ => self.service().map_or("", |s| s.id),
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
            ProviderKind::LocalModels => "This server",
            ProviderKind::Chatgpt => "ChatGPT plan",
            ProviderKind::Ollama => "Ollama (local)",
            ProviderKind::Fake => "Offline test model",
            _ => self.service().map_or("", |s| s.label),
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
            ProviderKind::OpenaiCompatible | ProviderKind::LocalModels | ProviderKind::Fake => None,
            _ => self.service().map(|s| s.base_url),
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
            | ProviderKind::LocalModels
            | ProviderKind::Fake
            | ProviderKind::Chatgpt => None,
            _ => self.service().map(|s| s.key_url),
        }
    }

    /// Runs on the user's own machine/network (private mode compatible).
    pub fn is_local(self) -> bool {
        matches!(
            self,
            ProviderKind::Ollama | ProviderKind::LocalModels | ProviderKind::Fake
        )
    }

    /// Set up by Bragnan when the part of the install it stands for is on: nobody adds, edits or
    /// deletes it as a provider.
    pub fn built_in(self) -> bool {
        self == ProviderKind::LocalModels
    }

    /// What the vendor's official API offers through this adapter. For generic OpenAI-compatible
    /// servers every endpoint of that protocol is attempted; the server reports what it lacks.
    pub fn capabilities(self) -> Capabilities {
        let makes = |u| crate::media::makes(self).contains(&u);
        Capabilities {
            image: makes(ModelUse::Image),
            video: makes(ModelUse::Video),
            music: makes(ModelUse::Music),
            sound: makes(ModelUse::Sound),
            ..self.understands()
        }
    }

    /// The uses of a model this kind can be asked for through its adapter.
    pub fn usable(self, uses: Vec<ModelUse>) -> Vec<ModelUse> {
        let caps = self.capabilities();
        uses.into_iter()
            .filter(|u| match u {
                ModelUse::Chat => caps.chat,
                ModelUse::Embedding => true,
                ModelUse::Transcription => caps.transcription,
                ModelUse::Speech => caps.speech,
                ModelUse::Image => caps.image,
                ModelUse::Video => caps.video,
                ModelUse::Music => caps.music,
                ModelUse::Sound => caps.sound,
            })
            .collect()
    }

    fn understands(self) -> Capabilities {
        let chat = Capabilities {
            chat: true,
            streaming: true,
            tools: true,
            ..Capabilities::default()
        };
        match self {
            ProviderKind::Openai
            | ProviderKind::OpenaiCompatible
            | ProviderKind::LocalModels
            | ProviderKind::Fake => Capabilities {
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
            ProviderKind::Elevenlabs => Capabilities {
                speech: true,
                ..Capabilities::default()
            },
            kind if !kind.thinks() => Capabilities::default(),
            // Each serves models that read images, among others that do not.
            _ => Capabilities { vision: true, ..chat },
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
    /// Creates images, videos, music, sound effects (ADR-0086).
    pub image: bool,
    pub video: bool,
    pub music: bool,
    pub sound: bool,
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
    /// Set up by Bragnan, never added by hand, see [`ProviderKind::built_in`].
    pub built_in: bool,
    pub group: ProviderGroup,
    /// See [`ProviderKind::notice`].
    pub notice: Option<&'static str>,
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
            built_in: kind.built_in(),
            group: kind.group(),
            notice: kind.notice(),
            capabilities: kind.capabilities(),
            sign_in: kind.sign_in(),
            unavailable: (kind != ProviderKind::Fake && !real_models).then_some("dev_vm_only"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn every_kind_is_described_once_under_its_own_name() {
        let mut seen = std::collections::HashSet::new();
        for kind in ProviderKind::ALL {
            let id = kind.as_str();
            assert!(!id.is_empty() && !kind.label().is_empty(), "{kind:?}");
            assert!(seen.insert(id), "{id} twice");
            assert_eq!(ProviderKind::parse(id), Some(kind));
            // The name saved in the database is the one of the API.
            assert_eq!(serde_json::to_value(kind).unwrap(), id);
            if kind.requires_key() && !kind.built_in() {
                let key_page = kind.key_url().unwrap();
                assert!(key_page.starts_with("https://"), "{id}");
                let base = kind.default_base_url().unwrap();
                assert!(base.starts_with("https://") && base.ends_with('/'), "{id}");
            }
        }
        for s in &SERVICES {
            assert_eq!(
                SERVICES.iter().filter(|o| o.kind == s.kind).count(),
                1,
                "{}",
                s.id
            );
            assert!(ProviderKind::ALL.contains(&s.kind), "{}", s.id);
        }
    }
}
