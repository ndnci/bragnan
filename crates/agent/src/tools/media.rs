//! Creating images, videos, music, sound effects and speech (ADR-0086), with the services the
//! person or the instance connected ([`crate::media_routes`]).
//!
//! What is created goes to Files, through the malware scan and the storage limit like any upload,
//! and is shown with the answer. A creation costs money at the service and sends it the words and
//! pictures given, so these are external, sensitive tools: they ask the person unless a rule of
//! theirs says otherwise, and the question names the service, the model, the pictures sent and the
//! price when it is known. The budgets hold the cost before the service is asked.
//!
//! A video takes minutes. Its task is kept ([`crate::media_jobs`]): a worker that stops is followed
//! by another one, which asks about the same task instead of paying twice.

use crate::said::Said;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use bragnan_core::config::Mode;
use bragnan_db::{db_err, sqlx};
use bragnan_files::{self as files, File, Limits, Stores, Upload, sniff};
use bragnan_providers::media::{
    Created, Creation, MAX_INPUT_BYTES, MAX_INPUTS, Picture, Shape, Source, Wish,
};
use bragnan_providers::{
    BoxFuture, ChatProvider, CreateRequest, ErrorKind, ModelUse, Progress, ProviderConfig, ProviderError,
    ProviderKind, Started, Task, build,
};
use bragnan_storage::stage::{Staged, stage, stage_bytes};
use futures_util::StreamExt;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::media_jobs::{Call, Job, Status};
use crate::media_routes::{self, Makers};
use crate::protocol::StepStatus;
use crate::reliability::{self, Reliability};
use crate::runs::{self, Run};
use crate::usage::{self, CallRecord, CallUsage, Hold, Made};
use crate::{providers, steps};

use super::files::size_text;
use super::{Effect, Refusal, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const CREATE_IMAGE: &str = "create_image";
pub const CREATE_VIDEO: &str = "create_video";
pub const CREATE_AUDIO: &str = "create_audio";

/// Largest created file kept.
const MAX_FILE: u64 = 1024 * 1024 * 1024;
/// The time left to store a creation and to say what happened, before the tool's own timeout.
const MARGIN: Duration = Duration::from_secs(60);
/// How often the service is asked about a task, at most.
const SLOWEST_LOOK: Duration = Duration::from_secs(10);
/// Looks in a row without an answer before a task is given up: about five minutes.
const MAX_SILENCE: u32 = 30;
/// How often the cost stays held while a task lasts; a hold ends by itself after 15 minutes.
const HOLD_AGAIN: Duration = Duration::from_secs(300);
/// Tokens one image is counted for before its cost is known, for models billed by the token.
const IMAGE_TOKENS: u64 = 6_000;

/// What the creating tools need besides the request's own context.
#[derive(Clone)]
pub struct MediaAccess {
    pub stores: Arc<Stores>,
    pub limits: Limits,
    pub mode: Mode,
    pub reliability: Reliability,
    /// How soon the service is first asked about a task.
    pub first_look: Duration,
}

impl MediaAccess {
    pub fn from_config(cfg: &bragnan_core::config::Config, stores: Arc<Stores>) -> Self {
        Self {
            stores,
            limits: Limits {
                default_quota: cfg.files.default_quota_bytes,
                scanning: cfg.files.clamav_addr.is_some(),
            },
            mode: cfg.mode,
            reliability: Reliability::from_config(cfg),
            first_look: Duration::from_secs(2),
        }
    }
}

pub fn all(access: MediaAccess) -> Vec<Arc<dyn Tool>> {
    [&*IMAGE, &*VIDEO, &*AUDIO]
        .into_iter()
        .map(|def| {
            Arc::new(Create {
                def,
                access: access.clone(),
            }) as Arc<dyn Tool>
        })
        .collect()
}

const SHAPES: [&str; 5] = ["square", "landscape", "portrait", "wide", "tall"];

fn name_field() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": 80,
            "description": "A short name for the file, without extension, in the person's language" })
}

static IMAGE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CREATE_IMAGE,
    title: "Create or change images",
    description: "Creates images from a description, or changes pictures of the person's Files (give their \
                  file ids in `from`: to edit a photo, combine pictures, or keep a style or a character). \
                  Describe the subject, style, light, framing and any text to write in it. The images are \
                  saved in Files and shown to the person under your answer. Not for charts or diagrams \
                  that must be exact.",
    parameters: json!({
        "type": "object",
        "properties": {
            "prompt": { "type": "string", "minLength": 1, "maxLength": 32000,
                        "description": "What to create, or what to change in the given pictures" },
            "count": { "type": "integer", "minimum": 1, "maximum": 4, "description": "How many variants (1 by default)" },
            "shape": { "enum": SHAPES, "description": "1:1, 3:2, 2:3, 16:9 or 9:16" },
            "from": { "type": "array", "maxItems": MAX_INPUTS, "items": { "type": "string", "maxLength": 40 },
                      "description": "File ids of pictures to change or take after" },
            "transparent": { "type": "boolean", "description": "A transparent background, for a logo or a cut-out" },
            "name": name_field(),
        },
        "required": ["prompt"],
        "additionalProperties": false
    }),
    effect: Effect::External,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(15 * 60),
    internal: false,
    core: false,
});

