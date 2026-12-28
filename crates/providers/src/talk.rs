//! Talking with a model in real time (ADR-0203): the sound of the person goes to it as they speak, its own comes back
//! as it is made, and it stops when they speak again. Two services do it, OpenAI (Realtime) and Google (Gemini Live),
//! each over a WebSocket that this server holds: the key never leaves it.
//!
//! Sound is always 16-bit samples, one channel, [`RATE`] a second, whatever the service. [`open`] gives two channels:
//! what to tell the model, and what happens. Dropping either ends the talk.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::config::Mode;
use bragnan_core::isolation::{self, Isolation};
use bragnan_net::ws::{self, Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{ErrorKind, ProviderConfig, ProviderError, ProviderKind, ToolSpec, endpoint, fake};

/// Samples a second, both ways.
pub const RATE: u32 = 24_000;
/// Bytes of a second of sound.
pub const BYTES_A_SECOND: usize = RATE as usize * 2;
/// A message of the service holds at most a few seconds of sound, as text.
const MAX_MESSAGE: usize = 8 << 20;
/// How long the service has to be ready.
const READY: Duration = Duration::from_secs(20);

/// What a million tokens cost, in US dollars.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Rates {
    audio_in: f64,
    audio_out: f64,
    text_in: f64,
    text_out: f64,
    image_in: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    usd: Rates,
    cached: Rates,
}

/// The models and the voices of a kind of provider, the usual one of each first.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Offer {
    pub models: Vec<Model>,
    pub voices: Vec<String>,
}

#[derive(Deserialize)]
struct Contract {
    openai: Offer,
    gemini: Offer,
    fake: Offer,
}

static CONTRACT: LazyLock<Option<Contract>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../contracts/talk-models.json")).ok());

/// What one can talk with, for a kind of provider; none when it has no such model.
pub fn offer(kind: ProviderKind) -> Option<&'static Offer> {
    let c = CONTRACT.as_ref()?;
    match kind {
        ProviderKind::Openai => Some(&c.openai),
        ProviderKind::Gemini => Some(&c.gemini),
        ProviderKind::Fake => Some(&c.fake),
        _ => None,
    }
}

/// The tokens of one answer. What is cached is counted in `*_in` too.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TalkUsage {
    pub audio_in: u64,
    pub text_in: u64,
    pub image_in: u64,
    pub audio_cached: u64,
    pub text_cached: u64,
    pub image_cached: u64,
    pub audio_out: u64,
    pub text_out: u64,
}

impl TalkUsage {
    pub fn tokens_in(&self) -> u64 {
        self.audio_in + self.text_in + self.image_in
    }

    pub fn tokens_out(&self) -> u64 {
        self.audio_out + self.text_out
    }

    pub fn cached(&self) -> u64 {
        self.audio_cached + self.text_cached + self.image_cached
    }
}

impl Model {
    /// What an answer costs, in millionths of a US dollar, rounded up.
    pub fn cost(&self, u: &TalkUsage) -> i64 {
        // Dollars a million tokens are millionths of a dollar a token.
        let part = |all: u64, cached: u64, rate: f64, less: f64| {
            let cached = cached.min(all);
            (all - cached) as f64 * rate + cached as f64 * less
        };
        let total = part(
            u.audio_in,
            u.audio_cached,
            self.usd.audio_in,
            self.cached.audio_in,
        ) + part(u.text_in, u.text_cached, self.usd.text_in, self.cached.text_in)
            + part(
                u.image_in,
                u.image_cached,
                self.usd.image_in,
                self.cached.image_in,
            )
            + u.audio_out as f64 * self.usd.audio_out
            + u.text_out as f64 * self.usd.text_out;
        total.ceil() as i64
    }
}

#[derive(Debug, Clone)]
pub struct TalkRequest {
    pub model: String,
    pub voice: String,
    pub instructions: String,
    pub tools: Vec<ToolSpec>,
}

/// What the model is told.
#[derive(Debug, Clone, PartialEq)]
pub enum ToModel {
    /// What the microphone hears.
    Audio(Vec<u8>),
    /// How much of what it said was not played when the person spoke, in milliseconds: it forgets that end.
    Unplayed(u32),
    /// What the person shows, their camera or their screen (ADR-0204): a JPEG picture.
    Sight(Vec<u8>),
    /// What a call gave.
    Result {
        id: String,
        name: String,
        output: String,
    },
}

