//! Voice (VO-001, ADR-0031): each person's voice settings, and speech turned into text and back
//! in the server-side modes (the instance's voice service, or one of their model providers). In
//! the `system` mode the browser does both and nothing comes here but text. Audio is passed
//! through and never stored or logged.

use std::time::Duration;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use bragnan_agent::interpreting::{self, Languages};
use bragnan_agent::voice::{self, Engine, Means, Settings, VoiceMode};
use bragnan_agent::voice_local::{self, Benchmark, LocalStatus};
use bragnan_agent::wake;
use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Tx, audit, db_err};
use bragnan_identity::session::AuthContext;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::runs::CreatedRun,
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct VoiceSettingsDto {
    #[serde(flatten)]
    pub settings: Settings,
    /// What writes down what is said for who chose nothing, as the administrators decided (ADR-0287).
    pub everyone: EveryoneDto,
    /// Whether the instance's voice service is set up (the `local` mode).
    pub local_available: bool,
    /// Whether this person read that the recognition of their browser or phone may send what they say to its
    /// vendor (the `system` mode). It is said once, the first time they dictate.
    pub system_told: bool,
}

#[derive(Serialize, ToSchema)]
pub struct EveryoneDto {
    pub mode: VoiceMode,
    /// The provider, when one writes it down.
    pub provider_id: Option<uuid::Uuid>,
    pub model: Option<String>,
}

/// What this instance listens and speaks with.
fn means(state: &AppState) -> Means {
    Means {
        mode: state.cfg.mode,
        local: state.voice.clone(),
        everyone: state.cfg.dictation.clone(),
    }
}

async fn dto(state: &AppState, tx: &mut Tx) -> Result<VoiceSettingsDto, Error> {
    let means = means(state);
    let (mode, provider_id, model) = voice::for_everyone(tx, &means).await?;
    Ok(VoiceSettingsDto {
        settings: voice::current(tx, &means).await?,
        everyone: EveryoneDto {
            mode,
            provider_id,
            model,
        },
        local_available: state.voice.is_some(),
        system_told: voice::system_told(tx).await?,
    })
}

#[utoipa::path(get, operation_id = "getVoiceSettings", path = "/api/v1/voice/settings", tag = "voice",
    responses((status = 200, body = VoiceSettingsDto)))]
pub async fn get_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<VoiceSettingsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    Ok(Json(dto(&state, &mut tx).await?))
}

/// They read what the recognition of their browser or phone does with what they say: it is not said again, on
/// any device.
#[utoipa::path(post, operation_id = "tellSystemVoice", path = "/api/v1/voice/system-told", tag = "voice",
    responses((status = 200, body = VoiceSettingsDto)))]
pub async fn tell_system(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<VoiceSettingsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    voice::tell_system(&mut tx, ctx.scope()).await?;
    let out = dto(&state, &mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(out))
}

#[utoipa::path(put, operation_id = "setVoiceSettings", path = "/api/v1/voice/settings", tag = "voice",
    request_body = Settings,
    responses((status = 200, body = VoiceSettingsDto), (status = 422, body = Problem)))]
pub async fn set_settings(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Settings>,
) -> ApiResult<Json<VoiceSettingsDto>> {
    if state.voice.is_none() {
        if req.mode == VoiceMode::Local && !req.as_instance {
            return Err(Error::field("mode", "no_local").into());
        }
        if req.speak_mode == Some(VoiceMode::Local) {
            return Err(Error::field("speak_mode", "no_local").into());
        }
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    voice::set(&mut tx, ctx.scope(), req).await?;
    let out = dto(&state, &mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(out))
}

#[derive(Serialize, ToSchema)]
pub struct WakeDto {
    /// Whether this instance lets devices listen for a phrase.
    pub allowed: bool,
    /// The person's phrase; none until they said it on one of their devices.
    pub phrase: Option<wake::Phrase>,
}

/// The phrase that wakes Bragnan. Whether a device listens for it is chosen on that device.
#[utoipa::path(get, operation_id = "getWakePhrase", path = "/api/v1/voice/wake", tag = "voice",
    responses((status = 200, body = WakeDto)))]
pub async fn get_wake(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<WakeDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let phrase = wake::get(&mut tx).await?;
    Ok(Json(WakeDto {
        allowed: state.cfg.wake_phrase,
        phrase: phrase.filter(|_| state.cfg.wake_phrase),
    }))
}

