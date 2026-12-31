//! Voice (VO-001, ADR-0031): each person's choice of how speech is turned into text and back.
//!
//! - `system`: the browser's or device's own features (Web Speech); nothing reaches the instance
//!   but the text. The browser may send audio to its vendor: the settings say so.
//! - `local`: the instance's voice service (whisper.cpp and Piper, [`crate::voice_local`]); audio
//!   never leaves the instance. `stt_model` and `voice` are catalog IDs there.
//! - `provider`: one of the person's model providers, chosen on purpose (billed by the provider).
//!
//! What writes down what they say and what reads the answers aloud are two choices (ADR-0287). For the first, who
//! chose nothing has what the administrators chose for everyone ([`Dictation`]).
//!
//! Audio is never stored: it is passed through and dropped.

use bragnan_core::config::{Config, Dictation, DictationBy, Mode as InstanceMode};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err};
use bragnan_providers::{ModelUse, ProviderKind, SpeechRequest, TranscribeRequest};
use bragnan_vault::Envelope;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model_ends::usual;
use crate::usage::{CallUsage, Made};
use crate::voice_local::LocalVoice;

/// Longest text read aloud at once.
pub const MAX_SPEAK_CHARS: usize = 4000;
/// Largest recording accepted (about ten minutes of compressed speech).
pub const MAX_AUDIO_BYTES: usize = 20 * 1024 * 1024;

/// What this instance listens and speaks with.
#[derive(Clone)]
pub struct Means {
    pub mode: InstanceMode,
    /// Its voice service, when it has one.
    pub local: Option<LocalVoice>,
    /// What writes down what people say, for who chose nothing.
    pub everyone: Dictation,
}

impl Means {
    pub fn new(mode: InstanceMode, local: Option<LocalVoice>) -> Self {
        Self {
            mode,
            local,
            everyone: Dictation::default(),
        }
    }

    pub fn from_config(cfg: &Config) -> Self {
        Self {
            everyone: cfg.dictation.clone(),
            ..Self::new(cfg.mode, LocalVoice::from_config(cfg))
        }
    }
}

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
    /// What writes down what they say. When `as_instance`, it is what the administrators chose, and what is sent here
    /// with it changes nothing.
    pub mode: VoiceMode,
    /// What the administrators chose for everyone writes down what they say (ADR-0287).
    #[serde(default)]
    pub as_instance: bool,
    /// Provider mode: the provider that writes it down.
    pub provider_id: Option<Uuid>,
    /// The model that writes it down (the usual one when empty).
    pub stt_model: Option<String>,
    /// What reads the answers aloud; as `mode` when absent.
    #[serde(default)]
    pub speak_mode: Option<VoiceMode>,
    /// The provider that reads them aloud, when a provider does.
    #[serde(default)]
    pub speak_provider_id: Option<Uuid>,
    /// Its model (the usual one when empty).
    pub tts_model: Option<String>,
    /// The name of the voice that reads (the default one, a female voice when there is one, when empty).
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
            as_instance: true,
            provider_id: None,
            stt_model: None,
            speak_mode: Some(VoiceMode::System),
            speak_provider_id: None,
            tts_model: None,
            voice: None,
            rate: 1.0,
            speak_replies: false,
            conversation: false,
        }
    }
}

impl Settings {
    /// What reads the answers aloud.
    pub fn speaks_with(&self) -> VoiceMode {
        self.speak_mode.unwrap_or(self.mode)
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    mode: String,
    as_instance: bool,
    provider_id: Option<Uuid>,
    stt_model: Option<String>,
    speak_mode: String,
    speak_provider_id: Option<Uuid>,
    tts_model: Option<String>,
    voice: Option<String>,
    rate: f32,
    speak_replies: bool,
    conversation: bool,
}

/// The caller's settings as they chose them (the defaults when they never did).
pub async fn settings(tx: &mut Tx) -> Result<Settings, Error> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT mode, as_instance, provider_id, stt_model, speak_mode, speak_provider_id, tts_model, voice, rate,
                speak_replies, conversation
           FROM voice_settings WHERE user_id = app_user()",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.map_or_else(Settings::default, |r| Settings {
        mode: VoiceMode::parse(&r.mode),
        as_instance: r.as_instance,
        provider_id: r.provider_id,
        stt_model: r.stt_model,
        speak_mode: Some(VoiceMode::parse(&r.speak_mode)),
        speak_provider_id: r.speak_provider_id,
        tts_model: r.tts_model,
        voice: r.voice,
        rate: r.rate,
        speak_replies: r.speak_replies,
        conversation: r.conversation,
    }))
}

