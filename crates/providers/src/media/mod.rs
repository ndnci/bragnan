//! Creating images, videos, music, sound effects and spoken files (ADR-0086).
//!
//! Every service answers in one of two ways: the result at once, or a task to ask about until it
//! is ready. [`crate::ChatProvider::create`] covers both: it gives [`Started::Done`] or
//! [`Started::Working`] with a [`Task`] that holds no secret, so that whoever asked can be stopped
//! and go on from the task later, in another process.
//!
//! Each service has its own dialect, one file each, read from its official documentation. What is
//! not documented is not offered.

mod bfl;
mod elevenlabs;
mod fal;
mod favourites;
mod fit;
mod gemini;
mod ideogram;
mod localai;
mod luma;
mod minimax;
mod openai;
mod openrouter;
mod recraft;
mod replicate;
mod runway;
pub(crate) mod shelf;
mod stability;
pub(crate) mod venice;
mod xai;
mod zai;

pub use favourites::favourites;

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_net::reqwest::{self, header};
use bragnan_net::way_out::client_by;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::uses::ModelUse;
use crate::{Endpoint, ErrorKind, ProviderError, ProviderKind};

/// Characters of a description. Services accept less or as much; theirs is said when refused.
pub const MAX_PROMPT_CHARS: usize = 32_000;
/// Pictures given to start from.
pub const MAX_INPUTS: usize = 8;
pub const MAX_INPUT_BYTES: usize = 20 * 1024 * 1024;
/// Images made in one request.
pub const MAX_IMAGES: u8 = 4;
/// The longest creation that can be asked for, in seconds; each model has its own limit under it.
pub const MAX_SECONDS: u32 = 600;

/// A picture to start from.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}, {} bytes)", self.mime, self.bytes.len())
    }
}

impl Picture {
    pub(crate) fn base64(&self) -> String {
        STANDARD.encode(&self.bytes)
    }

    pub(crate) fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.base64())
    }

    pub(crate) fn file_name(&self) -> String {
        let ext = match self.mime.as_str() {
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            _ => "png",
        };
        format!("image.{ext}")
    }
}

/// The frame of an image or a video. Services name sizes or ratios of their own: each dialect
/// takes the closest one it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// 1:1
    Square,
    /// 3:2
    Landscape,
    /// 2:3
    Portrait,
    /// 16:9
    Wide,
    /// 9:16
    Tall,
}

impl Shape {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "square" => Shape::Square,
            "landscape" => Shape::Landscape,
            "portrait" => Shape::Portrait,
            "wide" => Shape::Wide,
            "tall" => Shape::Tall,
            _ => return None,
        })
    }

    /// Width and height, as a ratio.
    pub(crate) fn ratio(self) -> &'static str {
        match self {
            Shape::Square => "1:1",
            Shape::Landscape => "3:2",
            Shape::Portrait => "2:3",
            Shape::Wide => "16:9",
            Shape::Tall => "9:16",
        }
    }

    /// For services that only film in 16:9 or 9:16 (a square is filmed wide).
    pub(crate) fn film_ratio(self) -> &'static str {
        match self {
            Shape::Portrait | Shape::Tall => "9:16",
            _ => "16:9",
        }
    }
}

/// What to create.
#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    Image {
        prompt: String,
        count: u8,
        shape: Option<Shape>,
        /// Pictures to change or to take after; none to draw from the words alone.
        from: Vec<Picture>,
        transparent: bool,
    },
    Video {
        prompt: String,
        seconds: Option<u32>,
        shape: Option<Shape>,
        /// The first image of the video.
        from: Option<Picture>,
    },
    Music {
        prompt: String,
        lyrics: Option<String>,
        seconds: Option<u32>,
        instrumental: bool,
    },
    Sound {
        prompt: String,
        seconds: Option<u32>,
    },
    Speech {
        text: String,
        voice: Option<String>,
    },
}

impl Wish {
    pub fn model_use(&self) -> ModelUse {
        match self {
            Wish::Image { .. } => ModelUse::Image,
            Wish::Video { .. } => ModelUse::Video,
            Wish::Music { .. } => ModelUse::Music,
            Wish::Sound { .. } => ModelUse::Sound,
            Wish::Speech { .. } => ModelUse::Speech,
        }
    }