/// Keeps the phrase and its sounds, heard on one of the person's devices, for all of them.
#[utoipa::path(put, operation_id = "setWakePhrase", path = "/api/v1/voice/wake", tag = "voice",
    request_body = wake::Phrase,
    responses((status = 200, body = WakeDto), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn set_wake(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<wake::Phrase>,
) -> ApiResult<Json<WakeDto>> {
    if !state.cfg.wake_phrase {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This instance does not let devices listen for a phrase: an administrator decides it in Administration → Voice.",
        )
        .into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let phrase = wake::set(&mut tx, ctx.scope(), req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(WakeDto {
        allowed: true,
        phrase: Some(phrase),
    }))
}

/// Forgets the phrase: no device listens any more.
#[utoipa::path(delete, operation_id = "forgetWakePhrase", path = "/api/v1/voice/wake", tag = "voice",
    responses((status = 204)))]
pub async fn forget_wake(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    wake::forget(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct TranscribeQuery {
    /// The language spoken (ISO 639-1, such as `en` or `fr`); detected when absent.
    pub language: Option<String>,
    /// How many seconds it lasts, as the app measured it: what a provider asks for is counted with it.
    pub seconds: Option<u32>,
    /// The recording goes on: its words so far, to be shown while the person speaks. Only with the voice of the
    /// instance (a provider would be paid twice), and `429` when it works for somebody else.
    #[serde(default)]
    pub preview: bool,
}

#[derive(Serialize, ToSchema)]
pub struct TranscriptDto {
    pub text: String,
}

fn browser_mode() -> Error {
    Error::new(
        ErrorKind::Conflict,
        "Your browser handles speech in this mode: choose the instance's voice or a provider in My Bragnan → Voice.",
    )
}

fn no_local() -> Error {
    Error::new(
        ErrorKind::Unavailable,
        "The instance's voice service is not set up.",
    )
}

/// How long speech may take: a little more than the voice service is given, so that its own answer says what went
/// wrong. The web server in front waits a little longer still (`API_WAIT_MS` of `apps/web/next.config.ts`).
pub const ANSWERS_WITHIN: Duration = Duration::from_secs(310);

/// Turns a recording (the request body, an `audio/*` type) into text, with the caller's voice
/// settings. The audio is not kept.
#[utoipa::path(post, operation_id = "transcribeVoice", path = "/api/v1/voice/transcribe", tag = "voice",
    params(TranscribeQuery),
    request_body(content = Vec<u8>, content_type = "audio/webm", description = "The recording (audio/webm, audio/ogg, audio/wav, audio/mpeg or audio/mp4)"),
    responses((status = 200, body = TranscriptDto), (status = 409, body = Problem), (status = 413, body = Problem),
              (status = 422, body = Problem), (status = 503, body = Problem)))]
pub async fn transcribe(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<TranscribeQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<TranscriptDto>> {
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if !matches!(
        mime.as_str(),
        "audio/webm" | "audio/ogg" | "audio/wav" | "audio/x-wav" | "audio/mpeg" | "audio/mp4"
    ) {
        return Err(Error::field("content_type", "unsupported").into());
    }
    if body.is_empty() {
        return Err(Error::field("body", "empty").into());
    }
    if body.len() > voice::MAX_AUDIO_BYTES {
        return Err(Error::new(ErrorKind::PayloadTooLarge, "The recording is too long.").into());
    }
    let language = q
        .language
        .filter(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase()));
    let (_, engine) = {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        voice::engine(&mut tx, &state.envelope, ctx.scope(), &means(&state)).await?
    };
    let text = match engine {
        Engine::Browser => return Err(browser_mode().into()),
        Engine::NoLocal => return Err(no_local().into()),
        Engine::Local { service, settings } if q.preview => {
            voice::preview_local(&service, &settings, body.to_vec(), language.as_deref()).await?
        }
        Engine::Provider { .. } if q.preview => return Err(Error::field("preview", "not_allowed").into()),
        Engine::Local { service, settings } => {
            voice::transcribe_local(&service, &settings, body.to_vec(), language.as_deref(), None).await?
        }
        Engine::Provider {
            provider,
            kind,
            id,
            settings,
        } => {
            // No more than the longest recording that is accepted, whatever the app says.
            let seconds = q.seconds.map(|s| s.min(600));
            let (db, scope) = (&state.db, ctx.scope());
            let (provider, audio) = (provider.as_ref(), body.to_vec());
            voice::transcribe_paid(
                db, scope, provider, kind, id, &settings, audio, &mime, language, seconds,
            )
            .await?
        }
    };
    Ok(Json(TranscriptDto { text }))
}