/// What writes down speech for who chose nothing: what the administrators chose, or the device of each person while
/// that is not there (a voice service turned off, a provider nobody shares any more).
pub async fn for_everyone(
    tx: &mut Tx,
    means: &Means,
) -> Result<(VoiceMode, Option<Uuid>, Option<String>), Error> {
    let chosen = &means.everyone;
    Ok(match chosen.by {
        DictationBy::Server if means.local.is_some() => (VoiceMode::Local, None, chosen.model.clone()),
        DictationBy::Provider => match chosen.provider {
            Some(id) if hears(tx, id).await? => (VoiceMode::Provider, Some(id), chosen.model.clone()),
            _ => (VoiceMode::System, None, None),
        },
        DictationBy::Server | DictationBy::Device => (VoiceMode::System, None, None),
    })
}

/// Whether a provider the caller can use writes down speech.
async fn hears(tx: &mut Tx, id: Uuid) -> Result<bool, Error> {
    match crate::providers::get(tx, id).await {
        Ok(p) => {
            Ok(p.enabled && ProviderKind::parse(&p.kind).is_some_and(|k| k.capabilities().transcription))
        }
        Err(e) if e.kind == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// The caller's settings as they apply now: with what the administrators chose, for who left it to them.
pub async fn current(tx: &mut Tx, means: &Means) -> Result<Settings, Error> {
    let mut s = settings(tx).await?;
    if s.as_instance {
        (s.mode, s.provider_id, s.stt_model) = for_everyone(tx, means).await?;
    }
    Ok(s)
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
    // An app that knows one choice for both says the provider of both.
    let (speaks, speaks_by) = match s.speak_mode {
        Some(mode) => (mode, s.speak_provider_id),
        None => (s.mode, s.provider_id),
    };
    let mine = !s.as_instance;
    let s = Settings {
        mode: if mine { s.mode } else { VoiceMode::System },
        provider_id: s.provider_id.filter(|_| mine && s.mode == VoiceMode::Provider),
        stt_model: clean(s.stt_model, "stt_model", 200)?.filter(|_| mine && s.mode != VoiceMode::System),
        speak_mode: Some(speaks),
        speak_provider_id: speaks_by.filter(|_| speaks == VoiceMode::Provider),
        tts_model: clean(s.tts_model, "tts_model", 200)?.filter(|_| speaks == VoiceMode::Provider),
        voice: clean(s.voice, "voice", 200)?,
        ..s
    };
    for (mode, id, field) in [
        (s.mode, s.provider_id, "provider_id"),
        (speaks, s.speak_provider_id, "speak_provider_id"),
    ] {
        if mode != VoiceMode::Provider {
            continue;
        }
        let Some(id) = id else {
            return Err(Error::field(field, "required"));
        };
        // One the caller can use (RLS), enabled, that can do voice.
        let p = crate::providers::get(tx, id)
            .await
            .map_err(|_| Error::field(field, "invalid"))?;
        let caps = ProviderKind::parse(&p.kind).map(ProviderKind::capabilities);
        if !p.enabled || !caps.is_some_and(|c| c.transcription || c.speech) {
            return Err(Error::field(field, "no_voice"));
        }
    }
    sqlx::query(
        "INSERT INTO voice_settings (user_id, tenant_id, mode, as_instance, provider_id, stt_model, speak_mode,
                                     speak_provider_id, tts_model, voice, rate, speak_replies, conversation)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (user_id) DO UPDATE SET mode = EXCLUDED.mode, as_instance = EXCLUDED.as_instance,
             provider_id = EXCLUDED.provider_id, stt_model = EXCLUDED.stt_model, speak_mode = EXCLUDED.speak_mode,
             speak_provider_id = EXCLUDED.speak_provider_id, tts_model = EXCLUDED.tts_model,
             voice = EXCLUDED.voice, rate = EXCLUDED.rate, speak_replies = EXCLUDED.speak_replies,
             conversation = EXCLUDED.conversation, updated_at = now()",
    )
    .bind(scope.user_id)
    .bind(scope.tenant_id)
    .bind(s.mode.as_str())
    .bind(s.as_instance)
    .bind(s.provider_id)
    .bind(&s.stt_model)
    .bind(speaks.as_str())
    .bind(s.speak_provider_id)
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
        service: LocalVoice,
        settings: Settings,
    },
    Provider {
        provider: Box<dyn bragnan_providers::ChatProvider>,
        kind: ProviderKind,
        id: Uuid,
        settings: Settings,
    },
}

