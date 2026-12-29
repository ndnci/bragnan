//! What is said in a recording, written down (ADR-0167): a meeting, a lecture, a voice memo, the sound of a video.
//!
//! A recording is cut at its silences, in a process of its own, and each part goes to the engine the person uses for
//! their voice. What is written is kept part by part: a long recording goes on where it stopped, whoever asks, and
//! nothing is sent twice. The words are somebody else's: they are data, like the text of any document.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_providers::{BoxFuture, ChatProvider, ModelUse, ProviderKind, build};
use bragnan_vault::Envelope;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::runs::Run;
use crate::usage::{self, CallRecord, CallUsage, Hold, Made};
use crate::voice::{self, Engine, Settings};
use crate::voice_local::LocalVoice;
use crate::who::{self, Known};
use crate::{providers, routing};

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "recordings";

/// The longest recording that is written down.
pub const MAX_HOURS: u16 = 4;
pub const MAX_SECONDS: f64 = MAX_HOURS as f64 * 3600.0;
/// The largest file: a video of that length is mostly pictures, which are thrown away.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// A part lasts about this long: short enough for every engine, long enough to keep the sense of a sentence.
const PART: f64 = 90.0;
const SHORTEST: f64 = 30.0;
const LONGEST: f64 = 120.0;
/// A part with less sound than this has no word in it; an engine given silence makes words up.
const HEARD: f64 = 0.4;
/// How long a busy service is left alone before the only other try.
const PAUSE: Duration = Duration::from_secs(4);
const CUT_MIME: &str = "audio/flac";
const WAV_MIME: &str = "audio/wav";
const WAV_HEADER: usize = 44;

/// One recording is written down at a time: each may keep the engine and the processor busy for long.
static WRITING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// How long a recording is, and where nobody speaks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    pub seconds: f64,
    pub silences: Vec<(f64, f64)>,
}

/// Reads the sound of a file, in a process of its own: it comes from anyone.
pub trait Sound: Send + Sync {
    fn measure<'a>(&'a self, file: &'a Path) -> BoxFuture<'a, Result<Measured, Unheard>>;
    /// The sound between two moments, as FLAC, 16 kHz, one channel.
    fn cut<'a>(&'a self, file: &'a Path, from: f64, to: f64) -> BoxFuture<'a, Result<Vec<u8>, Unheard>>;
}

/// Why a recording is not written down, or not whole.
#[derive(Debug)]
pub enum Unheard {
    /// Nothing here turns speech into text.
    NoEngine,
    /// There is no sound to read in the file, and why.
    Unreadable(String),
    TooLong,
    /// Nobody speaks in it.
    Silent,
    Budget(String),
    /// The engine failed, in its words.
    Engine(String),
    Cancelled,
    Internal(Error),
}

impl Unheard {
    /// Stable, for the apps: they have the sentence in every language.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoEngine => "no_engine",
            Self::Unreadable(_) => "unreadable",
            Self::TooLong => "too_long",
            Self::Silent => "silent",
            Self::Budget(_) => "budget",
            Self::Engine(_) => "engine_failed",
            Self::Cancelled => "cancelled",
            Self::Internal(_) => "internal",
        }
    }
}

impl std::fmt::Display for Unheard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoEngine => f.write_str(
                "nothing set up here turns speech into text: a provider that does it can be chosen in My Bragnan → \
                 Voice, or an administrator can add a voice model to this server in Administration → Voice models",
            ),
            Self::Unreadable(why) => write!(f, "its sound could not be read: {why}"),
            Self::TooLong => write!(f, "it lasts more than {MAX_HOURS} hours"),
            Self::Silent => f.write_str("nobody speaks in it"),
            Self::Budget(why) => write!(f, "writing it down would go over a spending limit: {why}"),
            Self::Engine(why) => write!(f, "what turns speech into text failed: {why}"),
            Self::Cancelled => f.write_str("it was stopped"),
            Self::Internal(e) => write!(f, "{}", e.message),
        }
    }
}

impl From<Error> for Unheard {
    fn from(e: Error) -> Self {
        Self::Internal(e)
    }
}

/// What was said from a moment on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub at: f64,
    pub text: String,
    /// Who says it: the number of their voice, from one, where this server tells voices apart (ADR-0226).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<u16>,
}

