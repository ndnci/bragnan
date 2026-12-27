//! Voice (VO-001, ADR-0031): each person's choice of how speech is turned into text and back.
//!
//! - `system`: the browser's or device's own features (Web Speech); nothing reaches the instance
//!   but the text. The browser may send audio to its vendor: the settings say so.
//! - `local`: the instance's voice service (whisper.cpp and Piper, [`crate::voice_local`]); audio
//!   never leaves the instance. `stt_model` and `voice` are catalog IDs there.
//! - `provider`: one of the person's model providers, chosen on purpose (billed by the provider).
//!
//! Audio is never stored: it is passed through and dropped.

use bragnan_core::config::Mode as InstanceMode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err};
use bragnan_providers::{ModelUse, ProviderKind, SpeechRequest, TranscribeRequest};
use bragnan_vault::Envelope;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model_ends::usual;

/// Longest text read aloud at once.
pub const MAX_SPEAK_CHARS: usize = 4000;
/// Largest recording accepted (about ten minutes of compressed speech).
pub const MAX_AUDIO_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum VoiceMode {
    System,
    Local,
    Provider,
}

impl VoiceMode {
    fn as_str(self) -> &'static str {
        match self {
            VoiceMode::System => "system",
            VoiceMode::Local => "local",
            VoiceMode::Provider => "provider",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "local" => VoiceMode::Local,
            "provider" => VoiceMode::Provider,
            _ => VoiceMode::System,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = VoiceSettings)]
pub struct Settings {
    pub mode: VoiceMode,
    /// Provider mode: the provider used both ways.
    pub provider_id: Option<Uuid>,
    /// Provider mode: models for transcription and speech (the provider's usual ones when empty).
    pub stt_model: Option<String>,
    pub tts_model: Option<String>,
    /// The voice's name in this mode (the mode's default, a female voice when there is one, when
    /// empty).
    pub voice: Option<String>,
    /// Speaking rate, 0.5 to 2.
    pub rate: f32,
    /// Read the assistant's answers aloud.
    pub speak_replies: bool,
    /// After an answer is read, listen again (opt-in; needs `speak_replies`).
    pub conversation: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: VoiceMode::System,
            provider_id: None,
            stt_model: None,
            tts_model: None,
            voice: None,
            rate: 1.0,
            speak_replies: false,
            conversation: false,
        }
    }
}

type Row = (
    String,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    Option<String>,
    f32,
    bool,
    bool,
);

/// The caller's settings (the defaults when they never chose).
pub async fn settings(tx: &mut Tx) -> Result<Settings, Error> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT mode, provider_id, stt_model, tts_model, voice, rate, speak_replies, conversation
           FROM voice_settings WHERE user_id = app_user()",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.map_or_else(Settings::default, |r| Settings {
        mode: VoiceMode::parse(&r.0),
        provider_id: r.1,
        stt_model: r.2,
        tts_model: r.3,
        voice: r.4,
        rate: r.5,
        speak_replies: r.6,
        conversation: r.7,
    }))
}

/// Whether the caller read that the recognition of their browser or phone may send what they say to its vendor.
pub async fn system_told(tx: &mut Tx) -> Result<bool, Error> {
    let told: Option<bool> = sqlx::query_scalar(
        "SELECT system_told_at IS NOT NULL FROM voice_settings WHERE user_id = app_user()",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(told.unwrap_or(false))
}

/// They read it: it is not said again.
pub async fn tell_system(tx: &mut Tx, scope: Scope) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO voice_settings (user_id, tenant_id, system_told_at) VALUES ($1, $2, now())
         ON CONFLICT (user_id) DO UPDATE SET system_told_at = coalesce(voice_settings.system_told_at, now())",
    )
    .bind(scope.user_id)
    .bind(scope.tenant_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

fn clean(v: Option<String>, field: &str, max: usize) -> Result<Option<String>, Error> {
    match v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
        Some(s) if s.chars().count() > max || s.chars().any(char::is_control) => {
            Err(Error::field(field, "invalid"))
        }
        other => Ok(other),
    }
}