/// What happens. A turn is what the person said and what is answered to it.
#[derive(Debug, Clone, PartialEq)]
pub enum FromModel {
    /// It listens.
    Ready,
    /// The person speaks: what is left to play of the answer is dropped.
    Heard,
    /// What the person said: the next words, or all of them (`whole`), often once the answer has begun.
    Said {
        turn: u32,
        text: String,
        whole: bool,
    },
    Audio(Vec<u8>),
    /// The next words of the answer.
    Saying {
        turn: u32,
        text: String,
    },
    Call {
        id: String,
        name: String,
        arguments: Value,
    },
    /// These calls are no longer waited for.
    Dropped(Vec<String>),
    /// An answer is over, or was cut short.
    Answered(TalkUsage),
    /// The service ends the talk by itself, soon or now.
    Ending,
}

pub type Said = mpsc::Receiver<Result<FromModel, ProviderError>>;

/// Begins a talk. The offline model only talks in test and demo mode, and in development real ones only do in the dev
/// VM, as for everything else.
pub async fn open(
    cfg: ProviderConfig,
    mode: Mode,
    req: TalkRequest,
) -> Result<(mpsc::Sender<ToModel>, Said), ProviderError> {
    open_in(cfg, mode, isolation::current(), req).await
}

/// [`open`] as if this process ran in `isolation`.
pub async fn open_in(
    cfg: ProviderConfig,
    mode: Mode,
    isolation: Isolation,
    req: TalkRequest,
) -> Result<(mpsc::Sender<ToModel>, Said), ProviderError> {
    let kind = cfg.kind;
    if offer(kind).is_none() {
        return Err(ProviderError::unsupported(kind, "talking in real time"));
    }
    if cfg.mask.is_some() {
        // What is said is sound: nothing can be taken out of it.
        return Err(ProviderError::new(
            ErrorKind::Blocked,
            "personal data is taken out of what this provider receives, which cannot be done to a voice",
        ));
    }
    let (to_model, told) = mpsc::channel(256);
    let (says, said) = mpsc::channel(256);
    if kind == ProviderKind::Fake {
        if !fake::allowed(mode) {
            return Err(ProviderError::new(
                ErrorKind::BadRequest,
                "the offline test model is only available in test or demo mode",
            ));
        }
        // The model of a phone call ends it (ADR-0205).
        let ends = req.tools.iter().any(|t| t.name == "end_call");
        tokio::spawn(offline(told, says, ends));
        return Ok((to_model, said));
    }
    if !isolation::real_models_allowed(mode, isolation) {
        return Err(ProviderError::new(
            ErrorKind::Blocked,
            isolation::REAL_MODELS_NEED_THE_VM,
        ));
    }
    let key = cfg
        .api_key
        .as_ref()
        .map(|k| k.trim())
        .filter(|k| !k.is_empty())
        .ok_or_else(|| ProviderError::new(ErrorKind::Auth, "an API key is required for this provider"))?;
    let place = endpoint(&cfg)?;
    let (url, headers, service) = match kind {
        ProviderKind::Gemini => {
            let mut url = place.base.clone();
            url.set_path("/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent");
            (
                url,
                ("x-goog-api-key", key.to_owned()),
                Service::Gemini(Gemini::default()),
            )
        }
        _ => {
            let mut url = place.join("realtime")?;
            url.query_pairs_mut().append_pair("model", &req.model);
            (
                url,
                ("authorization", format!("Bearer {key}")),
                Service::Openai(Openai::default()),
            )
        }
    };
    let address = url.as_str().replacen("http", "ws", 1);
    let socket = ws::connect_by(
        &address,
        place.policy,
        &[(headers.0, headers.1.as_str())],
        MAX_MESSAGE,
        place.out.as_ref(),
    )
    .await?;
    tokio::spawn(async move {
        if let Err(e) = talk(socket, service, req, told, &says).await {
            // Nobody listens any more: nothing to say either.
            let _ = says.send(Err(e)).await;
        }
    });
    Ok((to_model, said))
}

enum Service {
    Openai(Openai),
    Gemini(Gemini),
}

impl Service {
    fn hello(&self, req: &TalkRequest) -> Value {
        match self {
            Self::Openai(_) => Openai::hello(req),
            Self::Gemini(_) => Gemini::hello(req),
        }
    }

    fn tell(&mut self, what: ToModel) -> Vec<Value> {
        match self {
            Self::Openai(s) => s.tell(what),
            Self::Gemini(s) => s.tell(what),
        }
    }

    fn hear(&mut self, v: &Value) -> Heard {
        match self {
            Self::Openai(s) => s.hear(v),
            Self::Gemini(s) => s.hear(v),
        }
    }
}

/// What a message of the service means, and what to answer to it.
#[derive(Debug, Default, PartialEq)]
struct Heard {
    events: Vec<FromModel>,
    send: Vec<Value>,
    /// Why the service refuses to go on, in its words.
    refused: Option<String>,
}