    fn words(&self) -> &str {
        match self {
            Wish::Image { prompt, .. }
            | Wish::Video { prompt, .. }
            | Wish::Music { prompt, .. }
            | Wish::Sound { prompt, .. } => prompt,
            Wish::Speech { text, .. } => text,
        }
    }

    fn pictures(&self) -> &[Picture] {
        match self {
            Wish::Image { from, .. } => from,
            Wish::Video { from, .. } => from.as_slice(),
            _ => &[],
        }
    }

    /// How many files are wanted.
    fn count(&self) -> u8 {
        match self {
            Wish::Image { count, .. } => *count,
            _ => 1,
        }
    }

    fn seconds(&self) -> Option<u32> {
        match self {
            Wish::Video { seconds, .. } | Wish::Music { seconds, .. } | Wish::Sound { seconds, .. } => {
                *seconds
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateRequest {
    pub model: String,
    pub wish: Wish,
}

/// The limits every service shares, checked before any network call.
pub(crate) fn check(req: &CreateRequest) -> Result<(), ProviderError> {
    let bad = |m: &str| Err(ProviderError::new(ErrorKind::BadRequest, m));
    if !valid_model(&req.model) {
        return bad("invalid model name");
    }
    let words = req.wish.words().trim();
    if words.is_empty() || words.chars().count() > MAX_PROMPT_CHARS {
        return bad("the description must be 1 to 32,000 characters");
    }
    let pictures = req.wish.pictures();
    if pictures.len() > MAX_INPUTS {
        return bad("at most 8 pictures can be given");
    }
    if pictures
        .iter()
        .any(|p| !p.mime.starts_with("image/") || p.bytes.is_empty() || p.bytes.len() > MAX_INPUT_BYTES)
    {
        return bad("a given picture is empty, too large or not an image");
    }
    if let Wish::Image { count, .. } = &req.wish
        && !(1..=MAX_IMAGES).contains(count)
    {
        return bad("1 to 4 images can be made at once");
    }
    if req
        .wish
        .seconds()
        .is_some_and(|s| !(1..=MAX_SECONDS).contains(&s))
    {
        return bad("the length must be 1 to 600 seconds");
    }
    Ok(())
}

/// Model names go into the path of some services: letters, digits and the few signs names use,
/// never a way up the path or a query.
pub(crate) fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 200
        && !model.contains("..")
        && !model.starts_with('/')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':' | '~' | '@'))
}

/// How long downloading a creation may take.
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

/// Where the bytes of a creation are.
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    Bytes(Vec<u8>),
    /// To download, soon: services keep it for minutes to days.
    Url {
        url: String,
        /// The service asks for the key to give it.
        with_key: bool,
    },
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Bytes(b) => write!(f, "Bytes({})", b.len()),
            // An address that gives a private file to whoever has it.
            Source::Url { with_key, .. } => write!(f, "Url(with_key: {with_key})"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Creation {
    /// As the service says it; what is stored is detected from the bytes.
    pub mime: Option<String>,
    pub source: Source,
}

impl Creation {
    fn sent(mime: String, bytes: Vec<u8>) -> Self {
        Self {
            mime: Some(mime),
            source: Source::Bytes(bytes),
        }
    }

    pub(crate) fn url(url: impl Into<String>) -> Self {
        Self {
            mime: None,
            source: Source::Url {
                url: url.into(),
                with_key: false,
            },
        }
    }

    /// At the service's own address, which asks for the key.
    pub(crate) fn own_url(url: impl Into<String>) -> Self {
        Self {
            mime: None,
            source: Source::Url {
                url: url.into(),
                with_key: true,
            },
        }
    }

    pub(crate) fn base64(data: &str, mime: Option<&str>) -> Result<Self, ProviderError> {
        // Some services send a data: address.
        let data = data.split_once(";base64,").map_or(data, |(_, d)| d);
        let bytes = STANDARD
            .decode(data.trim())
            .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unreadable file in the answer"))?;
        Ok(Self {
            mime: mime.map(str::to_owned),
            source: Source::Bytes(bytes),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Created {
    pub files: Vec<Creation>,
    /// Tokens, for the services that bill them.
    pub usage: crate::Usage,
    /// What the service says it cost, in millionths of a US dollar.
    pub usd_micros: Option<i64>,
}

impl Created {
    pub(crate) fn of(files: Vec<Creation>) -> Self {
        Self {
            files,
            ..Self::default()
        }
    }
}

/// What a service gave back for a request it works on: enough to ask about it, and no secret.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub model: String,
    /// The task's id at the service.
    pub id: String,
    /// What else the dialect needs to ask about it.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub more: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Started {
    Done(Created),
    Working(Task),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    /// Percent done, when the service says it.
    Working(Option<u8>),
    Done(Created),
}

/// What a dialect speaks with: the service's address and the person's key.
pub(crate) struct Wire<'a> {
    pub kind: ProviderKind,
    pub endpoint: &'a Endpoint,
    pub headers: header::HeaderMap,
    pub key: &'a Option<Zeroizing<String>>,
}

/// The domains of a service besides its address: where it sends to for the rest of a task, and the
/// only ones its key may go to.
fn domains(kind: ProviderKind) -> &'static [&'static str] {
    match kind {
        ProviderKind::Fal => &["fal.run", "fal.ai"],
        ProviderKind::Bfl => &["bfl.ai"],
        ProviderKind::Replicate => &["replicate.com", "replicate.delivery"],
        _ => &[],
    }
}

impl<'a> Wire<'a> {
    /// The same wire, to add headers to.
    pub(crate) fn again(&self) -> Wire<'a> {
        Wire {
            headers: self.headers.clone(),
            ..*self
        }
    }

    /// Whether the key may go to this address.
    fn trusts(&self, url: &bragnan_net::Url) -> bool {
        if url.origin() == self.endpoint.base.origin() {
            return true;
        }
        let host = url.host_str().unwrap_or_default();
        url.scheme() == "https"
            && domains(self.kind)
                .iter()
                .any(|d| host == *d || host.strip_suffix(d).is_some_and(|h| h.ends_with('.')))
    }

    /// Asks an address the service gave.
    pub(crate) async fn get_given(&self, url: &str) -> Result<Value, ProviderError> {
        let url = bragnan_net::validate_url(url)?;
        if !self.trusts(&url) {
            return Err(ProviderError::new(
                ErrorKind::Blocked,
                "the service sent to an address that is not its own",
            ));
        }
        self.get(url.as_str()).await
    }

    /// The status and the body, whatever they are.
    pub(crate) async fn get_file(
        &self,
        path: &str,
        accept: &'static str,
    ) -> Result<(u16, Creation), ProviderError> {
        let url = self.endpoint.join(path)?;
        let client = self.endpoint.client(&url, self.endpoint.patience).await?;
        let req = client
            .get(url)
            .headers(self.headers.clone())
            .header(header::ACCEPT, accept);
        let (status, mime, bytes) =
            crate::http::send_for_bytes(self.endpoint, req, self.key, MAX_ANSWER_BYTES).await?;
        Ok((status, Creation::sent(mime, bytes)))
    }

    async fn form(
        &self,
        path: &str,
        form: reqwest::multipart::Form,
    ) -> Result<reqwest::RequestBuilder, ProviderError> {
        let url = self.endpoint.join(path)?;
        let client = self.endpoint.client(&url, self.endpoint.patience).await?;
        Ok(client.post(url).headers(self.headers.clone()).multipart(form))
    }

    pub(crate) async fn post_form(
        &self,
        path: &str,
        form: reqwest::multipart::Form,
    ) -> Result<Value, ProviderError> {
        crate::http::send_json(self.endpoint, self.form(path, form).await?, self.key).await
    }

    pub(crate) async fn post_form_for_file(
        &self,
        path: &str,
        form: reqwest::multipart::Form,
    ) -> Result<Creation, ProviderError> {
        let req = self.form(path, form).await?.header(header::ACCEPT, "audio/*");
        let (_, mime, bytes) =
            crate::http::send_for_bytes(self.endpoint, req, self.key, MAX_ANSWER_BYTES).await?;
        Ok(Creation::sent(mime, bytes))
    }

    pub(crate) async fn get(&self, path: &str) -> Result<Value, ProviderError> {
        crate::http::get_json(self.endpoint, path, self.headers.clone(), self.key).await
    }

    /// For an answer that holds the creation itself.
    pub(crate) async fn get_long(&self, path: &str) -> Result<Value, ProviderError> {
        let url = self.endpoint.join(path)?;
        let client = self.endpoint.client(&url, self.endpoint.patience).await?;
        crate::http::send_json(
            self.endpoint,
            client.get(url).headers(self.headers.clone()),
            self.key,
        )
        .await
    }

    /// The service may work as long as it needs before it answers (an image takes a minute).
    pub(crate) async fn post(&self, path: &str, body: &Value) -> Result<Value, ProviderError> {
        crate::http::post_json(
            self.endpoint,
            path,
            self.headers.clone(),
            body,
            self.key,
            self.endpoint.patience,
        )
        .await
    }

    pub(crate) async fn post_for_file(&self, path: &str, body: &Value) -> Result<Creation, ProviderError> {
        let (mime, bytes) = crate::http::post_for_bytes(
            self.endpoint,
            path,
            self.headers.clone(),
            body,
            self.key,
            MAX_ANSWER_BYTES,
        )
        .await?;
        Ok(Creation::sent(mime, bytes))
    }
}

/// A file sent in the answer itself (videos and long files come as addresses).
pub const MAX_ANSWER_BYTES: usize = 100 * 1024 * 1024;

/// The answer of a service that gave nothing: refused by its own rules most of the time.
pub(crate) fn nothing(why: Option<&str>) -> ProviderError {
    let why = why.map(|w| w.chars().take(300).collect::<String>());
    ProviderError::new(
        ErrorKind::BadRequest,
        match why.filter(|w| !w.trim().is_empty()) {
            Some(w) => format!("nothing was created: {w}"),
            None => "nothing was created: the service may have refused the description".into(),
        },
    )
}

/// Files or, when there are none, why.
pub(crate) fn files(files: Vec<Creation>, why: Option<&str>) -> Result<Created, ProviderError> {
    if files.is_empty() {
        return Err(nothing(why));
    }
    Ok(Created::of(files))
}

/// Makes the same request several times at once, for services that make one image per request. What
/// was made is kept when some of them fail.
pub(crate) async fn several<F>(count: u8, make: impl Fn() -> F) -> Result<Created, ProviderError>
where
    F: Future<Output = Result<Created, ProviderError>>,
{
    together(futures_util::future::join_all((0..count.max(1)).map(|_| make())).await)
}

/// What several requests made, or why none did.
fn together(all: Vec<Result<Created, ProviderError>>) -> Result<Created, ProviderError> {
    let mut out = Created::default();
    let mut failed = None;
    for one in all {
        match one {
            Ok(c) => {
                out.files.extend(c.files);
                out.usage.input_tokens += c.usage.input_tokens;
                out.usage.output_tokens += c.usage.output_tokens;
                out.usd_micros = match (out.usd_micros, c.usd_micros) {
                    (Some(a), Some(b)) => Some(a + b),
                    (a, b) => a.or(b),
                };
            }
            Err(e) => failed = Some(e),
        }
    }
    match failed {
        Some(e) if out.files.is_empty() => Err(e),
        _ => Ok(out),
    }
}

/// The text at a place of an answer.
pub(crate) fn text_at<'v>(v: &'v Value, at: &str) -> Option<&'v str> {
    v.pointer(at)?.as_str()
}