/// Whether somebody else than the first voice speaks.
fn several(lines: &[Line]) -> bool {
    lines.iter().any(|l| l.voice.is_some_and(|v| v > 1))
}

/// Lines as people and models read them: each with the moment it begins at, and with its voice when several people
/// speak. `voice` is the word for one, in the language of who reads.
pub fn read(lines: &[Line], voice: &str) -> Vec<String> {
    let several = several(lines);
    let said = lines.iter().map(|l| {
        let who = l
            .voice
            .filter(|_| several)
            .map(|n| format!("{voice} {n}: "))
            .unwrap_or_default();
        format!("[{}] {who}{}", clock(l.at as i32), l.text)
    });
    said.collect()
}

/// A recording, as far as it is written down.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Transcript {
    pub id: Uuid,
    pub seconds: i32,
    pub parts: Json<Vec<(f64, f64)>>,
    pub done: i32,
    pub lines: Json<Vec<Line>>,
    pub engine: Option<String>,
    /// The voices heard so far; none once it is whole.
    pub voices: Option<Json<Vec<Known>>>,
}

impl Transcript {
    pub fn whole(&self) -> bool {
        self.done as usize >= self.parts.len()
    }

    pub fn several_voices(&self) -> bool {
        several(&self.lines)
    }

    /// Up to which second it is written down.
    pub fn written(&self) -> i32 {
        match self.parts.get(self.done as usize) {
            Some((from, _)) => *from as i32,
            None => self.seconds,
        }
    }

    /// The words, each part with the moment it begins at.
    pub fn text(&self) -> String {
        read(&self.lines, "Voice").join("\n\n")
    }
}

/// `1:02:03`, or `02:03` under an hour.
pub fn clock(seconds: i32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Whether a file has sound to write down.
pub fn has_sound(mime: &str) -> bool {
    mime.starts_with("audio/")
        || matches!(
            mime,
            "video/mp4" | "video/webm" | "video/quicktime" | "video/x-matroska" | "video/ogg"
        )
}

/// Where a recording is cut: at the silence nearest to [`PART`], and in the middle of the words when nobody stops
/// speaking. The parts where nothing is heard are left out.
pub fn parts(m: &Measured) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut at = 0.0;
    while at < m.seconds {
        let to = if m.seconds - at <= LONGEST {
            m.seconds
        } else {
            let far = |t: &f64| (t - at - PART).abs();
            m.silences
                .iter()
                .map(|(from, to)| f64::midpoint(*from, *to))
                .filter(|t| (at + SHORTEST..=at + LONGEST).contains(t))
                .min_by(|a, b| far(a).total_cmp(&far(b)))
                .unwrap_or(at + PART)
        };
        let silent: f64 = m
            .silences
            .iter()
            .map(|(a, b)| (b.min(to) - a.max(at)).max(0.0))
            .sum();
        if to - at - silent > HEARD {
            out.push((at, to));
        }
        at = to;
    }
    out
}

/// For whom a recording is written down, and the run it counts for.
#[derive(Clone, Copy)]
pub struct Writer<'a> {
    pub db: &'a Db,
    pub envelope: &'a Envelope,
    pub scope: Scope,
    pub run: &'a Run,
    pub step_id: Option<Uuid>,
    pub cancel: &'a CancellationToken,
}

/// Where the sound goes.
enum Ear {
    Local {
        service: LocalVoice,
        settings: Settings,
    },
    Provider {
        provider: Box<dyn ChatProvider>,
        kind: ProviderKind,
        /// `None` for the offline model of test and demo mode (nothing to bill).
        id: Option<Uuid>,
        model: String,
        settings: Settings,
    },
}

/// Who writes down a recording: the engine, and what tells voices apart when this server has it.
struct Listener {
    ear: Ear,
    who: Option<(LocalVoice, String)>,
}

/// Where the sound of a part comes from again, when it is cut where another voice begins.
enum Source<'a> {
    File {
        sound: &'a dyn Sound,
        file: &'a Path,
        from: f64,
    },
    Wav(&'a [u8]),
}

impl Source<'_> {
    async fn slice(&self, from: f64, to: f64) -> Result<(Vec<u8>, &'static str), Unheard> {
        match self {
            Self::File {
                sound,
                file,
                from: at,
            } => Ok((sound.cut(file, at + from, at + to).await?, CUT_MIME)),
            Self::Wav(wav) => Ok((slice_wav(wav, from, to), WAV_MIME)),
        }
    }
}

