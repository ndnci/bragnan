//! What a model is for (ADR-0086). Providers list every kind of model together, each with its own
//! word for what a model does, or without a word: then the model's name says it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelUse {
    /// Answers in writing: the models the assistant thinks with.
    Chat,
    Embedding,
    Transcription,
    /// Reads a text aloud.
    Speech,
    Image,
    Video,
    Music,
    /// Sound effects.
    Sound,
}

impl ModelUse {
    pub const ALL: [ModelUse; 8] = [
        ModelUse::Chat,
        ModelUse::Embedding,
        ModelUse::Transcription,
        ModelUse::Speech,
        ModelUse::Image,
        ModelUse::Video,
        ModelUse::Music,
        ModelUse::Sound,
    ];
    /// What the assistant creates with a model made for it.
    pub const CREATING: [ModelUse; 5] = [
        ModelUse::Image,
        ModelUse::Video,
        ModelUse::Music,
        ModelUse::Sound,
        ModelUse::Speech,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ModelUse::Chat => "chat",
            ModelUse::Embedding => "embedding",
            ModelUse::Transcription => "transcription",
            ModelUse::Speech => "speech",
            ModelUse::Image => "image",
            ModelUse::Video => "video",
            ModelUse::Music => "music",
            ModelUse::Sound => "sound",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.as_str() == s)
    }

    pub fn creates(self) -> bool {
        Self::CREATING.contains(&self)
    }
}

/// Words in a model's name that say what it is for, the most telling first: `wan-image-to-video`
/// makes videos, `gpt-4o-mini-tts` speaks.
const NAMES: [(ModelUse, &[&str]); 7] = [
    (ModelUse::Embedding, &["embed", "bge-", "/e5-", "gte-"]),
    (
        ModelUse::Transcription,
        &["whisper", "transcribe", "transcription", "speech-to-text", "-asr"],
    ),
    (
        ModelUse::Speech,
        &["-tts", "tts-", "text-to-speech", "orpheus", "kokoro", "playai"],
    ),
    (ModelUse::Music, &["lyria", "music", "ace-step", "songbloom"]),
    (
        ModelUse::Sound,
        &[
            "sound-effect",
            "text-to-sound",
            "mmaudio",
            "audiogen",
            "stable-audio",
        ],
    ),
    (
        ModelUse::Video,
        &[
            "video",
            "gemini-omni",
            "veo-",
            "sora",
            "kling",
            "seedance",
            "hailuo",
            "wan2",
            "wan-",
            "/wan",
            "ltx",
            "t2v",
            "i2v",
        ],
    ),
    (
        ModelUse::Image,
        &[
            "image",
            "dall-e",
            "flux",
            "stable-diffusion",
            "sdxl",
            "sd3",
            "imagen",
            "seedream",
            "nano-banana",
            "ideogram",
            "recraft",
            "cogview",
            "hidream",
            "photon",
        ],
    ),
];

/// What a model is for, from its name alone.
pub fn by_name(id: &str) -> Vec<ModelUse> {
    let id = id.to_ascii_lowercase();
    NAMES
        .iter()
        .find(|(_, words)| words.iter().any(|w| id.contains(w)))
        .map_or_else(|| vec![ModelUse::Chat], |(u, _)| vec![*u])
}

/// One word of a provider for what a model does, makes or is labelled.
fn word(w: &str) -> Option<ModelUse> {
    Some(match w.to_ascii_lowercase().as_str() {
        "chat" | "language" | "text" | "code" | "model" | "llm" | "text-generation" | "conversational" => {
            ModelUse::Chat
        }
        "embedding" | "embeddings" | "embed" | "feature-extraction" => ModelUse::Embedding,
        "transcribe" | "transcription" | "asr" | "stt" | "automatic-speech-recognition" => {
            ModelUse::Transcription
        }
        "tts" | "speech" | "text-to-speech" => ModelUse::Speech,
        "image" | "images" | "text-to-image" | "image-to-image" | "image-generation" | "image-gen"
        | "inpaint" => ModelUse::Image,
        "video" | "videos" | "text-to-video" | "image-to-video" | "video-generation" => ModelUse::Video,
        "music" | "text-to-music" => ModelUse::Music,
        "sound" | "sfx" | "text-to-audio" | "sound-effects" => ModelUse::Sound,
        _ => return None,
    })
}