static VIDEO: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CREATE_VIDEO,
    title: "Create a video",
    description: "Creates a short video from a description, or brings a picture of the person's Files to life \
                  (its file id in `from`: the video starts on it). Describe the scene, what moves, the \
                  camera and the sound. It takes a few minutes and costs more than an image: make one at a \
                  time. The video is saved in Files and shown to the person under your answer.",
    parameters: json!({
        "type": "object",
        "properties": {
            "prompt": { "type": "string", "minLength": 1, "maxLength": 32000, "description": "What happens in the video" },
            "seconds": { "type": "integer", "minimum": 1, "maximum": 60,
                         "description": "How long; most models make 4 to 10 seconds and take the closest length they can" },
            "shape": { "enum": SHAPES, "description": "wide (16:9) or tall (9:16) suit videos best" },
            "from": { "type": "string", "maxLength": 40, "description": "File id of the picture it starts on" },
            "name": name_field(),
        },
        "required": ["prompt"],
        "additionalProperties": false
    }),
    effect: Effect::External,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(30 * 60),
    internal: false,
    core: false,
});

static AUDIO: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CREATE_AUDIO,
    title: "Create music, sounds or speech",
    description: "Creates an audio file: `music` from a description (style, mood, instruments, tempo, with \
                  lyrics or instrumental), a `sound` effect (rain on a roof, a door closing), or `speech`, \
                  a text read aloud. For speech, `prompt` is the exact text to read. The file is saved in \
                  Files and shown to the person under your answer.",
    parameters: json!({
        "type": "object",
        "properties": {
            "kind": { "enum": ["music", "sound", "speech"] },
            "prompt": { "type": "string", "minLength": 1, "maxLength": 32000,
                        "description": "The description, or the text to read for speech" },
            "lyrics": { "type": "string", "maxLength": 5000, "description": "Music: the words to sing" },
            "instrumental": { "type": "boolean", "description": "Music: no voice" },
            "seconds": { "type": "integer", "minimum": 1, "maximum": 600, "description": "Music and sound: how long" },
            "voice": { "type": "string", "maxLength": 100,
                       "description": "Speech: a voice of the service, only when the person named one" },
            "name": name_field(),
        },
        "required": ["kind", "prompt"],
        "additionalProperties": false
    }),
    effect: Effect::External,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(20 * 60),
    internal: false,
    core: false,
});

/// What a call asks for, before its pictures are read.
#[derive(Debug, Clone, PartialEq)]
struct Order {
    wanted: ModelUse,
    words: String,
    count: u8,
    seconds: Option<u32>,
    shape: Option<Shape>,
    from: Vec<Uuid>,
    transparent: bool,
    lyrics: Option<String>,
    instrumental: bool,
    voice: Option<String>,
    name: Option<String>,
}