impl Heard {
    fn one(event: FromModel) -> Self {
        Self {
            events: vec![event],
            ..Self::default()
        }
    }
}

fn lost() -> ProviderError {
    ProviderError::new(ErrorKind::Network, "the provider ended the talk")
}

async fn send(socket: &mut WebSocket, v: &Value) -> Result<(), ProviderError> {
    socket
        .send(Message::text(v.to_string()))
        .await
        .map_err(|_| lost())
}

/// Carries a talk both ways until one side leaves.
async fn talk(
    mut socket: WebSocket,
    mut service: Service,
    req: TalkRequest,
    mut told: mpsc::Receiver<ToModel>,
    says: &mpsc::Sender<Result<FromModel, ProviderError>>,
) -> Result<(), ProviderError> {
    let hello = service.hello(&req);
    send(&mut socket, &hello).await?;
    let ready_by = tokio::time::Instant::now() + READY;
    let mut ready = false;
    loop {
        tokio::select! {
            // What the microphone hears before the model listens is of no use: it waits in the channel.
            what = told.recv(), if ready => {
                let Some(what) = what else {
                    let _ = socket.close(None).await;
                    return Ok(());
                };
                for v in service.tell(what) {
                    send(&mut socket, &v).await?;
                }
            }
            () = tokio::time::sleep_until(ready_by), if !ready => {
                return Err(ProviderError::new(ErrorKind::Unavailable, "the provider did not answer in time"));
            }
            next = socket.next() => {
                let raw = match next {
                    Some(Ok(Message::Text(t))) => serde_json::from_str::<Value>(t.as_str()).ok(),
                    // Google sends its JSON as bytes.
                    Some(Ok(Message::Binary(b))) => serde_json::from_slice::<Value>(&b).ok(),
                    Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => None,
                    Some(Ok(Message::Close(why))) => {
                        let why = why.map(|w| w.reason.to_string()).filter(|w| !w.is_empty());
                        return Err(why.map_or_else(lost, |w| refusal(&w)));
                    }
                    Some(Err(_)) | None => return Err(lost()),
                };
                let Some(raw) = raw else { continue };
                let heard = service.hear(&raw);
                if let Some(why) = heard.refused {
                    // Before it is ready, nothing will come of it; later, the talk goes on without what was refused.
                    if !ready {
                        return Err(refusal(&why));
                    }
                    tracing::warn!(reason = %cut(&why), "the talk goes on after a refusal of the provider");
                }
                for v in heard.send {
                    send(&mut socket, &v).await?;
                }
                for event in heard.events {
                    ready |= event == FromModel::Ready;
                    if says.send(Ok(event)).await.is_err() {
                        let _ = socket.close(None).await;
                        return Ok(());
                    }
                }
            }
        }
    }
}

fn cut(words: &str) -> String {
    words.chars().take(300).collect()
}

fn refusal(why: &str) -> ProviderError {
    let said = why.to_lowercase();
    let kind = if said.contains("api key") || said.contains("api_key") {
        ErrorKind::Auth
    } else if said.contains("quota") || said.contains("rate limit") {
        ErrorKind::RateLimited
    } else if said.contains("model") && (said.contains("not found") || said.contains("does not exist")) {
        ErrorKind::ModelNotFound
    } else {
        ErrorKind::BadRequest
    };
    ProviderError::new(kind, cut(why))
}

fn number(v: &Value, at: &str) -> u64 {
    v.pointer(at).and_then(Value::as_u64).unwrap_or_default()
}

fn words<'a>(v: &'a Value, at: &str) -> &'a str {
    v.pointer(at).and_then(Value::as_str).unwrap_or_default()
}

fn sound(text: &str) -> Option<FromModel> {
    let bytes = STANDARD.decode(text).ok()?;
    (!bytes.is_empty()).then_some(FromModel::Audio(bytes))
}

// ── OpenAI, Realtime ─────────────────────────────────────────────────────────

/// <https://developers.openai.com/api/docs/guides/realtime-conversations>
/// A thing it says: its name, the part of it that is sound, and how many bytes came.
struct Item {
    id: String,
    part: u64,
    bytes: usize,
}

#[derive(Default)]
struct Openai {
    turn: u32,
    /// The turn each thing the person said belongs to: it is written down later, sometimes out of order.
    turns: HashMap<String, u32>,
    /// The turn that is being answered.
    answering: u32,
    /// What it is saying, or said last.
    item: Option<Item>,
    /// An answer is on its way: another one cannot be asked for.
    busy: bool,
    /// Something is to be answered as soon as it no longer is.
    waits: bool,
    /// The person is speaking.
    hears: bool,
    /// What they show, until they speak: it keeps every picture it is given, and each answer pays for them again.
    sight: Option<Vec<u8>>,
}