/// The task of an answer that names it at `at`.
pub(crate) fn started_task(req: &CreateRequest, v: &Value, at: &str) -> Result<Task, ProviderError> {
    let id =
        text_at(v, at).ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "no task in the answer"))?;
    Ok(Task {
        model: req.model.clone(),
        id: id.to_owned(),
        more: Value::Null,
    })
}

/// Where several tasks for one request are kept in the first of them.
const ALL: &str = "all";

/// Starts as many tasks as files are wanted, for the models that make one per task. Those that
/// started are kept when others are refused.
pub(crate) async fn tasks<F>(model: &str, count: u8, start: impl Fn() -> F) -> Result<Started, ProviderError>
where
    F: Future<Output = Result<Task, ProviderError>>,
{
    let all = futures_util::future::join_all((0..count.max(1)).map(|_| start())).await;
    let mut failed = None;
    let mut started = Vec::new();
    for one in all {
        match one {
            Ok(t) => started.push(t),
            Err(e) => failed = Some(e),
        }
    }
    match (started.len(), failed) {
        (0, failed) => Err(failed.unwrap_or_else(|| nothing(None))),
        (1, _) => Ok(Started::Working(started.remove(0))),
        _ => Ok(Started::Working(Task {
            model: model.to_owned(),
            id: started[0].id.clone(),
            more: serde_json::json!({ ALL: started }),
        })),
    }
}