impl Order {
    /// `args` already fit the tool's schema.
    fn read(tool: &str, args: &Value) -> Result<Self, ToolError> {
        let text = |k: &str| {
            args[k]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let wanted = match (tool, args["kind"].as_str()) {
            (CREATE_IMAGE, _) => ModelUse::Image,
            (CREATE_VIDEO, _) => ModelUse::Video,
            (_, Some("sound")) => ModelUse::Sound,
            (_, Some("speech")) => ModelUse::Speech,
            _ => ModelUse::Music,
        };
        let ids = match &args["from"] {
            Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
            one => Vec::from_iter(one.as_str()),
        };
        let from = ids
            .into_iter()
            .map(|id| Uuid::parse_str(id.trim()))
            .collect::<Result<_, _>>()
            .map_err(|_| ToolError::Invalid("from takes the ids of files: use find_files.".into()))?;
        let number = |k: &str| args[k].as_u64().and_then(|n| u32::try_from(n).ok());
        Ok(Self {
            wanted,
            words: text("prompt").ok_or_else(|| ToolError::Invalid("prompt says what to create.".into()))?,
            count: number("count").map_or(1, |n| n.clamp(1, 4) as u8),
            seconds: number("seconds"),
            shape: args["shape"].as_str().and_then(Shape::parse),
            from,
            transparent: args["transparent"] == true,
            lyrics: text("lyrics"),
            instrumental: args["instrumental"] == true,
            voice: text("voice"),
            name: text("name"),
        })
    }

    fn wish(&self, mut pictures: Vec<Picture>) -> Wish {
        let prompt = self.words.clone();
        match self.wanted {
            ModelUse::Video => Wish::Video {
                prompt,
                seconds: self.seconds,
                shape: self.shape,
                from: pictures.pop(),
            },
            ModelUse::Music => Wish::Music {
                prompt,
                lyrics: self.lyrics.clone(),
                seconds: self.seconds,
                instrumental: self.instrumental,
            },
            ModelUse::Sound => Wish::Sound {
                prompt,
                seconds: self.seconds,
            },
            ModelUse::Speech => Wish::Speech {
                text: prompt,
                voice: self.voice.clone(),
            },
            _ => Wish::Image {
                prompt,
                count: self.count,
                shape: self.shape,
                from: pictures,
                transparent: self.transparent,
            },
        }
    }

    /// What it amounts to, for its cost. A length nobody asked for is counted as an ordinary one:
    /// services do not say the length they chose.
    fn made(&self, files: u32, usd_micros: Option<i64>) -> Made {
        let usual = match self.wanted {
            ModelUse::Video => Some(8),
            ModelUse::Music => Some(60),
            ModelUse::Sound => Some(10),
            _ => None,
        };
        Made {
            makes: self.wanted,
            files,
            seconds: usual.map(|u| self.seconds.unwrap_or(u)),
            characters: self.words.chars().count() as u32,
            usd_micros,
        }
    }

    /// The most it should cost, before it is asked for.
    fn estimate(&self) -> CallUsage {
        let images = if self.wanted == ModelUse::Image {
            u64::from(self.count)
        } else {
            0
        };
        CallUsage {
            tokens_in: usage::estimate_tokens(self.words.len()),
            tokens_out: images * IMAGE_TOKENS,
            estimated: true,
            made: Some(self.made(u32::from(self.count), None)),
            ..CallUsage::default()
        }
    }
}

fn plural(wanted: ModelUse) -> &'static str {
    match wanted {
        ModelUse::Image => "images",
        ModelUse::Video => "videos",
        ModelUse::Music => "music",
        ModelUse::Sound => "sound effects",
        _ => "speech",
    }
}

/// "an image", "3 images", "a video"…
fn said(wanted: ModelUse, n: usize) -> Said {
    match wanted {
        ModelUse::Image if n > 1 => said!("{n} images", n = n),
        ModelUse::Image => "an image".into(),
        ModelUse::Video => "a video".into(),
        ModelUse::Music => "a piece of music".into(),
        ModelUse::Sound => "a sound effect".into(),
        _ => "a spoken text".into(),
    }
}

/// A connected service ready to be asked.
struct Maker {
    provider: Box<dyn ChatProvider>,
    provider_id: Option<Uuid>,
    model: String,
    label: String,
}

struct Create {
    def: &'static ToolDef,
    access: MediaAccess,
}

fn failed(e: bragnan_core::Error) -> ToolError {
    ToolError::Failed(e.message)
}

/// How asking one service ended.
enum Asked {
    Made(Created),
    /// Another service may do it.
    Next(ProviderError),
}