pub async fn set(tx: &mut Tx, scope: Scope, s: Settings) -> Result<Settings, Error> {
    if !(0.5..=2.0).contains(&s.rate) {
        return Err(Error::field("rate", "out_of_range"));
    }
    if s.conversation && !s.speak_replies {
        return Err(Error::field("conversation", "needs_speak_replies"));
    }
    let s = Settings {
        stt_model: clean(s.stt_model, "stt_model", 200)?,
        tts_model: clean(s.tts_model, "tts_model", 200)?,
        voice: clean(s.voice, "voice", 200)?,
        ..s
    };
    if s.mode == VoiceMode::Provider {
        let Some(id) = s.provider_id else {
            return Err(Error::field("provider_id", "required"));
        };
        // One the caller can use (RLS), enabled, that can do voice.
        let p = crate::providers::get(tx, id)
            .await
            .map_err(|_| Error::field("provider_id", "invalid"))?;
        let caps = ProviderKind::parse(&p.kind).map(ProviderKind::capabilities);
        if !p.enabled || !caps.is_some_and(|c| c.transcription || c.speech) {
            return Err(Error::field("provider_id", "no_voice"));
        }
    }
    sqlx::query(
        "INSERT INTO voice_settings (user_id, tenant_id, mode, provider_id, stt_model, tts_model, voice, rate,
                                     speak_replies, conversation)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (user_id) DO UPDATE SET mode = EXCLUDED.mode, provider_id = EXCLUDED.provider_id,
             stt_model = EXCLUDED.stt_model, tts_model = EXCLUDED.tts_model, voice = EXCLUDED.voice,
             rate = EXCLUDED.rate, speak_replies = EXCLUDED.speak_replies,
             conversation = EXCLUDED.conversation, updated_at = now()",
    )
    .bind(scope.user_id)
    .bind(scope.tenant_id)
    .bind(s.mode.as_str())
    .bind(s.provider_id)
    .bind(&s.stt_model)
    .bind(&s.tts_model)
    .bind(&s.voice)
    .bind(s.rate)
    .bind(s.speak_replies)
    .bind(s.conversation)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(s)
}

/// The provider's usual transcription model, speech model and (female) voice.
pub fn provider_defaults(
    kind: ProviderKind,
) -> (Option<&'static str>, Option<&'static str>, Option<&'static str>) {
    match kind {
        ProviderKind::Openai => (Some("gpt-transcribe"), Some("gpt-audio-1.5"), Some("nova")),
        ProviderKind::OpenaiCompatible => (Some("whisper-1"), Some("tts-1"), Some("nova")),
        ProviderKind::Gemini => (Some("gemini-3.5-flash-lite"), None, None),
        ProviderKind::Mistral => (Some("voxtral-mini-latest"), None, None),
        ProviderKind::Fake => (
            Some(bragnan_providers::fake::MODEL),
            Some(bragnan_providers::fake::MODEL),
            Some("nova"),
        ),
        _ => (None, None, None),
    }
}

/// The model that writes down speech with these settings, when the provider has one.
pub fn writes_down(kind: ProviderKind, s: &Settings) -> Option<String> {
    s.stt_model
        .clone()
        .or_else(|| provider_defaults(kind).0.map(str::to_owned))
}

/// Where the caller's speech goes, for the server-side modes.
pub enum Engine {
    /// The browser handles speech: nothing to do here.
    Browser,
    /// The instance's voice service is not set up.
    NoLocal,
    Local {
        service: crate::voice_local::LocalVoice,
        settings: Settings,
    },
    Provider {
        provider: Box<dyn bragnan_providers::ChatProvider>,
        kind: ProviderKind,
        settings: Settings,
    },
}