/// A piece of a sound in 16 bits, one channel, 16 kHz, with the header it had.
fn slice_wav(wav: &[u8], from: f64, to: f64) -> Vec<u8> {
    const SECOND: f64 = 32_000.0;
    let at = |t: f64| ((WAV_HEADER as f64 + t.max(0.0) * SECOND) as usize & !1).min(wav.len());
    let sound = &wav[at(from)..at(to).max(at(from))];
    let mut out = wav[..WAV_HEADER.min(wav.len())].to_vec();
    if out.len() == WAV_HEADER {
        let size = u32::try_from(sound.len()).unwrap_or(u32::MAX);
        out[4..8].copy_from_slice(&size.saturating_add(36).to_le_bytes());
        out[40..44].copy_from_slice(&size.to_le_bytes());
    }
    out.extend_from_slice(sound);
    out
}

/// Writes down recordings, where the instance allows it.
#[derive(Clone)]
pub struct Ears {
    sound: Arc<dyn Sound>,
    local: Option<LocalVoice>,
    mode: Mode,
}

const COLUMNS: &str = "id, seconds, parts, done, lines, engine, voices";

/// What is already written down of the recording with this content.
pub async fn get(tx: &mut Tx, scope: Scope, sha256: &str) -> Result<Option<Transcript>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM transcripts WHERE user_id = $1 AND sha256 = $2"
    )))
    .bind(scope.user_id)
    .bind(sha256)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

impl Ears {
    pub fn new(sound: Arc<dyn Sound>, local: Option<LocalVoice>, mode: Mode) -> Self {
        Self { sound, local, mode }
    }

    /// Writes down what is left of a recording, as far as it goes until `until`. What was written before a failure is
    /// kept: it is an error only when nothing was.
    pub async fn write(
        &self,
        w: Writer<'_>,
        sha256: &str,
        file: &Path,
        until: Instant,
    ) -> Result<(Transcript, Option<Unheard>), Unheard> {
        let left = until.saturating_duration_since(Instant::now());
        let _turn = tokio::select! {
            turn = tokio::time::timeout(left, WRITING.acquire()) => turn
                .map_err(|_| Unheard::Engine("another recording is being written down, try again in a few minutes".into()))?
                .map_err(Error::internal)?,
            () = w.cancel.cancelled() => return Err(Unheard::Cancelled),
        };
        let mut known = self.begun(&w, sha256, file).await?;
        let mut stopped = None;
        if !known.whole() {
            match self.listener(&w).await {
                Ok(ear) => {
                    while !known.whole() && Instant::now() < until {
                        match self.next(&w, &ear, file, &known).await {
                            Ok(more) => known = more,
                            Err(why) => {
                                stopped = Some(why);
                                break;
                            }
                        }
                    }
                }
                Err(why) => stopped = Some(why),
            }
        }
        match stopped {
            Some(Unheard::Cancelled) => Err(Unheard::Cancelled),
            Some(why) if known.lines.is_empty() => Err(why),
            None if known.whole() && known.lines.is_empty() => Err(Unheard::Silent),
            stopped => Ok((known, stopped)),
        }
    }

    /// Whether something turns speech into text for this person.
    pub async fn ready(&self, w: &Writer<'_>) -> Result<(), Unheard> {
        self.ear(w).await.map(drop)
    }

    /// The words of a sound that is here and kept nowhere, as WAV: a part of a call (ADR-0222) that begins `at`.
    /// `known` holds the voices already heard in it.
    pub async fn words(
        &self,
        w: &Writer<'_>,
        wav: Vec<u8>,
        at: f64,
        seconds: f64,
        known: &mut Vec<Known>,
    ) -> Result<Vec<Line>, Unheard> {
        let listener = self.listener(w).await?;
        let source = Source::Wav(&wav);
        tokio::select! {
            lines = said(w, &listener, &source, (wav.clone(), WAV_MIME), (at, seconds), known) => lines,
            () = w.cancel.cancelled() => Err(Unheard::Cancelled),
        }
    }