/// What a listed model is for: what the list says (its type, what it outputs, its labels), else
/// its name. Empty when the list says it does something Bragnan has no use for (reranking,
/// moderation).
pub fn of_listed(m: &Value) -> Vec<ModelUse> {
    let id = m.get("id").and_then(Value::as_str).unwrap_or_default();
    let words = |p: &str| -> Option<Vec<&str>> {
        let list = m.pointer(p)?.as_array()?;
        let words: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
        (!words.is_empty()).then_some(words)
    };
    let mut uses: Vec<ModelUse> = if let Some(kind) = m.get("type").and_then(Value::as_str) {
        // "audio" is either speech, music or transcription: the name says which.
        if kind.eq_ignore_ascii_case("audio") {
            by_name(id)
        } else {
            word(kind).into_iter().collect()
        }
    } else if let Some(made) =
        words("/architecture/output_modalities").or_else(|| words("/output_modalities"))
    {
        let heard = || by_name(id).into_iter().filter(|u| u.creates());
        let uses: Vec<ModelUse> = made
            .iter()
            // "audio" is a conversation aloud, or music when the name says so.
            .flat_map(|w| {
                if *w == "audio" {
                    heard().collect()
                } else {
                    Vec::from_iter(word(w))
                }
            })
            .collect();
        // A model that writes may be an embedding model: only its name says so.
        if uses == [ModelUse::Chat] {
            by_name(id)
        } else {
            uses
        }
    } else if let Some(tags) = words("/metadata/tags") {
        tags.iter().filter_map(|w| word(w)).collect()
    } else if id.starts_with("gpt-audio") {
        // OpenAI's own list gives names alone. Bragnan has it read aloud, which another service that
        // passes it on may not allow.
        vec![ModelUse::Speech]
    } else {
        by_name(id)
    };
    // A model that writes and draws (Vercel labels it).
    if words("/tags").is_some_and(|t| t.contains(&"image-generation")) {
        uses.push(ModelUse::Image);
    }
    uses.sort_unstable();
    uses.dedup();
    uses
}

/// Whether a listed model sees pictures. `None` when the list does not say: it is tried then, and a
/// refusal tells it.
pub fn sees_listed(m: &Value) -> Option<bool> {
    // Read by it: OpenRouter, Hugging Face, xAI.
    let reads = ["/architecture/input_modalities", "/input_modalities"]
        .iter()
        .find_map(|p| m.pointer(p)?.as_array())
        .filter(|list| !list.is_empty())
        .map(|list| list.iter().any(|w| w.as_str() == Some("image")));
    // Anthropic, Mistral, Venice.
    let able = || {
        [
            "/capabilities/image_input/supported",
            "/capabilities/vision",
            "/model_spec/capabilities/supportsVision",
        ]
        .iter()
        .find_map(|p| m.pointer(p)?.as_bool())
    };
    // Labels name what a model does, and may leave something out: Vercel, DeepInfra.
    let labelled = || {
        ["/tags", "/metadata/tags"]
            .iter()
            .filter_map(|p| m.pointer(p)?.as_array())
            .flatten()
            .any(|w| w.as_str() == Some("vision"))
            .then_some(true)
    };
    reads.or_else(able).or_else(labelled)
}