impl Create {
    async fn run(&self, ctx: &ToolCtx) -> Result<Run, ToolError> {
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let run = runs::get(&mut tx, ctx.run_id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(run)
    }

    async fn makers(&self, ctx: &ToolCtx, wanted: ModelUse) -> Result<Makers, ToolError> {
        let run = self.run(ctx).await?;
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let makers = media_routes::makers(&mut tx, ctx.scope, run.workspace_id, wanted).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(makers)
    }

    /// Why nothing can be created, when nothing can.
    fn nobody(&self, wanted: ModelUse, makers: &Makers) -> Option<Refusal> {
        if !makers.is_empty() {
            return None;
        }
        let what = plural(wanted);
        if makers.kept_private {
            return Some(Refusal {
                summary: "Kept on your own server: no service there can make it.",
                told: format!(
                    "The person's profile is Private: nothing may leave their own server, and no model there \
                     makes {what}. Tell them so; they can choose another profile in My Bragnan → Models."
                ),
            });
        }
        if self.access.mode.allows_fake_providers() {
            return None;
        }
        Some(Refusal {
            summary: "No connected service can make it.",
            told: format!(
                "No connected service makes {what}. Tell the person they can add one in My Bragnan → Models \
                 (OpenAI, Google Gemini, fal, Replicate, ElevenLabs and others), then ask again."
            ),
        })
    }

    /// The service of a job, or of a choice, with its key.
    async fn maker(&self, ctx: &ToolCtx, provider_id: Option<Uuid>, model: &str) -> Result<Maker, ToolError> {
        let (cfg, label) = match provider_id {
            Some(id) => {
                let mut tx = ctx.db.scoped(ctx.scope).await?;
                let (row, mut cfg) = providers::config(&mut tx, &ctx.envelope, ctx.scope, id).await?;
                tx.commit().await.map_err(db_err)?;
                let clients = providers::sign_in_clients();
                providers::attach_token(&mut cfg, &row, &ctx.db, &ctx.envelope, &clients, ctx.scope);
                (cfg, row.label)
            }
            None => {
                let cfg = ProviderConfig {
                    kind: ProviderKind::Fake,
                    base_url: None,
                    api_key: None,
                    allow_private: false,
                    token: None,
                    mask: None,
                    names_app: true,
                    out: None,
                };
                (cfg, "Offline test model".to_owned())
            }
        };
        Ok(Maker {
            provider: build(cfg, self.access.mode).map_err(|e| ToolError::Failed(e.message))?,
            provider_id,
            model: model.to_owned(),
            label,
        })
    }

    /// The pictures given, read from Files as the person.
    async fn pictures(&self, ctx: &ToolCtx, from: &[Uuid]) -> Result<Vec<Picture>, ToolError> {
        let mut out = Vec::new();
        for id in from {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let d = files::download(&mut tx, *id, None)
                .await
                .map_err(|e| ToolError::Invalid(format!("The file {id} cannot be used: {}", e.message)))?;
            tx.commit().await.map_err(db_err)?;
            let known = ["image/png", "image/jpeg", "image/webp", "image/gif"].contains(&d.mime.as_str());
            if !known {
                return Err(ToolError::Invalid(format!(
                    "“{}” is not a PNG, JPEG, WebP or GIF picture ({}).",
                    d.name, d.mime
                )));
            }
            if d.size > MAX_INPUT_BYTES as i64 {
                return Err(ToolError::Invalid(format!(
                    "“{}” is too large ({}): a picture given may have {}.",
                    d.name,
                    size_text(d.size),
                    size_text(MAX_INPUT_BYTES as i64)
                )));
            }
            let mut body = files::open(&self.access.stores, ctx.db.system(), &d).await?;
            let mut bytes = Vec::with_capacity(d.size as usize);
            while let Some(chunk) = body.next().await {
                let chunk = chunk.map_err(|_| ToolError::Failed("A picture could not be read.".into()))?;
                bytes.extend_from_slice(&chunk);
            }
            out.push(Picture { mime: d.mime, bytes });
        }
        Ok(out)
    }

    /// Holds the cost of an order on the budgets.
    async fn hold(&self, ctx: &ToolCtx, maker: &Maker, order: &Order) -> Result<Uuid, ToolError> {
        let estimate = order.estimate();
        let price = self.price(ctx, maker.provider_id, &maker.model).await?;
        let micros = price.map_or(0, |p| p.cost(&estimate));
        let tokens = (estimate.tokens_in + estimate.tokens_out) as i64;
        match usage::reserve(&ctx.db, ctx.scope, ctx.run_id, micros, tokens).await? {
            Hold::Granted(id) => Ok(id),
            Hold::Refused(hit) => Err(ToolError::Failed(format!(
                "Not created, to stay under a spending limit: {}. {}",
                hit.describe(),
                hit.raise()
            ))),
        }
    }

    async fn price(
        &self,
        ctx: &ToolCtx,
        provider_id: Option<Uuid>,
        model: &str,
    ) -> Result<Option<usage::Price>, ToolError> {
        let Some(provider_id) = provider_id else {
            return Ok(None);
        };
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let currency = usage::instance_currency(&mut tx).await?;
        let price = usage::price_at(&mut tx, provider_id, model, OffsetDateTime::now_utc()).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(price.filter(|p| p.currency == currency))
    }

    /// Asks one service, again after a wait when it is only busy, and follows the task it gives.
    async fn ask(&self, ctx: &ToolCtx, maker: &Maker, wish: &Wish, hold: Uuid) -> Result<Asked, ToolError> {
        let mut again = 0;
        let started = loop {
            let since = Instant::now();
            let request = CreateRequest {
                model: maker.model.clone(),
                wish: wish.clone(),
            };
            match maker.provider.create(request).await {
                Ok(s) => break s,
                Err(e) => {
                    let wait =
                        self.access
                            .reliability
                            .wait(&e, again, since.elapsed(), reliability::random());
                    let Some(wait) = wait else {
                        reliability::rest(maker.provider_id, &maker.model, &e);
                        return Ok(Asked::Next(e));
                    };
                    again += 1;
                    tokio::time::sleep(wait).await;
                }
            }
        };
        reliability::works(maker.provider_id, &maker.model);
        match started {
            Started::Done(c) => Ok(Asked::Made(c)),
            Started::Working(task) => {
                call(ctx).working(&task).await?;
                self.follow(ctx, maker, &task, Some(hold)).await
            }
        }
    }

    /// Asks about a task until it is done.
    async fn follow(
        &self,
        ctx: &ToolCtx,
        maker: &Maker,
        task: &Task,
        hold: Option<Uuid>,
    ) -> Result<Asked, ToolError> {
        let mut wait = self.access.first_look;
        let mut held = Instant::now();
        let mut silent = 0;
        let mut said = None;
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        loop {
            match maker.provider.follow(task).await {
                Ok(Progress::Done(c)) => return Ok(Asked::Made(c)),
                Ok(Progress::Working(percent)) => {
                    silent = 0;
                    let step = percent.map(|p| p / 5);
                    if said != Some(step) {
                        said = Some(step);
                        let summary = match percent {
                            Some(p) => said!(
                                "{service} is making it ({percent}%).",
                                service = maker.label,
                                percent = p
                            ),
                            None => said!("{service} is making it.", service = maker.label),
                        };
                        let running = StepStatus::Running;
                        steps::set_status(
                            &ctx.db,
                            ctx.scope,
                            ctx.run_id,
                            ctx.step_id,
                            running,
                            Some(&summary.in_language(&locale)),
                        )
                        .await?;
                    }
                }
                Err(e) if e.kind.passing() && silent < MAX_SILENCE => silent += 1,
                Err(e) => return Ok(Asked::Next(e)),
            }
            if let Some(hold) = hold
                && held.elapsed() > HOLD_AGAIN
            {
                usage::keep(&ctx.db, ctx.scope, ctx.run_id, hold).await?;
                held = Instant::now();
            }
            tokio::time::sleep(wait).await;
            wait = wait.mul_f32(1.5).min(SLOWEST_LOOK);
        }
    }

    /// Tries each service in turn.
    async fn make(&self, ctx: &ToolCtx, run: &Run, order: &Order) -> Result<ToolOutput, ToolError> {
        let makers = self.makers(ctx, order.wanted).await?;
        if let Some(r) = self.nobody(order.wanted, &makers) {
            return Err(ToolError::Failed(r.told));
        }
        let wish = order.wish(self.pictures(ctx, &order.from).await?);
        let mut choices: Vec<(Option<Uuid>, String)> = makers
            .first
            .into_iter()
            .chain(
                makers
                    .others
                    .into_iter()
                    .filter(|_| self.access.reliability.failover),
            )
            .map(|c| (Some(c.provider.id), c.model))
            .collect();
        if choices.is_empty() {
            choices.push((None, "offline".into()));
        }
        // Those that just failed are asked last.
        choices.sort_by_key(|(id, model)| reliability::is_resting(*id, model));
        let mut why = Vec::new();
        for (provider_id, model) in choices {
            let maker = match self.maker(ctx, provider_id, &model).await {
                Ok(m) => m,
                Err(e) => {
                    why.push(e.told());
                    continue;
                }
            };
            let hold = self.hold(ctx, &maker, order).await?;
            call(ctx).sending(order.wanted, provider_id, &model, hold).await?;
            let error = match self.ask(ctx, &maker, &wish, hold).await? {
                Asked::Made(c) => return self.finish(ctx, run, &maker, order, c, None).await,
                Asked::Next(e) => e,
            };
            usage::release(&ctx.db, ctx.scope, ctx.run_id, hold).await?;
            call(ctx).failed().await?;
            let refused = error.kind == ErrorKind::BadRequest;
            why.push(format!("{} ({model}): {}", maker.label, error.message));
            // A description one service refuses is not tried on the next one.
            if refused {
                break;
            }
        }
        Err(ToolError::Failed(format!(
            "Nothing was created. {}",
            why.join("; ")
        )))
    }

    /// Counts what was made, stores it and shows it. `before` is the job of an interrupted call.
    async fn finish(
        &self,
        ctx: &ToolCtx,
        run: &Run,
        maker: &Maker,
        order: &Order,
        created: Created,
        before: Option<Job>,
    ) -> Result<ToolOutput, ToolError> {
        let call = call(ctx);
        let job = match before {
            Some(j) => j,
            None => call
                .find()
                .await?
                .ok_or_else(|| ToolError::Failed("The creation was lost.".into()))?,
        };
        // Counted first: it is made, whether it can be stored or not.
        if job.reservation_id.is_some() {
            let usage = CallUsage {
                tokens_in: created.usage.input_tokens,
                tokens_out: created.usage.output_tokens,
                estimated: created.usd_micros.is_none() && order.seconds.is_none(),
                made: Some(order.made(created.files.len() as u32, created.usd_micros)),
                ..CallUsage::default()
            };
            self.count(ctx, run, maker, usage, job.reservation_id).await?;
        }
        let mut stored = job.files.clone();
        let total = created.files.len();
        let mut problem = None;
        for (i, one) in created.files.into_iter().enumerate().skip(stored.len()) {
            match self
                .store(ctx, maker, order, one, (total > 1).then_some(i + 1))
                .await
            {
                Ok(f) => {
                    call.stored(f.id).await?;
                    stored.push(f.id);
                }
                Err(e) => {
                    problem = Some(e.told());
                    break;
                }
            }
        }
        if stored.is_empty() {
            call.failed().await?;
            let why = problem.unwrap_or_else(|| "The service gave nothing.".into());
            return Err(ToolError::Failed(format!(
                "{} made it, but it could not be saved in Files: {why}",
                maker.label
            )));
        }
        let files = self.files(ctx, &stored).await?;
        let shown: Vec<Value> = files
            .iter()
            .map(|f| json!({ "id": f.id, "name": f.name, "mime": f.mime }))
            .collect();
        call.done(
            ctx.step_id,
            json!({ "step_id": ctx.step_id, "use": order.wanted.as_str(), "model": maker.model,
                    "service": maker.label, "files": shown }),
        )
        .await?;
        Ok(output(order.wanted, &maker.model, &maker.label, &files, problem))
    }

    async fn count(
        &self,
        ctx: &ToolCtx,
        run: &Run,
        maker: &Maker,
        usage: CallUsage,
        reservation: Option<Uuid>,
    ) -> Result<(), ToolError> {
        usage::record(
            &ctx.db,
            ctx.scope,
            CallRecord {
                run,
                step_id: Some(ctx.step_id),
                provider_id: maker.provider_id,
                model: &maker.model,
                usage,
                reservation,
            },
        )
        .await?;
        call(ctx).counted().await?;
        Ok(())
    }

    async fn files(&self, ctx: &ToolCtx, ids: &[Uuid]) -> Result<Vec<File>, ToolError> {
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let mut out = Vec::new();
        for id in ids {
            out.push(files::get(&mut tx, *id).await?);
        }
        tx.commit().await.map_err(db_err)?;
        Ok(out)
    }

    /// Puts one creation into Files.
    async fn store(
        &self,
        ctx: &ToolCtx,
        maker: &Maker,
        order: &Order,
        one: Creation,
        number: Option<usize>,
    ) -> Result<File, ToolError> {
        let staged = self.fetch(maker, one.source).await?;
        let mime = sniff::sniff(&staged.head, "");
        let Some(ext) = extension(order.wanted, mime) else {
            staged.discard().await;
            return Err(ToolError::Failed(format!(
                "the service gave something else than what was asked ({mime})."
            )));
        };
        let mut name = file_name(order.name.as_deref().unwrap_or(&order.words), order.wanted);
        if let Some(n) = number {
            name.push_str(&format!(" {n}"));
        }
        let up = Upload {
            name: format!("{name}.{ext}"),
            provenance: Some(
                json!({ "source": "created", "run_id": ctx.run_id, "step_id": ctx.step_id,
                                     "model": maker.model, "service": maker.label }),
            ),
            ..Default::default()
        };
        let stored = files::store_upload(
            &ctx.db,
            &self.access.stores,
            ctx.scope,
            &up,
            &staged,
            self.access.limits,
        )
        .await;
        staged.discard().await;
        let mut file = stored.map_err(failed)?;
        crate::habits::file_made(&ctx.db, ctx.scope, &mut file).await;
        Ok(file)
    }

    /// The bytes of a creation, in the staging folder.
    async fn fetch(&self, maker: &Maker, source: Source) -> Result<Staged, ToolError> {
        let dir = self.access.stores.staging_dir();
        let (url, with_key) = match source {
            Source::Bytes(b) => {
                return stage_bytes(&dir, &b)
                    .await
                    .map_err(|_| ToolError::Failed("the file could not be stored.".into()));
            }
            Source::Url { url, with_key } => (url, with_key),
        };
        let mut tries = 0;
        loop {
            tries += 1;
            let why = match maker.provider.open(&url, with_key).await {
                Ok(res) => match stage(&dir, Box::pin(res.bytes_stream()), MAX_FILE).await {
                    Ok(s) => return Ok(s),
                    Err(bragnan_storage::StoreError::TooLarge) => {
                        return Err(ToolError::Failed("the file is larger than 1 GB.".into()));
                    }
                    Err(_) => "the download was interrupted.".to_owned(),
                },
                Err(e) => e.message,
            };
            if tries == 3 {
                return Err(ToolError::Failed(why));
            }
            tokio::time::sleep(self.access.first_look).await;
        }
    }

    /// Runs `work` until the person stops the request or the time is over. What a service was
    /// asked for is then counted: it makes it, and bills it, whoever waits for it.
    async fn within(
        &self,
        ctx: &ToolCtx,
        run: &Run,
        order: &Order,
        work: impl Future<Output = Result<ToolOutput, ToolError>>,
    ) -> Result<ToolOutput, ToolError> {
        let limit = self.def.timeout.saturating_sub(MARGIN);
        let why = tokio::select! {
            r = work => return r,
            () = stopped(ctx, run.parent_run_id.unwrap_or(run.id)) => "Stopped by the person before it was ready.".to_owned(),
            () = tokio::time::sleep(limit) => {
                format!("The service did not finish in {} minutes: given up.", limit.as_secs() / 60)
            }
        };
        if let Some(job) = call(ctx).find().await?
            && matches!(job.status, Status::Sending | Status::Working)
        {
            if job.reservation_id.is_some() {
                let maker = self.maker(ctx, job.provider_id, &job.model).await?;
                let usage = CallUsage {
                    tokens_out: 0,
                    ..order.estimate()
                };
                self.count(ctx, run, &maker, usage, job.reservation_id).await?;
            }
            call(ctx).failed().await?;
        }
        Err(ToolError::Failed(why))
    }

    /// What became of an interrupted call: `None` when nobody can tell.
    async fn resume(&self, ctx: &ToolCtx, args: &Value) -> Result<Option<ToolOutput>, ToolError> {
        let order = Order::read(self.def.name, args)?;
        let Some(job) = call(ctx).find().await? else {
            return Ok(None);
        };
        let maker = self.maker(ctx, job.provider_id, &job.model).await?;
        if job.status == Status::Done {
            let files = self.files(ctx, &job.files).await?;
            return Ok(Some(output(
                order.wanted,
                &maker.model,
                &maker.label,
                &files,
                None,
            )));
        }
        let (Status::Working, Some(task)) = (&job.status, job.task()) else {
            return Ok(None);
        };
        let run = self.run(ctx).await?;
        let work = async {
            match self.follow(ctx, &maker, &task, job.reservation_id).await? {
                Asked::Made(c) => self.finish(ctx, &run, &maker, &order, c, Some(job.clone())).await,
                Asked::Next(e) => {
                    if let Some(hold) = job.reservation_id {
                        usage::release(&ctx.db, ctx.scope, ctx.run_id, hold).await?;
                    }
                    call(ctx).failed().await?;
                    Err(ToolError::Failed(e.message))
                }
            }
        };
        self.within(ctx, &run, &order, work).await.map(Some)
    }

    /// What the person reads before they say yes: who gets what, and the price.
    async fn note(&self, ctx: &ToolCtx, args: &Value) -> Result<String, ToolError> {
        let order = Order::read(self.def.name, args)?;
        let makers = self.makers(ctx, order.wanted).await?;
        let Some(c) = makers.first.first() else {
            return Err(ToolError::Failed("offline".into()));
        };
        let mut note = format!("{} makes it with {}.", c.provider.label, c.model);
        if !order.from.is_empty() {
            let names: Vec<String> = match self.files(ctx, &order.from).await {
                Ok(all) => all.into_iter().map(|f| format!("“{}”", f.name)).collect(),
                Err(_) => vec!["a file that is not in Files".into()],
            };
            note.push_str(&format!(" Sent to it: {}.", names.join(", ")));
        }
        let cost = match self.price(ctx, Some(c.provider.id), &c.model).await? {
            Some(p) => {
                let micros = p.cost(&order.estimate());
                format!(" About {:.2} {}.", micros as f64 / 1e6, p.currency)
            }
            None => " Its price is not known here: see the service's own.".to_owned(),
        };
        note.push_str(&cost);
        Ok(note)
    }
}

fn call(ctx: &ToolCtx) -> Call<'_> {
    Call {
        db: &ctx.db,
        scope: ctx.scope,
        run_id: ctx.run_id,
        key: &ctx.idempotency_key,
    }
}