impl Openai {
    fn picture(jpeg: &[u8]) -> Value {
        json!({ "type": "conversation.item.create", "item": { "type": "message", "role": "user", "content": [
            { "type": "input_image", "image_url": format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)) }] } })
    }

    fn hello(req: &TalkRequest) -> Value {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({ "type": "function", "name": t.name, "description": t.description, "parameters": t.parameters })
            })
            .collect();
        json!({ "type": "session.update", "session": {
            "type": "realtime",
            "instructions": req.instructions,
            "output_modalities": ["audio"],
            "audio": {
                "input": {
                    "format": { "type": "audio/pcm", "rate": RATE },
                    "turn_detection": { "type": "semantic_vad", "eagerness": "auto", "create_response": true,
                                        "interrupt_response": true },
                    "transcription": { "model": "gpt-transcribe" },
                },
                "output": { "format": { "type": "audio/pcm", "rate": RATE }, "voice": req.voice },
            },
            "tools": tools,
            "tool_choice": "auto",
        }})
    }

    fn tell(&mut self, what: ToModel) -> Vec<Value> {
        match what {
            ToModel::Audio(bytes) => {
                vec![json!({ "type": "input_audio_buffer.append", "audio": STANDARD.encode(bytes) })]
            }
            ToModel::Sight(jpeg) if self.hears => vec![Self::picture(&jpeg)],
            ToModel::Sight(jpeg) => {
                self.sight = Some(jpeg);
                vec![]
            }
            ToModel::Unplayed(0) => vec![],
            ToModel::Unplayed(ms) => self
                .item
                .take()
                .map(|i| {
                    let whole = i.bytes * 1000 / BYTES_A_SECOND;
                    json!({ "type": "conversation.item.truncate", "item_id": i.id, "content_index": i.part,
                            "audio_end_ms": whole.saturating_sub(ms as usize) })
                })
                .into_iter()
                .collect(),
            ToModel::Result { id, output, .. } => {
                let result = json!({ "type": "conversation.item.create",
                    "item": { "type": "function_call_output", "call_id": id, "output": output } });
                if self.busy {
                    self.waits = true;
                    vec![result]
                } else {
                    vec![result, json!({ "type": "response.create" })]
                }
            }
        }
    }

    fn hear(&mut self, v: &Value) -> Heard {
        match words(v, "/type") {
            "session.updated" => Heard::one(FromModel::Ready),
            "input_audio_buffer.speech_started" => {
                self.turn += 1;
                self.turns.insert(words(v, "/item_id").to_owned(), self.turn);
                self.hears = true;
                let mut heard = Heard::one(FromModel::Heard);
                heard
                    .send
                    .extend(self.sight.take().map(|jpeg| Self::picture(&jpeg)));
                heard
            }
            "input_audio_buffer.speech_stopped" => {
                self.hears = false;
                Heard::default()
            }
            "conversation.item.input_audio_transcription.completed" => {
                let turn = self.turns.remove(words(v, "/item_id")).unwrap_or(self.turn);
                let text = words(v, "/transcript").trim();
                if text.is_empty() {
                    return Heard::default();
                }
                Heard::one(FromModel::Said {
                    turn,
                    text: text.to_owned(),
                    whole: true,
                })
            }
            "response.created" => {
                self.busy = true;
                self.answering = self.turn;
                Heard::default()
            }
            "response.output_audio.delta" => {
                let Some(FromModel::Audio(bytes)) = sound(words(v, "/delta")) else {
                    return Heard::default();
                };
                let id = words(v, "/item_id");
                match &mut self.item {
                    Some(item) if item.id == id => item.bytes += bytes.len(),
                    item => {
                        *item = Some(Item {
                            id: id.to_owned(),
                            part: number(v, "/content_index"),
                            bytes: bytes.len(),
                        });
                    }
                }
                Heard::one(FromModel::Audio(bytes))
            }
            "response.output_audio_transcript.delta" => Heard::one(FromModel::Saying {
                turn: self.answering,
                text: words(v, "/delta").to_owned(),
            }),
            "response.function_call_arguments.done" => Heard::one(FromModel::Call {
                id: words(v, "/call_id").to_owned(),
                name: words(v, "/name").to_owned(),
                arguments: serde_json::from_str(words(v, "/arguments")).unwrap_or_else(|_| json!({})),
            }),
            "response.done" => {
                self.busy = false;
                let mut heard = Heard::one(FromModel::Answered(Self::usage(v)));
                if std::mem::take(&mut self.waits) {
                    heard.send.push(json!({ "type": "response.create" }));
                }
                if words(v, "/response/status") == "failed" {
                    heard.refused = Some(words(v, "/response/status_details/error/message").to_owned());
                }
                heard
            }
            "error" => Heard {
                refused: Some(words(v, "/error/message").to_owned()),
                ..Heard::default()
            },
            _ => Heard::default(),
        }
    }

    fn usage(v: &Value) -> TalkUsage {
        let of = |at: &str| number(v, &format!("/response/usage/{at}"));
        TalkUsage {
            audio_in: of("input_token_details/audio_tokens"),
            text_in: of("input_token_details/text_tokens"),
            image_in: of("input_token_details/image_tokens"),
            audio_cached: of("input_token_details/cached_tokens_details/audio_tokens"),
            text_cached: of("input_token_details/cached_tokens_details/text_tokens"),
            image_cached: of("input_token_details/cached_tokens_details/image_tokens"),
            audio_out: of("output_token_details/audio_tokens"),
            text_out: of("output_token_details/text_tokens"),
        }
    }
}