/// The files of an answer, under the names services give them.
pub(crate) fn found_in(v: &Value) -> Vec<Creation> {
    const NAMES: [&str; 8] = [
        "images",
        "image",
        "video",
        "videos",
        "audio",
        "audio_file",
        "image_result",
        "video_result",
    ];
    let mut out = Vec::new();
    for found in NAMES.iter().filter_map(|n| v.get(n)) {
        let all = match found {
            Value::Array(list) => list.iter().collect(),
            one => vec![one],
        };
        let urls = all.into_iter().filter_map(|f| text_at(f, "/url").or(f.as_str()));
        out.extend(urls.filter(|u| !u.is_empty()).map(Creation::url));
    }
    out
}

/// Percent done, from a number out of 100.
pub(crate) fn percent(v: Option<&Value>) -> Option<u8> {
    let n = v?.as_f64()?;
    (0.0..=100.0).contains(&n).then_some(n as u8)
}

/// Dollars (a number or its text) as millionths, rounded up.
pub(crate) fn usd_micros(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    let usd = v.as_f64().or_else(|| v.as_str()?.parse().ok())?;
    (usd.is_finite() && (0.0..1_000_000.0).contains(&usd)).then(|| (usd * 1e6).ceil() as i64)
}

/// A piece of music in one description, for services that take nothing else: its length, its
/// voices and its words.
pub(crate) fn told(wish: &Wish) -> String {
    let mut text = wish.words().trim().to_owned();
    if let Wish::Music {
        lyrics,
        seconds,
        instrumental,
        ..
    } = wish
    {
        if let Some(s) = seconds {
            text.push_str(&format!("\nLength: about {s} seconds."));
        }
        if *instrumental {
            text.push_str("\nInstrumental only, no vocals.");
        } else if let Some(l) = lyrics {
            text.push_str(&format!("\nLyrics:\n{l}"));
        }
    }
    text
}