/// The engine for the caller's settings.
pub async fn engine(
    tx: &mut Tx,
    env: &Envelope,
    mode: InstanceMode,
    scope: Scope,
    local: Option<&crate::voice_local::LocalVoice>,
) -> Result<(Settings, Engine), Error> {
    let s = settings(tx).await?;
    let engine = match s.mode {
        VoiceMode::System => Engine::Browser,
        VoiceMode::Local => match local {
            Some(service) => Engine::Local {
                service: service.clone(),
                settings: s.clone(),
            },
            None => Engine::NoLocal,
        },
        VoiceMode::Provider => {
            let id = s.provider_id.ok_or_else(|| {
                Error::new(
                    ErrorKind::Validation,
                    "Choose a model provider for voice in My Bragnan → Voice.",
                )
            })?;
            let (row, cfg) =
                crate::providers::config(tx, env, scope, id)
                    .await
                    .map_err(|e| match e.kind {
                        // Its owner stopped sharing it.
                        ErrorKind::NotFound => Error::new(
                            ErrorKind::Validation,
                            "The provider chosen for voice is no longer available. Choose another in \
                         My Bragnan → Voice.",
                        ),
                        _ => e,
                    })?;
            if !row.enabled {
                return Err(Error::new(
                    ErrorKind::Validation,
                    "The provider chosen for voice is turned off.",
                ));
            }
            let kind = cfg.kind;
            let provider = bragnan_providers::build(cfg, mode)
                .map_err(|e| Error::new(ErrorKind::Validation, e.message))?;
            // What nobody chose is one of the models the service still has.
            let (stt, tts, _) = provider_defaults(kind);
            let mut settings = s.clone();
            if settings.stt_model.is_none() {
                settings.stt_model = usual(&row, ModelUse::Transcription, stt);
            }
            if settings.tts_model.is_none() {
                settings.tts_model = usual(&row, ModelUse::Speech, tts);
            }
            Engine::Provider {
                provider,
                kind,
                settings,
            }
        }
    };
    Ok((s, engine))
}

fn provider_error(e: bragnan_providers::ProviderError) -> Error {
    let kind = match e.kind {
        bragnan_providers::ErrorKind::Unsupported
        | bragnan_providers::ErrorKind::BadRequest
        | bragnan_providers::ErrorKind::ModelNotFound => ErrorKind::Validation,
        bragnan_providers::ErrorKind::RateLimited => ErrorKind::RateLimited,
        _ => ErrorKind::Unavailable,
    };
    Error::new(kind, format!("The voice provider refused: {}", e.message))
}

/// Turns a recording into text with a provider.
pub async fn transcribe_with(
    provider: &dyn bragnan_providers::ChatProvider,
    kind: ProviderKind,
    s: &Settings,
    audio: Vec<u8>,
    mime: &str,
    language: Option<String>,
) -> Result<String, Error> {
    let model = writes_down(kind, s).ok_or_else(|| {
        Error::new(
            ErrorKind::Validation,
            "Choose a transcription model in My Bragnan → Voice.",
        )
    })?;
    let t = provider
        .transcribe(TranscribeRequest {
            model,
            audio,
            mime: mime.to_owned(),
            language,
        })
        .await
        .map_err(provider_error)?;
    Ok(t.text)
}