/// The day a listed model ends (`2027-02-10`), when the list says it: OpenAI, OpenRouter, Mistral, Anthropic.
pub fn ends_listed(m: &Value) -> Option<String> {
    let said = ["shutdown_date", "expiration_date", "deprecation", "retires_at"]
        .iter()
        .find_map(|k| m.get(k)?.as_str())?;
    // Some write the hour after the day.
    let day = said.get(..10)?;
    let digits = |r: std::ops::Range<usize>| day.as_bytes()[r].iter().all(u8::is_ascii_digit);
    (digits(0..4) && digits(5..7) && digits(8..10) && &day[4..5] == "-" && &day[7..8] == "-")
        .then(|| day.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_list_says_when_a_model_ends() {
        for (m, want) in [
            (json!({"shutdown_date": "2027-02-10"}), Some("2027-02-10")),
            (json!({"shutdown_date": null}), None),
            (json!({"expiration_date": "2027-01-28"}), Some("2027-01-28")),
            (json!({"deprecation": "2027-03-31T12:00:00Z"}), Some("2027-03-31")),
            (
                json!({"retires_at": "2027-05-01T00:00:00Z", "deprecated_at": "2026-12-01T00:00:00Z"}),
                Some("2027-05-01"),
            ),
            (json!({"expiration_date": "next year"}), None),
            (json!({"id": "a"}), None),
        ] {
            assert_eq!(ends_listed(&m).as_deref(), want, "{m}");
        }
    }

    #[test]
    fn a_name_says_what_a_model_is_for() {
        for (id, want) in [
            ("gpt-5.2", ModelUse::Chat),
            ("qwen3-omni-flash", ModelUse::Chat),
            ("claude-opus-5-5", ModelUse::Chat),
            ("gpt-image-2.6-flare", ModelUse::Image),
            ("gemini-nano-banana-3", ModelUse::Image),
            ("gemini-3.1-flash-image", ModelUse::Image),
            ("gemini-omni-1.2-flash", ModelUse::Video),
            ("grok-imagine-image-2.0", ModelUse::Image),
            ("grok-imagine-video-1.5", ModelUse::Video),
            ("Wan-AI/Wan2.6-I2V-14B", ModelUse::Video),
            ("black-forest-labs/FLUX.2-pro", ModelUse::Image),
            ("lyria-4", ModelUse::Music),
            ("gpt-4o-mini-tts", ModelUse::Speech),
            ("gpt-transcribe", ModelUse::Transcription),
            ("whisper-large-v3", ModelUse::Transcription),
            ("text-embedding-3-large", ModelUse::Embedding),
        ] {
            assert_eq!(by_name(id), vec![want], "{id}");
        }
    }

    #[test]
    fn a_list_says_which_models_see_pictures() {
        let sees = |v: Value| sees_listed(&v);
        let reads = |m: &[&str]| json!({"id": "a", "architecture": {"input_modalities": m}});
        assert_eq!(sees(reads(&["text", "image"])), Some(true));
        assert_eq!(sees(reads(&["text"])), Some(false));
        assert_eq!(sees(json!({"input_modalities": ["text", "image"]})), Some(true));
        assert_eq!(sees(json!({"capabilities": {"vision": false}})), Some(false));
        assert_eq!(
            sees(json!({"capabilities": {"image_input": {"supported": true}}})),
            Some(true)
        );
        assert_eq!(
            sees(json!({"model_spec": {"capabilities": {"supportsVision": true}}})),
            Some(true)
        );
        assert_eq!(sees(json!({"tags": ["vision", "tool-use"]})), Some(true));
        // A list that does not say it is not a no.
        assert_eq!(sees(json!({"tags": ["tool-use"]})), None);
        assert_eq!(sees(json!({"id": "gpt-5.5"})), None);
    }

    #[test]
    fn what_a_list_says_comes_before_the_name() {
        let of = |v: Value| of_listed(&v);
        assert_eq!(of(json!({"id": "a", "type": "image"})), [ModelUse::Image]);
        assert_eq!(of(json!({"id": "a", "type": "rerank"})), []);
        assert_eq!(
            of(json!({"id": "cartesia/sonic-tts-2", "type": "audio"})),
            [ModelUse::Speech]
        );
        assert_eq!(
            of(json!({"id": "google/banana", "architecture": {"output_modalities": ["image", "text"]}})),
            [ModelUse::Chat, ModelUse::Image]
        );
        assert_eq!(
            of(json!({"id": "x/embed-1", "architecture": {"output_modalities": ["text"]}})),
            [ModelUse::Embedding]
        );
        assert_eq!(
            of(json!({"id": "a", "metadata": {"tags": ["chat", "vision"]}})),
            [ModelUse::Chat]
        );
        assert_eq!(of(json!({"id": "a", "metadata": {"tags": []}})), [ModelUse::Chat]);
        assert_eq!(of(json!({"id": "plain"})), [ModelUse::Chat]);
        assert_eq!(of(json!({"id": "gpt-audio-1.5"})), [ModelUse::Speech]);
        let made = |id: &str, m: &[&str]| of(json!({"id": id, "architecture": {"output_modalities": m}}));
        assert_eq!(
            made("google/lyria-4", &["text", "audio"]),
            [ModelUse::Chat, ModelUse::Music]
        );
        assert_eq!(made("openai/gpt-audio", &["text", "audio"]), [ModelUse::Chat]);
        assert_eq!(made("x/rerank-1", &["rerank"]), []);
        assert_eq!(
            of(json!({"id": "google/gemini-nano", "type": "language", "tags": ["image-generation"]})),
            [ModelUse::Chat, ModelUse::Image]
        );
    }
}