/// What a provider kind creates, as its official documentation describes it.
pub fn makes(kind: ProviderKind) -> &'static [ModelUse] {
    use ModelUse::{Image, Music, Sound, Speech, Video};
    match kind {
        ProviderKind::Openai | ProviderKind::OpenaiCompatible => &[Image, Speech],
        ProviderKind::Gemini => &[Image, Video, Music],
        ProviderKind::Xai
        | ProviderKind::Minimax
        | ProviderKind::Zai
        | ProviderKind::Bfl
        | ProviderKind::Luma
        | ProviderKind::Ideogram => &[Image, Video],
        ProviderKind::Openrouter => &[Image, Video, Music],
        ProviderKind::Vercel | ProviderKind::Deepinfra | ProviderKind::Recraft => &[Image],
        ProviderKind::Venice | ProviderKind::Fal | ProviderKind::Replicate | ProviderKind::Runway => {
            &[Image, Video, Music, Sound]
        }
        ProviderKind::Stability => &[Music, Sound],
        ProviderKind::Elevenlabs | ProviderKind::LocalModels | ProviderKind::Fake => &ModelUse::CREATING,
        _ => &[],
    }
}

pub(crate) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    match w.kind {
        ProviderKind::Gemini => gemini::create(w, req).await,
        ProviderKind::Xai => xai::create(w, req).await,
        ProviderKind::Openrouter => openrouter::create(w, req).await,
        ProviderKind::Minimax => minimax::create(w, req).await,
        ProviderKind::Zai => zai::create(w, req).await,
        ProviderKind::Venice => venice::create(w, req).await,
        ProviderKind::Fal => fal::create(w, req).await,
        ProviderKind::Replicate => replicate::create(w, req).await,
        ProviderKind::Bfl => bfl::create(w, req).await,
        ProviderKind::Stability => stability::create(w, req).await,
        ProviderKind::Elevenlabs => elevenlabs::create(w, req).await,
        ProviderKind::Runway => runway::create(w, req).await,
        ProviderKind::Luma => luma::create(w, req).await,
        ProviderKind::Ideogram => ideogram::create(w, req).await,
        ProviderKind::Recraft => recraft::create(w, req).await,
        ProviderKind::LocalModels => localai::create(w, req).await,
        _ => openai::create(w, req).await,
    }
}