/// Ends when the person stops the request.
async fn stopped(ctx: &ToolCtx, run_id: Uuid) {
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        match runs::controls(&ctx.db, ctx.scope, run_id).await {
            Ok(c) if c.cancel => return,
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "the request's controls could not be read"),
        }
    }
}

/// The extension of a created file, when it is of the wanted kind.
fn extension(wanted: ModelUse, mime: &str) -> Option<&'static str> {
    Some(match (wanted, mime) {
        (ModelUse::Image, "image/png") => "png",
        (ModelUse::Image, "image/jpeg") => "jpg",
        (ModelUse::Image, "image/webp") => "webp",
        (ModelUse::Image, "image/gif") => "gif",
        (ModelUse::Image, "image/avif") => "avif",
        (ModelUse::Image, "image/svg+xml") => "svg",
        (ModelUse::Video, "video/mp4") => "mp4",
        (ModelUse::Video, "video/webm") => "webm",
        (ModelUse::Video, "video/quicktime") => "mov",
        (ModelUse::Image | ModelUse::Video, _) => return None,
        (_, "audio/mpeg") => "mp3",
        (_, "audio/wav") => "wav",
        (_, "audio/ogg") => "ogg",
        (_, "audio/flac") => "flac",
        (_, "audio/mp4" | "video/mp4") => "m4a",
        (_, "video/webm") => "weba",
        _ => return None,
    })
}