#[derive(Deserialize, ToSchema)]
pub struct SpeakRequest {
    /// What to read aloud (at most 4,000 characters; longer text is cut).
    pub text: String,
    /// Its language (ISO 639-1), to choose a voice when none is set.
    #[serde(default)]
    pub language: Option<String>,
    /// Refuse (`no_voice_speaks`) rather than read it with a voice of another language: the person who listens
    /// understands no other.
    #[serde(default)]
    pub only_language: bool,
}

/// Reads text aloud with the caller's voice settings: the audio itself (`audio/wav` or
/// `audio/mpeg`), not kept. With the instance's voice the speaking rate is applied already;
/// with a provider the player applies it.
#[utoipa::path(post, operation_id = "speakVoice", path = "/api/v1/voice/speak", tag = "voice",
    request_body = SpeakRequest,
    responses((status = 200, description = "The speech", content_type = "audio/mpeg"), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 503, body = Problem)))]
pub async fn speak(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SpeakRequest>,
) -> ApiResult<impl IntoResponse> {
    let text: String = req.text.trim().chars().take(voice::MAX_SPEAK_CHARS).collect();
    if text.is_empty() {
        return Err(Error::field("text", "required").into());
    }
    let engine = {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        voice::reader(&mut tx, &state.envelope, ctx.scope(), &means(&state)).await?
    };
    // `pt-BR` is read by a voice of `pt`.
    let language = req
        .language
        .as_deref()
        .and_then(|l| l.split('-').next())
        .filter(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase()));
    if req.only_language && language.is_none() {
        return Err(Error::field("language", "invalid").into());
    }
    let (mime, audio) = match engine {
        Engine::Browser => return Err(browser_mode().into()),
        Engine::NoLocal => return Err(no_local().into()),
        Engine::Local { service, settings } => (
            "audio/wav".to_owned(),
            voice::speak_local(&service, &settings, &text, language, req.only_language).await?,
        ),
        Engine::Provider {
            provider,
            kind,
            id,
            settings,
        } => {
            let (db, scope) = (&state.db, ctx.scope());
            voice::speak_paid(db, scope, provider.as_ref(), kind, id, &settings, &text).await?
        }
    };
    let mime = if mime.starts_with("audio/") {
        mime
    } else {
        "audio/mpeg".into()
    };
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        audio,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct InterpretRequest {
    /// What was just said, in the language `from`.
    #[schema(max_length = 4000)]
    pub text: String,
    /// The language it was said in, and that of the other person (ISO 639-1, such as `fr`).
    pub from: String,
    pub to: String,
    /// The conversation of what was said before, given back by the first call: a name or a "she" is understood.
    #[serde(default)]
    pub conversation_id: Option<uuid::Uuid>,
}

/// Interprets between two people, in two languages (ADR-0201): a request of its own, private, without a tool, that
/// knows nothing of the person. Its answer is the same thing in the other language, and nothing else. Follow it,
/// stop it and pay for it as for any other; it is in no list, and deleted like private requests are.
#[utoipa::path(post, operation_id = "interpretSpeech", path = "/api/v1/voice/interpret", tag = "voice",
    request_body = InterpretRequest,
    responses((status = 201, body = CreatedRun), (status = 403, body = Problem), (status = 422, body = Problem),
              (status = 429, body = Problem)))]
pub async fn interpret(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<InterpretRequest>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    if !state.cfg.features.has(interpreting::FEATURE) {
        return Err(Error::field("text", "feature_off").into());
    }
    let languages = Languages::new(&req.from, &req.to)?;
    let (run, message) =
        interpreting::say(&state.db, ctx.scope(), languages, req.text, req.conversation_id).await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedRun {
            run: run.into(),
            message: message.into(),
        }),
    ))
}

#[derive(Serialize, ToSchema)]
pub struct LocalVoiceDto {
    /// The instance has a voice service (`BRAGNAN_VOICE_URL`).
    pub configured: bool,
    /// It answered just now.
    pub reachable: bool,
    /// The caller may install and remove models.
    pub can_manage: bool,
    /// The machine, the catalog and what is installed (when reachable).
    pub status: Option<LocalStatus>,
    /// Models waiting to be downloaded or being downloaded.
    pub installing: Vec<String>,
    /// Models whose last download failed, with the reason.
    pub failed: Vec<FailedInstall>,
}

#[derive(Serialize, ToSchema)]
pub struct FailedInstall {
    pub model: String,
    pub error: String,
}