// ── Google, Gemini Live ──────────────────────────────────────────────────────

/// <https://aistudio.google.com/docs/live-api/capabilities>
#[derive(Default)]
struct Gemini {
    turn: u32,
    /// The model speaks, or did last: what the person says next begins a turn.
    answered: bool,
    /// The last count it gave: it repeats and completes it until the answer is over.
    usage: TalkUsage,
    dropped: HashSet<String>,
}

impl Gemini {
    fn hello(req: &TalkRequest) -> Value {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "parameters": t.parameters }))
            .collect();
        json!({ "setup": {
            "model": format!("models/{}", req.model),
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": { "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": req.voice } } },
            },
            "systemInstruction": { "parts": [{ "text": req.instructions }] },
            "tools": [{ "functionDeclarations": tools }],
            "inputAudioTranscription": {},
            "outputAudioTranscription": {},
            // Without it, a talk ends after a quarter of an hour.
            "contextWindowCompression": { "slidingWindow": {} },
        }})
    }

    fn tell(&mut self, what: ToModel) -> Vec<Value> {
        match what {
            ToModel::Audio(bytes) => vec![json!({ "realtimeInput": { "audio": {
                "data": STANDARD.encode(bytes), "mimeType": format!("audio/pcm;rate={RATE}") } } })],
            ToModel::Sight(jpeg) => vec![json!({ "realtimeInput": { "video": {
                "data": STANDARD.encode(jpeg), "mimeType": "image/jpeg" } } })],
            // It knows by itself what was not heard.
            ToModel::Unplayed(_) => vec![],
            ToModel::Result { id, .. } if self.dropped.remove(&id) => vec![],
            ToModel::Result { id, name, output } => vec![json!({ "toolResponse": { "functionResponses": [
                { "id": id, "name": name, "response": { "output": output } }] } })],
        }
    }

    fn hear(&mut self, v: &Value) -> Heard {
        let mut heard = Heard::default();
        if v.get("setupComplete").is_some() {
            heard.events.push(FromModel::Ready);
        }
        if let Some(message) = v.pointer("/error/message").and_then(Value::as_str) {
            heard.refused = Some(message.to_owned());
        }
        if let Some(u) = v.get("usageMetadata") {
            self.usage = Self::usage(u);
        }
        for call in v
            .pointer("/toolCall/functionCalls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            heard.events.push(FromModel::Call {
                id: words(call, "/id").to_owned(),
                name: words(call, "/name").to_owned(),
                arguments: call.get("args").cloned().unwrap_or_else(|| json!({})),
            });
        }
        if let Some(ids) = v.pointer("/toolCallCancellation/ids").and_then(Value::as_array) {
            let ids: Vec<String> = ids.iter().filter_map(Value::as_str).map(str::to_owned).collect();
            self.dropped.extend(ids.iter().cloned());
            heard.events.push(FromModel::Dropped(ids));
        }
        if v.get("goAway").is_some() {
            heard.events.push(FromModel::Ending);
        }
        let Some(content) = v.get("serverContent") else {
            return heard;
        };
        if content.get("interrupted").and_then(Value::as_bool) == Some(true) {
            self.answered = true;
            heard.events.push(FromModel::Heard);
        }
        let said = words(content, "/inputTranscription/text");
        if !said.is_empty() {
            if self.turn == 0 || self.answered {
                self.turn += 1;
                self.answered = false;
            }
            heard.events.push(FromModel::Said {
                turn: self.turn,
                text: said.to_owned(),
                whole: false,
            });
        }
        let saying = words(content, "/outputTranscription/text");
        if !saying.is_empty() {
            self.answered = true;
            heard.events.push(FromModel::Saying {
                turn: self.turn,
                text: saying.to_owned(),
            });
        }
        for part in content
            .pointer("/modelTurn/parts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            self.answered = true;
            heard.events.extend(sound(words(part, "/inlineData/data")));
        }
        if content.get("turnComplete").and_then(Value::as_bool) == Some(true) {
            self.answered = true;
            heard
                .events
                .push(FromModel::Answered(std::mem::take(&mut self.usage)));
        }
        heard
    }

    fn usage(u: &Value) -> TalkUsage {
        // Per kind of thing where it says so; the rest of a total is counted as text.
        let of = |list: &str, kinds: &[&str]| -> u64 {
            u.get(list)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|d| kinds.contains(&words(d, "/modality")))
                .map(|d| number(d, "/tokenCount"))
                .sum()
        };
        const SEEN: [&str; 2] = ["IMAGE", "VIDEO"];
        let (audio_in, image_in) = (
            of("promptTokensDetails", &["AUDIO"]),
            of("promptTokensDetails", &SEEN),
        );
        let (audio_cached, image_cached) = (
            of("cacheTokensDetails", &["AUDIO"]),
            of("cacheTokensDetails", &SEEN),
        );
        let audio_out = of("responseTokensDetails", &["AUDIO"]);
        let rest = |total: &str, counted: u64| number(u, &format!("/{total}")).saturating_sub(counted);
        TalkUsage {
            audio_in,
            text_in: rest("promptTokenCount", audio_in + image_in) + number(u, "/toolUsePromptTokenCount"),
            image_in,
            audio_cached,
            text_cached: rest("cachedContentTokenCount", audio_cached + image_cached),
            image_cached,
            audio_out,
            text_out: rest("responseTokenCount", audio_out) + number(u, "/thoughtsTokenCount"),
        }
    }
}