/// A file name from the name given, else from the first words of the description.
fn file_name(from: &str, wanted: ModelUse) -> String {
    const LONGEST: usize = 60;
    let plain: String = from
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '\'' | '’') {
                c
            } else {
                ' '
            }
        })
        .collect();
    let mut name = String::new();
    for word in plain.split_whitespace() {
        if name.chars().count() + word.chars().count() >= LONGEST {
            break;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(word);
    }
    if name.is_empty() {
        wanted.as_str().to_owned()
    } else {
        name
    }
}

fn output(
    wanted: ModelUse,
    model: &str,
    service: &str,
    files: &[File],
    problem: Option<String>,
) -> ToolOutput {
    let what = said(wanted, files.len());
    let list: Vec<String> = files
        .iter()
        .map(|f| {
            let size = size_text(f.size);
            let at = bragnan_core::app_links::file(f.id);
            format!("- “{}” ({}, {size}), file id {}, at {at}", f.name, f.mime, f.id)
        })
        .collect();
    let problem = problem.map_or(String::new(), |p| format!("\nThe others could not be saved: {p}"));
    ToolOutput {
        content: format!(
            "Created {what} with {model} ({service}), saved in Files and shown to the person under your \
             answer:\n{}{problem}\nYou have not seen or heard it: do not describe more than what was asked \
             for. Do not repeat the list or the addresses.",
            list.join("\n")
        ),
        summary: said!(
            "Created with {model} ({service}): {what}.",
            model = model,
            service = service,
            what = what
        ),
        subject: files.first().and_then(|f| Subject::new("file", f.id)),
    }
}