async fn install_jobs(state: &AppState) -> Result<(Vec<String>, Vec<FailedInstall>), Error> {
    // The latest attempt for each model, from the last week.
    let rows: Vec<(String, String, Option<String>)> = bragnan_db::sqlx::query_as(
        "SELECT DISTINCT ON (payload->>'model') payload->>'model', status::text, last_error
           FROM jobs WHERE kind = $1 AND created_at > now() - interval '7 days'
          ORDER BY payload->>'model', created_at DESC",
    )
    .bind(voice_local::INSTALL_KIND)
    .fetch_all(state.db.system())
    .await
    .map_err(db_err)?;
    let mut installing = Vec::new();
    let mut failed = Vec::new();
    for (model, status, error) in rows {
        match status.as_str() {
            "queued" | "running" => installing.push(model),
            "dead" => failed.push(FailedInstall {
                model,
                error: error
                    .unwrap_or_default()
                    .trim_start_matches("permanent: ")
                    .trim_start_matches("retryable: ")
                    .chars()
                    .take(300)
                    .collect(),
            }),
            _ => {}
        }
    }
    Ok((installing, failed))
}

/// The instance's voice service: the machine it runs on, how fit it is for each model, and what is
/// installed. Anyone signed in may look (to choose a voice); administrators manage the models.
#[utoipa::path(get, operation_id = "getLocalVoice", path = "/api/v1/voice/local", tag = "voice",
    responses((status = 200, body = LocalVoiceDto)))]
pub async fn local(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<LocalVoiceDto>> {
    let Some(service) = state.voice.as_ref() else {
        return Ok(Json(LocalVoiceDto {
            configured: false,
            reachable: false,
            can_manage: ctx.can(Capability::Models),
            status: None,
            installing: vec![],
            failed: vec![],
        }));
    };
    let status = service.status().await.ok();
    let (installing, failed) = install_jobs(&state).await?;
    // A download that finished is no longer waiting, whatever its job says.
    let installed = |id: &str| {
        status
            .as_ref()
            .is_some_and(|s| s.models.iter().any(|m| m.id == id && m.installed))
    };
    Ok(Json(LocalVoiceDto {
        configured: true,
        reachable: status.is_some(),
        can_manage: ctx.can(Capability::Models),
        installing: installing.into_iter().filter(|id| !installed(id)).collect(),
        failed: failed.into_iter().filter(|f| !installed(&f.model)).collect(),
        status,
    }))
}

fn managed(state: &AppState, id: &str) -> Result<voice_local::LocalVoice, Error> {
    let service = state.voice.clone().ok_or_else(no_local)?;
    voice_local::model(id)
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "This model is not in the catalog."))?;
    Ok(service)
}

async fn record(state: &AppState, ctx: &AuthContext, id: &str, action: &str) -> Result<(), Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            target_type: Some("voice_model"),
            target_id: Some(id.to_owned()),
            metadata: json!({}),
            ..AuditEntry::new(action, "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// Downloads a model of the catalog onto the instance's voice service, in the background
/// (administrators). The files come from the catalog's pinned addresses and are kept only when
/// their checksums match.
#[utoipa::path(post, operation_id = "installLocalVoiceModel", path = "/api/v1/voice/local/models/{id}", tag = "voice",
    params(("id" = String, Path)),
    responses((status = 202, description = "Download started"), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 503, body = Problem)))]
pub async fn install(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    managed(&state, &id)?;
    let (installing, _) = install_jobs(&state).await?;
    if !installing.contains(&id) {
        let job = bragnan_queue::NewJob::new("default", voice_local::INSTALL_KIND, json!({ "model": id }))
            .idempotency_key(format!("voice.install:{id}:{}", bragnan_core::ids::new_id()))
            .max_attempts(3);
        state.queue.enqueue(job).await?;
        record(&state, &ctx, &id, "voice.model.install").await?;
    }
    Ok(StatusCode::ACCEPTED)
}

/// Removes a model from the instance's voice service (administrators).
#[utoipa::path(delete, operation_id = "removeLocalVoiceModel", path = "/api/v1/voice/local/models/{id}", tag = "voice",
    params(("id" = String, Path)),
    responses((status = 204, description = "Removed"), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let service = managed(&state, &id)?;
    service.remove(&id).await?;
    record(&state, &ctx, &id, "voice.model.removed").await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Measures an installed model on this machine (administrators): a few seconds of work.
#[utoipa::path(post, operation_id = "benchmarkLocalVoiceModel", path = "/api/v1/voice/local/models/{id}/benchmark", tag = "voice",
    params(("id" = String, Path)),
    responses((status = 200, body = Benchmark), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn benchmark(
    State(state): State<AppState>,
    _: Authed,
    Path(id): Path<String>,
) -> ApiResult<Json<Benchmark>> {
    let service = managed(&state, &id)?;
    Ok(Json(service.benchmark(&id).await?))
}