// ── The offline model ────────────────────────────────────────────────────────

/// It answers every second of sound with a quarter of a second of silence. The second time, and each time what it is
/// sent is words between `[[` and `]]` instead of sound, it uses the first tool it has with them.
async fn offline(
    mut told: mpsc::Receiver<ToModel>,
    says: mpsc::Sender<Result<FromModel, ProviderError>>,
    ends: bool,
) {
    let mut turn = 0;
    let mut heard = 0;
    let mut sight = false;
    let say = async |events: Vec<FromModel>| {
        for e in events {
            if says.send(Ok(e)).await.is_err() {
                return false;
            }
        }
        true
    };
    let answer = |turn: u32, text: &str| {
        vec![
            FromModel::Saying {
                turn,
                text: text.to_owned(),
            },
            FromModel::Audio(vec![0; BYTES_A_SECOND / 4]),
            FromModel::Answered(TalkUsage {
                audio_in: 100,
                text_in: 20,
                audio_out: 50,
                text_out: 10,
                ..TalkUsage::default()
            }),
        ]
    };
    if !say(vec![FromModel::Ready]).await {
        return;
    }
    while let Some(what) = told.recv().await {
        let events = match what {
            ToModel::Unplayed(_) => continue,
            ToModel::Sight(_) => {
                sight = true;
                continue;
            }
            ToModel::Result { output, .. } => answer(turn, &format!("Offline test talk: {output}")),
            ToModel::Audio(bytes) => {
                let asked = std::str::from_utf8(&bytes)
                    .ok()
                    .and_then(|t| t.strip_prefix("[[")?.strip_suffix("]]"))
                    .map(str::to_owned);
                if asked.is_none() {
                    heard += bytes.len();
                    if heard < BYTES_A_SECOND {
                        continue;
                    }
                }
                heard = 0;
                turn += 1;
                let mut events = vec![
                    FromModel::Heard,
                    FromModel::Said {
                        turn,
                        text: asked
                            .clone()
                            .unwrap_or_else(|| format!("Offline test talk, turn {turn}.")),
                        whole: true,
                    },
                ];
                match asked.or_else(|| (turn == 2).then(|| "What is on my list today?".to_owned())) {
                    Some(_) if ends => events.push(FromModel::Call {
                        id: format!("call-{turn}"),
                        name: "end_call".into(),
                        arguments: json!({ "result": "Offline test call: it is agreed." }),
                    }),
                    Some(request) => events.extend([
                        FromModel::Call {
                            id: format!("call-{turn}"),
                            name: "ask_bragnan".into(),
                            arguments: json!({ "request": request }),
                        },
                        FromModel::Answered(TalkUsage::default()),
                    ]),
                    None if std::mem::take(&mut sight) => {
                        events.extend(answer(turn, "Offline test talk: I see what you show me."));
                    }
                    None => events.extend(answer(turn, "Offline test talk: I heard you.")),
                }
                events
            }
        };
        if !say(events).await {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn request() -> TalkRequest {
        TalkRequest {
            model: "gpt-realtime-2.1-mini".into(),
            voice: "marin".into(),
            instructions: "Be brief.".into(),
            tools: vec![ToolSpec {
                name: "ask_bragnan".into(),
                description: "Asks".into(),
                parameters: json!({ "type": "object" }),
            }],
        }
    }

    #[test]
    fn every_kind_has_models_and_voices_and_the_others_none() {
        for kind in [ProviderKind::Openai, ProviderKind::Gemini, ProviderKind::Fake] {
            let offer = offer(kind).unwrap();
            assert!(!offer.models.is_empty() && !offer.voices.is_empty(), "{kind:?}");
            assert!(offer.models.iter().all(|m| m.usd.audio_in > 0.0), "{kind:?}");
        }
        assert!(offer(ProviderKind::Anthropic).is_none());
    }

    #[test]
    fn an_answer_costs_its_sound_and_its_text_each_at_its_price() {
        let mini = &offer(ProviderKind::Openai).unwrap().models[0];
        let usage = TalkUsage {
            audio_in: 1_000,
            audio_cached: 400,
            text_in: 500,
            audio_out: 200,
            text_out: 100,
            ..TalkUsage::default()
        };
        // 600 × 10 + 400 × 0.3 + 500 × 0.6 + 200 × 20 + 100 × 2.4
        assert_eq!(mini.cost(&usage), 10_660);
        assert_eq!(
            (usage.tokens_in(), usage.tokens_out(), usage.cached()),
            (1_500, 300, 400)
        );
    }

    #[test]
    fn openai_says_what_happens() {
        let mut s = Openai::default();
        let hello = Openai::hello(&request());
        assert_eq!(hello.pointer("/session/audio/output/voice").unwrap(), "marin");
        assert_eq!(hello.pointer("/session/tools/0/name").unwrap(), "ask_bragnan");
        assert_eq!(
            s.hear(&json!({ "type": "session.updated" })),
            Heard::one(FromModel::Ready)
        );

        s.hear(&json!({ "type": "input_audio_buffer.speech_started", "item_id": "a" }));
        s.hear(&json!({ "type": "response.created" }));
        let sound = s.hear(
            &json!({ "type": "response.output_audio.delta", "item_id": "b", "content_index": 0,
                                    "delta": STANDARD.encode([1, 2]) }),
        );
        assert_eq!(sound, Heard::one(FromModel::Audio(vec![1, 2])));
        // The person speaks again before their first words are written down: each keeps its turn.
        assert_eq!(
            s.hear(&json!({ "type": "input_audio_buffer.speech_started", "item_id": "c" })),
            Heard::one(FromModel::Heard)
        );
        assert_eq!(
            s.hear(
                &json!({ "type": "conversation.item.input_audio_transcription.completed", "item_id": "a",
                            "transcript": " Hello " })
            ),
            Heard::one(FromModel::Said {
                turn: 1,
                text: "Hello".into(),
                whole: true
            })
        );
        // A second was said, of which three tenths were not played: it forgets them, once.
        s.hear(
            &json!({ "type": "response.output_audio.delta", "item_id": "b", "content_index": 0,
                        "delta": STANDARD.encode(vec![0; BYTES_A_SECOND - 2]) }),
        );
        assert!(s.tell(ToModel::Unplayed(0)).is_empty());
        let cut = s.tell(ToModel::Unplayed(300));
        assert_eq!(cut[0].pointer("/audio_end_ms").unwrap(), 700);
        assert_eq!(cut[0].pointer("/item_id").unwrap(), "b");
        assert!(s.tell(ToModel::Unplayed(300)).is_empty());
    }

    #[test]
    fn a_result_waits_for_the_answer_that_is_on_its_way() {
        let mut s = Openai::default();
        let result = || ToModel::Result {
            id: "1".into(),
            name: "ask_bragnan".into(),
            output: "Two".into(),
        };
        s.hear(&json!({ "type": "response.created" }));
        assert_eq!(s.tell(result()).len(), 1);
        let done = s.hear(&json!({ "type": "response.done", "response": { "status": "completed", "usage": {
            "input_token_details": { "audio_tokens": 7, "text_tokens": 5, "cached_tokens_details": { "text_tokens": 2 } },
            "output_token_details": { "audio_tokens": 3, "text_tokens": 1 } } } }));
        assert_eq!(done.send, vec![json!({ "type": "response.create" })]);
        assert_eq!(
            done.events,
            vec![FromModel::Answered(TalkUsage {
                audio_in: 7,
                text_in: 5,
                text_cached: 2,
                audio_out: 3,
                text_out: 1,
                ..TalkUsage::default()
            })]
        );
        assert_eq!(s.tell(result()).len(), 2);
    }

    #[test]
    fn gemini_says_what_happens() {
        let mut s = Gemini::default();
        assert_eq!(
            Gemini::hello(&request()).pointer("/setup/model").unwrap(),
            "models/gpt-realtime-2.1-mini"
        );
        assert_eq!(
            s.hear(&json!({ "setupComplete": {} })),
            Heard::one(FromModel::Ready)
        );
        let said = |text: &str| json!({ "serverContent": { "inputTranscription": { "text": text } } });
        assert_eq!(
            s.hear(&said("Hel")).events,
            vec![FromModel::Said {
                turn: 1,
                text: "Hel".into(),
                whole: false
            }]
        );
        s.hear(&said("lo"));
        let answer = s.hear(&json!({ "serverContent": {
            "outputTranscription": { "text": "Hi" },
            "modelTurn": { "parts": [{ "inlineData": { "data": STANDARD.encode([3, 4]) } }] } } }));
        assert_eq!(
            answer.events,
            vec![
                FromModel::Saying {
                    turn: 1,
                    text: "Hi".into()
                },
                FromModel::Audio(vec![3, 4])
            ]
        );
        s.hear(&json!({ "usageMetadata": { "promptTokenCount": 30, "responseTokenCount": 12, "thoughtsTokenCount": 1,
            "promptTokensDetails": [{ "modality": "AUDIO", "tokenCount": 20 }],
            "responseTokensDetails": [{ "modality": "AUDIO", "tokenCount": 10 }] } }));
        assert_eq!(
            s.hear(&json!({ "serverContent": { "turnComplete": true } }))
                .events,
            vec![FromModel::Answered(TalkUsage {
                audio_in: 20,
                text_in: 10,
                audio_out: 10,
                text_out: 3,
                ..TalkUsage::default()
            })]
        );
        assert!(matches!(
            s.hear(&said("And")).events[0],
            FromModel::Said { turn: 2, .. }
        ));
        // The result of a call it no longer waits for is not sent.
        s.hear(&json!({ "toolCallCancellation": { "ids": ["7"] } }));
        let result = ToModel::Result {
            id: "7".into(),
            name: "ask_bragnan".into(),
            output: "Two".into(),
        };
        assert!(s.tell(result.clone()).is_empty());
        assert_eq!(s.tell(result).len(), 1);
    }

    #[test]
    fn what_is_shown_goes_with_what_is_said() {
        let picture = |v: &Value| words(v, "/item/content/0/image_url").to_owned();
        let mut s = Openai::default();
        // Nobody speaks: the last picture waits, and is paid for once.
        assert!(s.tell(ToModel::Sight(vec![1])).is_empty());
        assert!(s.tell(ToModel::Sight(vec![2])).is_empty());
        let began = json!({ "type": "input_audio_buffer.speech_started", "item_id": "a" });
        let heard = s.hear(&began);
        assert_eq!(heard.send.len(), 1);
        assert_eq!(picture(&heard.send[0]), "data:image/jpeg;base64,Ag==");
        // While they speak, what changes is seen at once.
        assert_eq!(
            picture(&s.tell(ToModel::Sight(vec![3]))[0]),
            "data:image/jpeg;base64,Aw=="
        );
        s.hear(&json!({ "type": "input_audio_buffer.speech_stopped", "item_id": "a" }));
        assert!(s.hear(&began).send.is_empty(), "nothing new is shown");

        let sent = Gemini::default().tell(ToModel::Sight(vec![1]));
        assert_eq!(
            sent,
            vec![json!({ "realtimeInput": { "video": { "data": "AQ==", "mimeType": "image/jpeg" } } })]
        );
    }

    #[test]
    fn a_refusal_says_what_kind_it_is() {
        assert_eq!(refusal("Incorrect API key provided").kind, ErrorKind::Auth);
        assert_eq!(
            refusal("The model `x` does not exist").kind,
            ErrorKind::ModelNotFound
        );
        assert_eq!(
            refusal("You exceeded your current quota").kind,
            ErrorKind::RateLimited
        );
        assert_eq!(refusal("no").kind, ErrorKind::BadRequest);
    }
}