/// What writes down speech with the caller's settings.
pub async fn engine(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    means: &Means,
) -> Result<(Settings, Engine), Error> {
    let s = current(tx, means).await?;
    let engine = with(tx, env, scope, means, &s, s.mode, s.provider_id).await?;
    Ok((s, engine))
}

/// What reads aloud with the caller's settings. Asked of this server by an app that knows one choice for both, its
/// voices read.
pub async fn reader(tx: &mut Tx, env: &Envelope, scope: Scope, means: &Means) -> Result<Engine, Error> {
    let s = settings(tx).await?;
    let mode = match s.speaks_with() {
        VoiceMode::System if means.local.is_some() && !s.as_instance && s.mode == VoiceMode::Local => {
            VoiceMode::Local
        }
        mode => mode,
    };
    with(tx, env, scope, means, &s, mode, s.speak_provider_id).await
}

async fn with(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    means: &Means,
    s: &Settings,
    mode: VoiceMode,
    provider: Option<Uuid>,
) -> Result<Engine, Error> {
    Ok(match mode {
        VoiceMode::System => Engine::Browser,
        VoiceMode::Local => match &means.local {
            Some(service) => Engine::Local {
                service: service.clone(),
                settings: s.clone(),
            },
            None => Engine::NoLocal,
        },
        VoiceMode::Provider => {
            let id = provider.ok_or_else(|| {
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
            let provider = bragnan_providers::build(cfg, means.mode)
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
                id,
                settings,
            }
        }
    })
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

/// Writes down with a provider what nobody asked as a request, and counts what it costs (ADR-0287).
/// `seconds`: how long it lasts, when it is known. Refused when a budget is spent.
#[allow(clippy::too_many_arguments)]
pub async fn transcribe_paid(
    db: &bragnan_db::Db,
    scope: Scope,
    provider: &dyn bragnan_providers::ChatProvider,
    kind: ProviderKind,
    id: Uuid,
    s: &Settings,
    audio: Vec<u8>,
    mime: &str,
    language: Option<String>,
    seconds: Option<u32>,
) -> Result<String, Error> {
    unless_spent(db, scope).await?;
    let text = transcribe_with(provider, kind, s, audio, mime, language).await?;
    let made = Made {
        makes: ModelUse::Transcription,
        files: 1,
        seconds,
        characters: 0,
        usd_micros: None,
    };
    count(db, scope, id, writes_down(kind, s), made).await;
    Ok(text)
}

/// Reads aloud with a provider, and counts what it costs: `(mime, audio)`. Refused when a budget is spent.
pub async fn speak_paid(
    db: &bragnan_db::Db,
    scope: Scope,
    provider: &dyn bragnan_providers::ChatProvider,
    kind: ProviderKind,
    id: Uuid,
    s: &Settings,
    text: &str,
) -> Result<(String, Vec<u8>), Error> {
    unless_spent(db, scope).await?;
    let spoken = speak_with(provider, kind, s, text).await?;
    let made = Made {
        makes: ModelUse::Speech,
        files: 1,
        seconds: None,
        characters: text.chars().count() as u32,
        usd_micros: None,
    };
    let model = s
        .tts_model
        .clone()
        .or_else(|| provider_defaults(kind).1.map(str::to_owned));
    count(db, scope, id, model, made).await;
    Ok(spoken)
}

async fn unless_spent(db: &bragnan_db::Db, scope: Scope) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let spent = crate::budgets::spent(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    if spent {
        return Err(Error::field("budget", "spent"));
    }
    Ok(())
}

/// The words or the voice are there: a count that fails does not take them back.
async fn count(db: &bragnan_db::Db, scope: Scope, id: Uuid, model: Option<String>, made: Made) {
    let usage = CallUsage {
        estimated: true,
        made: Some(made),
        ..CallUsage::default()
    };
    let model = model.unwrap_or_default();
    if let Err(e) = crate::usage::record_apart(db, scope, id, &model, &usage).await {
        tracing::warn!(error = %e.message, "voice: recording its usage failed");
    }
}

/// The language the person reads the app in: what they most likely speak, where nothing says it.
async fn language_of(tx: &mut Tx) -> Result<Option<String>, Error> {
    let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(locale.and_then(|l| l.split('-').next().map(str::to_owned)))
}

/// Writes down a voice message received outside the app, where no browser can listen: with what the person
/// chose, or with the voice models of the instance when they left it to their browser. `None` when nothing
/// can listen: a provider that costs money is never picked for them.
pub async fn listen(
    db: &bragnan_db::Db,
    env: &Envelope,
    scope: Scope,
    means: &Means,
    audio: Vec<u8>,
    mime: &str,
) -> Result<Option<String>, Error> {
    let mut tx = db.scoped(scope).await?;
    let (settings, engine) = engine(&mut tx, env, scope, means).await?;
    let speaks = language_of(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let speaks = speaks.as_deref();
    match (engine, &means.local) {
        (
            Engine::Provider {
                provider,
                kind,
                id,
                settings,
            },
            _,
        ) => {
            let provider = provider.as_ref();
            transcribe_paid(db, scope, provider, kind, id, &settings, audio, mime, None, None)
                .await
                .map(Some)
        }
        (Engine::Local { service, settings }, _) => {
            transcribe_local(&service, &settings, audio, None, speaks)
                .await
                .map(Some)
        }
        (Engine::Browser, Some(service)) => {
            let status = service.status().await?;
            if crate::voice_local::pick_stt(&status, None, speaks).is_none() {
                return Ok(None);
            }
            let settings = Settings {
                stt_model: None,
                ..settings
            };
            transcribe_local(service, &settings, audio, None, speaks)
                .await
                .map(Some)
        }
        (Engine::Browser | Engine::NoLocal, _) => Ok(None),
    }
}

/// Turns a recording into text with the instance's voice service. `language`: the one spoken, when it is known;
/// `speaks`: the one this person most likely speaks, which only chooses the model.
pub async fn transcribe_local(
    service: &LocalVoice,
    s: &Settings,
    audio: Vec<u8>,
    language: Option<&str>,
    speaks: Option<&str>,
) -> Result<String, Error> {
    let model = local_ear(service, s, language.or(speaks)).await?;
    service.transcribe(&model, audio, language, false).await
}

/// The words of a recording that goes on, to be shown while the person speaks (ADR-0287): refused at once
/// (`RateLimited`) when the service works for somebody else.
pub async fn preview_local(
    service: &LocalVoice,
    s: &Settings,
    audio: Vec<u8>,
    language: Option<&str>,
) -> Result<String, Error> {
    let model = local_ear(service, s, language).await?;
    service.transcribe(&model, audio, language, true).await
}

/// The model of this server that writes down speech for this person.
pub async fn local_ear(service: &LocalVoice, s: &Settings, language: Option<&str>) -> Result<String, Error> {
    let status = service.status().await?;
    crate::voice_local::pick_stt(&status, s.stt_model.as_deref(), language).ok_or_else(|| {
        let some = status.models.iter().any(|m| m.kind == "stt" && m.installed);
        Error::new(
            ErrorKind::Unavailable,
            if some {
                "No model of this instance understands this language: an administrator adds one that does in Administration → Voice."
            } else {
                "No model that writes down speech is installed on this instance: an administrator adds one in Administration → Voice."
            },
        )
    })
}

/// Reads text aloud with the instance's voice service: a WAV file.
pub async fn speak_local(
    service: &LocalVoice,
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
            "No voice is installed on this instance: an administrator adds one in Administration → Voice.",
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