    /// The transcript as it was left, or a new one, measured and cut.
    async fn begun(&self, w: &Writer<'_>, sha256: &str, file: &Path) -> Result<Transcript, Unheard> {
        let mut tx = w.db.scoped(w.scope).await?;
        let known = get(&mut tx, w.scope, sha256).await?;
        tx.commit().await.map_err(db_err)?;
        if let Some(known) = known {
            return Ok(known);
        }
        let measured = self.sound.measure(file).await?;
        if measured.seconds > MAX_SECONDS {
            return Err(Unheard::TooLong);
        }
        let parts = parts(&measured);
        if parts.is_empty() {
            return Err(Unheard::Silent);
        }
        let mut tx = w.db.scoped(w.scope).await?;
        let new = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO transcripts (id, tenant_id, user_id, sha256, seconds, parts) VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (user_id, sha256) DO UPDATE SET updated_at = now() RETURNING {COLUMNS}"
        )))
        .bind(new_id())
        .bind(w.scope.tenant_id)
        .bind(w.scope.user_id)
        .bind(sha256)
        .bind(measured.seconds.ceil() as i32)
        .bind(Json(parts))
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(new)
    }

    /// Writes down the next part.
    async fn next(
        &self,
        w: &Writer<'_>,
        listener: &Listener,
        file: &Path,
        known: &Transcript,
    ) -> Result<Transcript, Unheard> {
        let (from, to) = known.parts[known.done as usize];
        let flac = self.sound.cut(file, from, to).await?;
        let mut voices = known.voices.clone().map(|v| v.0).unwrap_or_default();
        let source = Source::File {
            sound: self.sound.as_ref(),
            file,
            from,
        };
        let new = tokio::select! {
            lines = said(w, listener, &source, (flac, CUT_MIME), (from, to - from), &mut voices) => lines?,
            () = w.cancel.cancelled() => return Err(Unheard::Cancelled),
        };
        let mut lines = known.lines.0.clone();
        lines.extend(new);
        // The prints of the voices serve until the last part, and are forgotten with it.
        let last = known.done as usize + 1 >= known.parts.len();
        let voices = (!last && !voices.is_empty()).then_some(Json(voices));
        let mut tx = w.db.scoped(w.scope).await?;
        // Another worker may have written this part meanwhile: its words stay.
        sqlx::query(
            "UPDATE transcripts SET lines = $3, done = done + 1, engine = $4, voices = $5, updated_at = now()
             WHERE id = $1 AND done = $2",
        )
        .bind(known.id)
        .bind(known.done)
        .bind(Json(lines))
        .bind(listener.ear.name())
        .bind(voices)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        let now = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM transcripts WHERE id = $1"
        )))
        .bind(known.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        // The file was deleted for good while it was read.
        now.ok_or(Unheard::Cancelled)
    }

    async fn listener(&self, w: &Writer<'_>) -> Result<Listener, Unheard> {
        let ear = self.ear(w).await?;
        let mut who = None;
        if let Some(service) = &self.local
            && let Ok(status) = service.status().await
        {
            who = crate::voice_local::pick_who(&status).map(|model| (service.clone(), model));
        }
        Ok(Listener { ear, who })
    }

    /// The engine the person chose for their voice; for whom their browser listens, the voice service of this server,
    /// else a provider they have that writes down speech.
    async fn ear(&self, w: &Writer<'_>) -> Result<Ear, Unheard> {
        let mut tx = w.db.scoped(w.scope).await?;
        let choices = routing::choices(&mut tx, w.scope, w.run.workspace_id).await?;
        let private = choices.profile == routing::Profile::LocalPrivate;
        let (settings, chosen) =
            voice::engine(&mut tx, w.envelope, self.mode, w.scope, self.local.as_ref()).await?;
        let rows = providers::list(&mut tx).await?;
        tx.commit().await.map_err(db_err)?;
        let local = |id: Uuid| rows.iter().any(|r| r.id == id && routing::is_local(r));
        if let Engine::Provider {
            provider,
            kind,
            settings,
        } = chosen
            && let Some(id) = settings.provider_id
            && (!private || local(id))
            && let Some(model) = voice::writes_down(kind, &settings)
        {
            return Ok(Ear::Provider {
                provider,
                kind,
                id: Some(id),
                model,
                settings,
            });
        }
        // The models chosen for another engine are not those of this one.
        let mine = settings.mode == voice::VoiceMode::Local;
        let settings = Settings {
            stt_model: settings.stt_model.clone().filter(|_| mine),
            ..settings
        };
        if let Some(service) = &self.local
            && let Ok(status) = service.status().await
            && crate::voice_local::pick_stt(&status, settings.stt_model.as_deref()).is_some()
        {
            return Ok(Ear::Local {
                service: service.clone(),
                settings,
            });
        }
        for row in rows
            .iter()
            .filter(|r| r.enabled && (!private || routing::is_local(r)))
        {
            // A server of one's own does not say whether it listens.
            let Some(kind) = ProviderKind::parse(&row.kind).filter(|k| *k != ProviderKind::OpenaiCompatible)
            else {
                continue;
            };
            let settings = Settings {
                provider_id: Some(row.id),
                stt_model: None,
                ..settings.clone()
            };
            let Some(model) = voice::writes_down(kind, &settings) else {
                continue;
            };
            let mut tx = w.db.scoped(w.scope).await?;
            let (_, cfg) = providers::config(&mut tx, w.envelope, w.scope, row.id).await?;
            tx.commit().await.map_err(db_err)?;
            if let Ok(provider) = build(cfg, self.mode) {
                return Ok(Ear::Provider {
                    provider,
                    kind,
                    id: Some(row.id),
                    model,
                    settings,
                });
            }
        }
        self.offline(settings)
    }

    fn offline(&self, settings: Settings) -> Result<Ear, Unheard> {
        if !self.mode.allows_fake_providers() {
            return Err(Unheard::NoEngine);
        }
        let cfg = bragnan_providers::ProviderConfig {
            kind: ProviderKind::Fake,
            base_url: None,
            api_key: None,
            allow_private: false,
            token: None,
            mask: None,
            names_app: true,
            out: None,
        };
        Ok(Ear::Provider {
            provider: build(cfg, self.mode).map_err(|e| Unheard::Engine(e.message))?,
            kind: ProviderKind::Fake,
            id: None,
            model: bragnan_providers::fake::MODEL.to_owned(),
            settings: Settings {
                provider_id: None,
                stt_model: None,
                ..settings
            },
        })
    }
}