impl Tool for Create {
    fn def(&self) -> &ToolDef {
        self.def
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let order = Order::read(self.def.name, &args)?;
            let run = self.run(&ctx).await?;
            self.within(&ctx, &run, &order, self.make(&ctx, &run, &order))
                .await
        })
    }

    fn reconcile(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<Option<ToolOutput>, ToolError>> {
        Box::pin(async move { self.resume(&ctx, &args).await })
    }

    fn refusal<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async move {
            let order = Order::read(self.def.name, args).ok()?;
            let makers = self.makers(ctx, order.wanted).await.ok()?;
            self.nobody(order.wanted, &makers)
        })
    }

    fn approval_note<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move { self.note(ctx, args).await.ok() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(tool: &str, args: Value) -> Order {
        Order::read(tool, &args).expect("an order")
    }

    #[test]
    fn a_call_becomes_what_was_asked() {
        let o = order(
            CREATE_AUDIO,
            json!({ "kind": "music", "prompt": " slow jazz ", "seconds": 30, "instrumental": true }),
        );
        assert_eq!(o.wanted, ModelUse::Music);
        assert_eq!(
            o.wish(vec![]),
            Wish::Music {
                prompt: "slow jazz".into(),
                lyrics: None,
                seconds: Some(30),
                instrumental: true
            }
        );
        let id = Uuid::now_v7();
        let o = order(
            CREATE_VIDEO,
            json!({ "prompt": "waves", "from": id.to_string(), "shape": "tall" }),
        );
        assert_eq!((o.from.as_slice(), o.shape), ([id].as_slice(), Some(Shape::Tall)));
        let bad = Order::read(CREATE_IMAGE, &json!({ "prompt": "x", "from": ["photo.png"] }));
        assert!(matches!(bad, Err(ToolError::Invalid(_))));
    }

    #[test]
    fn a_length_nobody_asked_for_still_has_a_cost() {
        let o = order(CREATE_VIDEO, json!({ "prompt": "waves" }));
        assert_eq!(o.estimate().made.and_then(|m| m.seconds), Some(8));
        let o = order(CREATE_VIDEO, json!({ "prompt": "waves", "seconds": 5 }));
        assert_eq!(o.made(1, None).seconds, Some(5));
    }

    #[test]
    fn names_come_from_the_words_and_hold_no_path() {
        let name = |s: &str| file_name(s, ModelUse::Image);
        assert_eq!(name("../../etc/passwd"), "etc passwd");
        assert_eq!(name("Un chat, l’été: portrait!"), "Un chat l’été portrait");
        assert_eq!(name("…"), "image");
        assert!(name(&"word ".repeat(50)).chars().count() <= 60);
        assert_eq!(name(&"a".repeat(200)), "image");
    }

    #[test]
    fn only_the_wanted_kind_is_kept() {
        assert_eq!(extension(ModelUse::Image, "image/png"), Some("png"));
        assert_eq!(extension(ModelUse::Image, "text/html"), None);
        assert_eq!(extension(ModelUse::Video, "image/png"), None);
        assert_eq!(extension(ModelUse::Music, "audio/mpeg"), Some("mp3"));
        assert_eq!(extension(ModelUse::Speech, "application/x-executable"), None);
    }
}