/// Asks about a task, or about all of those one request started: done when each of them is, with
/// what those that worked made.
pub(crate) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let Some(all) = task.more.get(ALL) else {
        return follow_one(w, task).await;
    };
    let all: Vec<Task> = serde_json::from_value(all.clone())
        .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unknown task"))?;
    let mut made = Vec::new();
    for one in futures_util::future::join_all(all.iter().map(|t| follow_one(w, t))).await {
        match one {
            Ok(Progress::Done(c)) => made.push(Ok(c)),
            Ok(working) => return Ok(working),
            // Out of reach for a moment: not an answer about the task.
            Err(e) if e.kind.passing() => return Err(e),
            Err(e) => made.push(Err(e)),
        }
    }
    together(made).map(Progress::Done)
}

async fn follow_one(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    if !valid_task(&task.id) {
        return Err(ProviderError::new(ErrorKind::Protocol, "unknown task"));
    }
    match w.kind {
        ProviderKind::Gemini => gemini::follow(w, task).await,
        ProviderKind::Xai => xai::follow(w, task).await,
        ProviderKind::Openrouter => openrouter::follow(w, task).await,
        ProviderKind::Minimax => minimax::follow(w, task).await,
        ProviderKind::Zai => zai::follow(w, task).await,
        ProviderKind::Venice => venice::follow(w, task).await,
        ProviderKind::Fal => fal::follow(w, task).await,
        ProviderKind::Replicate => replicate::follow(w, task).await,
        ProviderKind::Bfl => bfl::follow(w, task).await,
        ProviderKind::Stability => stability::follow(w, task).await,
        ProviderKind::Elevenlabs => elevenlabs::follow(w, task).await,
        ProviderKind::Runway => runway::follow(w, task).await,
        ProviderKind::Luma => luma::follow(w, task).await,
        ProviderKind::Ideogram => ideogram::follow(w, task).await,
        kind => Err(ProviderError::unsupported(kind, "following a creation")),
    }
}

/// The models of a service that only creates.
pub(crate) async fn models(w: &Wire<'_>) -> Result<Vec<crate::ModelInfo>, ProviderError> {
    match w.kind {
        ProviderKind::Fal => fal::models(w).await,
        ProviderKind::Replicate => replicate::models(w).await,
        ProviderKind::Elevenlabs => elevenlabs::models(w).await,
        kind => Ok(shelf::models(kind)),
    }
}

/// The voices of a service that reads aloud.
pub(crate) async fn voices(w: &Wire<'_>) -> Result<Vec<crate::Voice>, ProviderError> {
    match w.kind {
        ProviderKind::Elevenlabs => elevenlabs::voices(w).await,
        _ => Ok(Vec::new()),
    }
}

/// Whether the key of a service that only creates works: a free request, refused to a wrong key.
pub(crate) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    match w.kind {
        ProviderKind::Fal => fal::check_key(w).await,
        ProviderKind::Replicate => replicate::check_key(w).await,
        ProviderKind::Bfl => bfl::check_key(w).await,
        ProviderKind::Stability => stability::check_key(w).await,
        ProviderKind::Elevenlabs => elevenlabs::check_key(w).await,
        ProviderKind::Runway => runway::check_key(w).await,
        ProviderKind::Luma => luma::check_key(w).await,
        ProviderKind::Ideogram => ideogram::check_key(w).await,
        ProviderKind::Recraft => recraft::check_key(w).await,
        kind => Err(ProviderError::unsupported(kind, "this key test")),
    }
}