impl Ear {
    fn name(&self) -> String {
        match self {
            Self::Local { .. } => "This server".into(),
            Self::Provider { model, .. } => model.clone(),
        }
    }
}

/// What is said in one part, which begins `at` and lasts `seconds`, and by whom when this server tells voices apart. When
/// it cannot, the words are written down all the same.
async fn said(
    w: &Writer<'_>,
    listener: &Listener,
    source: &Source<'_>,
    (sound, mime): (Vec<u8>, &str),
    (at, seconds): (f64, f64),
    known: &mut Vec<Known>,
) -> Result<Vec<Line>, Unheard> {
    let ear = &listener.ear;
    let mut voice = None;
    if let Some((service, model)) = &listener.who {
        let not_told =
            |e: Error| tracing::warn!(error = %e.message, "a recording: its voices were not told apart");
        match ear {
            Ear::Local { service, settings } => {
                match by_this_server(service, settings, model, sound.clone(), at, known).await {
                    Ok(lines) => return Ok(lines),
                    Err(e) => not_told(e),
                }
            }
            Ear::Provider { .. } => match service.voices(model, sound.clone()).await {
                Ok(heard) => {
                    let spoken: Vec<_> = heard.turns.iter().map(|t| (t.voice, t.from, t.to)).collect();
                    let numbers = who::numbers(known, &heard.voices, &spoken);
                    let speeches = who::speeches(&heard.turns, &numbers, seconds);
                    if speeches.len() > 1 {
                        let mut lines = Vec::new();
                        for (from, to, voice) in speeches {
                            let (sound, mime) = source.slice(from, to).await?;
                            let text = hear(w, ear, sound, mime, to - from).await?;
                            lines.extend(line(at + from, &text, Some(voice)));
                        }
                        return Ok(lines);
                    }
                    // One person speaks all along: the part goes as it is.
                    voice = speeches.first().map(|s| s.2);
                }
                Err(e) => not_told(e),
            },
        }
    }
    let text = hear(w, ear, sound, mime, seconds).await?;
    Ok(line(at, &text, voice).into_iter().collect())
}

fn line(at: f64, text: &str, voice: Option<u16>) -> Option<Line> {
    let text = text.trim();
    (!text.is_empty()).then(|| Line {
        at,
        text: text.to_owned(),
        voice,
    })
}