/// Writes down a voice message received outside the app, where no browser can listen: with what the person
/// chose, or with the voice models of the instance when they left it to their browser. `None` when nothing
/// can listen: a provider that costs money is never picked for them.
pub async fn listen(
    db: &bragnan_db::Db,
    env: &Envelope,
    mode: InstanceMode,
    scope: Scope,
    local: Option<&crate::voice_local::LocalVoice>,
    audio: Vec<u8>,
    mime: &str,
) -> Result<Option<String>, Error> {
    let mut tx = db.scoped(scope).await?;
    let (settings, engine) = engine(&mut tx, env, mode, scope, local).await?;
    tx.commit().await.map_err(db_err)?;
    match (engine, local) {
        (
            Engine::Provider {
                provider,
                kind,
                settings,
            },
            _,
        ) => transcribe_with(provider.as_ref(), kind, &settings, audio, mime, None)
            .await
            .map(Some),
        (Engine::Local { service, settings }, _) => {
            transcribe_local(&service, &settings, audio, None).await.map(Some)
        }
        (Engine::Browser, Some(service)) => {
            let status = service.status().await?;
            if crate::voice_local::pick_stt(&status, None).is_none() {
                return Ok(None);
            }
            let settings = Settings {
                stt_model: None,
                ..settings
            };
            transcribe_local(service, &settings, audio, None).await.map(Some)
        }
        (Engine::Browser | Engine::NoLocal, _) => Ok(None),
    }
}

/// Turns a recording into text with the instance's voice service.
pub async fn transcribe_local(
    service: &crate::voice_local::LocalVoice,
    s: &Settings,
    audio: Vec<u8>,
    language: Option<&str>,
) -> Result<String, Error> {
    let model = local_ear(service, s).await?;
    service.transcribe(&model, audio, language).await
}

/// The model of this server that writes down speech for this person.
pub async fn local_ear(service: &crate::voice_local::LocalVoice, s: &Settings) -> Result<String, Error> {
    let status = service.status().await?;
    crate::voice_local::pick_stt(&status, s.stt_model.as_deref()).ok_or_else(|| {
        Error::new(
            ErrorKind::Unavailable,
            "No speech-to-text model is installed on this instance: an administrator adds one in Administration → Voice models.",
        )
    })
}

/// Reads text aloud with the instance's voice service: a WAV file.
pub async fn speak_local(
    service: &crate::voice_local::LocalVoice,
    s: &Settings,
    text: &str,
    language: Option<&str>,
    only_language: bool,
) -> Result<Vec<u8>, Error> {
    let status = service.status().await?;
    if let Some(l) = language.filter(|_| only_language) {
        let voice = crate::voice_local::voice_of(&status, s.voice.as_deref(), l)
            .ok_or_else(|| Error::field("language", "no_voice_speaks"))?;
        return service.speak(&voice, text, s.rate).await;
    }
    let voice = crate::voice_local::pick_voice(&status, s.voice.as_deref(), language).ok_or_else(|| {
        Error::new(
            ErrorKind::Unavailable,
            "No voice is installed on this instance: an administrator adds one in Administration → Voice models.",
        )
    })?;
    service.speak(&voice, text, s.rate).await
}

/// Reads text aloud with a provider: `(mime, audio)`.
pub async fn speak_with(
    provider: &dyn bragnan_providers::ChatProvider,
    kind: ProviderKind,
    s: &Settings,
    text: &str,
) -> Result<(String, Vec<u8>), Error> {
    let (_, tts, voice) = provider_defaults(kind);
    let model = s
        .tts_model
        .clone()
        .or_else(|| tts.map(str::to_owned))
        .ok_or_else(|| {
            Error::new(
                ErrorKind::Validation,
                "This provider has no speech model: choose another mode or provider.",
            )
        })?;
    let voice = s
        .voice
        .clone()
        .or_else(|| voice.map(str::to_owned))
        .unwrap_or_else(|| "alloy".into());
    let speech = provider
        .speak(SpeechRequest {
            model,
            text: text.to_owned(),
            voice,
        })
        .await
        .map_err(provider_error)?;
    Ok((speech.mime, speech.audio))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_provider_with_speech_has_a_default_voice() {
        for kind in [
            ProviderKind::Openai,
            ProviderKind::OpenaiCompatible,
            ProviderKind::Fake,
        ] {
            let (stt, tts, voice) = provider_defaults(kind);
            assert!(stt.is_some() && tts.is_some() && voice.is_some(), "{kind:?}");
        }
        assert_eq!(provider_defaults(ProviderKind::Deepseek), (None, None, None));
    }
}