/// A task's id goes into a path too, and comes from outside.
fn valid_task(id: &str) -> bool {
    valid_model(id)
}

/// Opens a creation's address for reading. The key goes to the service itself only, never to the
/// server a redirect points at; every address goes through the egress guard.
pub(crate) async fn open(
    wire: &Wire<'_>,
    url: &str,
    with_key: bool,
    timeout: Duration,
) -> Result<reqwest::Response, ProviderError> {
    let mut at = bragnan_net::validate_url(url)?;
    let out = wire.endpoint.out.as_ref();
    let own = |u: &bragnan_net::Url| u.origin() == wire.endpoint.base.origin();
    let trusted = |u: &bragnan_net::Url| wire.trusts(u);
    // A server of one's own gives files from its own address; everyone else's are public.
    let policy = |u: &bragnan_net::Url| {
        if own(u) {
            wire.endpoint.policy
        } else {
            bragnan_net::Policy::PublicOnly
        }
    };
    if with_key && trusted(&at) {
        let res = client_by(&at, policy(&at), timeout, out)
            .await?
            .get(at.clone())
            .headers(wire.headers.clone())
            .send()
            .await
            .map_err(|e| wire.endpoint.failed(&e))?;
        if !res.status().is_redirection() {
            return readable(res);
        }
        at = res
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|l| at.join(l).ok())
            .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "the file has no address"))?;
    }
    readable(bragnan_net::download::fetch_by(at.as_str(), policy(&at), timeout, out).await?)
}

fn readable(res: reqwest::Response) -> Result<reqwest::Response, ProviderError> {
    let status = res.status();
    if status.is_success() {
        Ok(res)
    } else {
        Err(ProviderError::from_status(
            status.as_u16(),
            "the created file could not be downloaded",
            None,
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn image(prompt: &str, count: u8) -> CreateRequest {
        CreateRequest {
            model: "m".into(),
            wish: Wish::Image {
                prompt: prompt.into(),
                count,
                shape: None,
                from: vec![],
                transparent: false,
            },
        }
    }

    #[test]
    fn impossible_requests_are_refused_before_any_call() {
        assert!(check(&image("a cat", 1)).is_ok());
        assert!(check(&image("  ", 1)).is_err());
        assert!(check(&image("a cat", 0)).is_err());
        assert!(check(&image("a cat", 5)).is_err());
        assert!(check(&image(&"a".repeat(MAX_PROMPT_CHARS + 1), 1)).is_err());
        let mut long = image("a", 1);
        long.wish = Wish::Sound {
            prompt: "rain".into(),
            seconds: Some(601),
        };
        assert!(check(&long).is_err());
        long.wish = Wish::Video {
            prompt: "rain".into(),
            seconds: None,
            shape: None,
            from: Some(Picture {
                mime: "text/html".into(),
                bytes: vec![1],
            }),
        };
        assert!(check(&long).is_err());
    }

    #[test]
    fn a_model_name_never_leaves_its_place_in_a_path() {
        for ok in [
            "gpt-image-2",
            "fal-ai/flux-2/edit",
            "a/b:c",
            "~google/x-latest",
            "v@1.0",
        ] {
            assert!(valid_model(ok), "{ok}");
        }
        for bad in ["", "../v1/keys", "a?b=c", "/etc", "a b", "a#b", "a%2e%2e/b", "é"] {
            assert!(!valid_model(bad), "{bad}");
        }
    }

    #[test]
    fn a_creation_never_prints_its_address_or_content() {
        let c = Creation::url("https://files.example/private?signature=abc");
        assert!(!format!("{c:?}").contains("signature"));
        let c = Creation::base64("data:image/png;base64,aGk=", Some("image/png")).unwrap();
        assert_eq!(c.source, Source::Bytes(b"hi".to_vec()));
        assert!(Creation::base64("%%%", None).is_err());
    }
}