/// This server writes the words down and says whose they are, in one go.
async fn by_this_server(
    service: &LocalVoice,
    settings: &Settings,
    who: &str,
    sound: Vec<u8>,
    at: f64,
    known: &mut Vec<Known>,
) -> Result<Vec<Line>, Error> {
    let model = voice::local_ear(service, settings).await?;
    let heard = service.who_said(&model, who, sound).await?;
    let spoken: Vec<_> = heard
        .said
        .iter()
        .filter_map(|p| Some((p.voice?, p.from, p.to)))
        .collect();
    let numbers = who::numbers(known, &heard.voices, &spoken);
    let mut lines: Vec<Line> = Vec::new();
    for p in &heard.said {
        let voice = p.voice.and_then(|v| numbers.get(v).copied());
        match lines.last_mut() {
            // Two prints of one person: what they say is one.
            Some(last) if last.voice == voice => {
                last.text.push(' ');
                last.text.push_str(p.text.trim());
            }
            _ => lines.extend(line(at + p.from, &p.text, voice)),
        }
    }
    Ok(lines)
}

/// The words of one part. A busy service is asked once more, a little later, and never again.
async fn hear(
    w: &Writer<'_>,
    ear: &Ear,
    sound: Vec<u8>,
    mime: &str,
    seconds: f64,
) -> Result<String, Unheard> {
    match heard(w, ear, sound.clone(), mime, seconds).await {
        Err(Unheard::Internal(e)) if matches!(e.kind, ErrorKind::RateLimited | ErrorKind::Unavailable) => {
            tokio::time::sleep(PAUSE).await;
            match heard(w, ear, sound, mime, seconds).await {
                Err(Unheard::Internal(e)) => Err(Unheard::Engine(e.message)),
                other => other,
            }
        }
        Err(Unheard::Internal(e)) => Err(Unheard::Engine(e.message)),
        other => other,
    }
}

async fn heard(
    w: &Writer<'_>,
    ear: &Ear,
    sound: Vec<u8>,
    mime: &str,
    seconds: f64,
) -> Result<String, Unheard> {
    let (provider, kind, id, model, settings) = match ear {
        // On this server: nothing to pay.
        Ear::Local { service, settings } => {
            return Ok(voice::transcribe_local(service, settings, sound, None).await?);
        }
        Ear::Provider {
            provider,
            kind,
            id,
            model,
            settings,
        } => (provider, *kind, *id, model, settings),
    };
    let usage = CallUsage {
        estimated: true,
        made: Some(Made {
            makes: ModelUse::Transcription,
            files: 1,
            seconds: Some(seconds.ceil() as u32),
            characters: 0,
            usd_micros: None,
        }),
        ..CallUsage::default()
    };
    let mut tx = w.db.scoped(w.scope).await?;
    let currency = usage::instance_currency(&mut tx).await?;
    let price = match id {
        Some(id) => usage::price_at(&mut tx, id, model, OffsetDateTime::now_utc()).await?,
        None => None,
    };
    tx.commit().await.map_err(db_err)?;
    let micros = price
        .filter(|p| p.currency == currency)
        .map_or(0, |p| p.cost(&usage));
    let reservation = match usage::reserve(w.db, w.scope, w.run.id, micros, 0).await? {
        Hold::Granted(id) => id,
        Hold::Refused(hit) => return Err(Unheard::Budget(format!("{}. {}", hit.describe(), hit.raise()))),
    };
    let text = match voice::transcribe_with(provider.as_ref(), kind, settings, sound, mime, None).await {
        Ok(text) => text,
        Err(e) => {
            if let Err(e) = usage::release(w.db, w.scope, w.run.id, reservation).await {
                tracing::warn!(error = %e.message, "a recording: releasing the budget hold failed");
            }
            return Err(e.into());
        }
    };
    let record = CallRecord {
        run: w.run,
        step_id: w.step_id,
        provider_id: id,
        model,
        usage,
        reservation: Some(reservation),
    };
    if let Err(e) = usage::record(w.db, w.scope, record).await {
        tracing::warn!(error = %e.message, "a recording: recording its usage failed");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn measured(seconds: f64, silences: &[(f64, f64)]) -> Measured {
        Measured {
            seconds,
            silences: silences.to_vec(),
        }
    }

    #[test]
    fn a_recording_is_cut_where_nobody_speaks() {
        assert_eq!(parts(&measured(45.0, &[])), [(0.0, 45.0)]);
        // The silence nearest to a minute and a half, not the first one.
        let two = parts(&measured(200.0, &[(40.0, 42.0), (94.0, 96.0), (118.0, 119.0)]));
        assert_eq!(two, [(0.0, 95.0), (95.0, 200.0)]);
        // Nobody stops speaking.
        let three = parts(&measured(300.0, &[]));
        assert_eq!(three, [(0.0, 90.0), (90.0, 180.0), (180.0, 300.0)]);
    }

    #[test]
    fn the_parts_cover_everything_that_is_heard() {
        let silences: Vec<(f64, f64)> = (0..400)
            .map(|i| (f64::from(i) * 7.0, f64::from(i) * 7.0 + 0.6))
            .collect();
        let m = measured(2_800.0, &silences);
        let cut = parts(&m);
        assert_eq!(cut.first().unwrap().0, 0.0);
        assert_eq!(cut.last().unwrap().1, 2_800.0);
        for pair in cut.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
        }
        assert!(cut.iter().all(|(a, b)| b - a <= LONGEST && b - a >= SHORTEST));
    }

    #[test]
    fn silence_is_not_sent() {
        assert!(parts(&measured(60.0, &[(0.0, 60.0)])).is_empty());
        assert!(parts(&measured(0.0, &[])).is_empty());
        let cut = parts(&measured(400.0, &[(100.0, 300.0)]));
        assert!(cut.iter().all(|(a, b)| !(*a >= 100.0 && *b <= 300.0)), "{cut:?}");
        assert_eq!(cut.last().unwrap().1, 400.0);
    }

    #[test]
    fn a_transcript_says_when_things_were_said() {
        let t = Transcript {
            id: Uuid::nil(),
            seconds: 3_700,
            parts: Json(vec![(0.0, 90.0), (3_600.0, 3_700.0)]),
            done: 1,
            lines: Json(vec![Line {
                at: 0.0,
                text: "Hello.".into(),
                voice: Some(1),
            }]),
            engine: None,
            voices: None,
        };
        // One person speaks: nobody has to be told from another.
        assert_eq!(t.text(), "[00:00] Hello.");
        assert!(!t.whole());
        assert_eq!(t.written(), 3_600);
        assert_eq!(clock(3_723), "1:02:03");
        assert_eq!(clock(63), "01:03");
    }

    #[test]
    fn several_voices_are_named_by_their_number() {
        let l = |at: f64, voice, text: &str| Line {
            at,
            text: text.into(),
            voice,
        };
        let lines = [
            l(0.0, Some(1), "Hello."),
            l(4.2, Some(2), "Hi!"),
            l(9.0, None, "…"),
        ];
        assert_eq!(
            read(&lines, "Voice"),
            ["[00:00] Voice 1: Hello.", "[00:04] Voice 2: Hi!", "[00:09] …"]
        );
        // What was kept before voices were told apart is still read.
        let old: Line = serde_json::from_str(r#"{"at": 1.0, "text": "Hello."}"#).unwrap();
        assert_eq!(old, l(1.0, None, "Hello."));
    }

    #[test]
    fn a_piece_of_a_sound_has_a_header_of_its_own() {
        let mut wav = vec![0_u8; WAV_HEADER];
        wav[..4].copy_from_slice(b"RIFF");
        wav.extend((0..96_000_u32).map(|i| (i / 32_000) as u8));
        let cut = slice_wav(&wav, 1.0, 2.0);
        assert_eq!(cut.len(), WAV_HEADER + 32_000);
        assert!(cut.starts_with(b"RIFF") && cut[WAV_HEADER..].iter().all(|b| *b == 1));
        assert_eq!(cut[40..44], 32_000_u32.to_le_bytes());
        assert_eq!(slice_wav(&wav, 2.5, 90.0).len(), WAV_HEADER + 16_000);
        assert_eq!(slice_wav(&wav, 80.0, 90.0).len(), WAV_HEADER);
    }

    #[test]
    fn sounds_and_videos_have_words() {
        for m in [
            "audio/mpeg",
            "audio/x-m4a",
            "audio/webm",
            "video/mp4",
            "video/quicktime",
        ] {
            assert!(has_sound(m), "{m}");
        }
        for m in ["image/png", "application/pdf", "text/plain", "video/x-flv"] {
            assert!(!has_sound(m), "{m}");
        }
    }
}
