//! `request_feature` (ADR-0091): what the assistant does when a request needs a feature that is off.
//! It is asked every time, and approving is the decision: an administrator's turns a feature of the code
//! sandbox on and the request goes on with its tools, anyone else's sends their request to the
//! administrators. What is set up on a screen (ADR-0111) is not approved here by an administrator: a part of
//! the server to install, or a service that creates what was asked (ADR-0253), is put on a card under the answer
//! (ADR-0140), for the rest they are given the way.
//! The tool never turns anything on by itself: the database accepts that from an
//! administrator only. While nothing a request may need is off, it is found by search like any other.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::ErrorKind;
use bragnan_db::{db_err, sqlx};
use bragnan_notify::text;
use bragnan_providers::BoxFuture;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::images::ImageState;
use serde_json::{Value, json};

use super::propose::{self, PROPOSE};
use super::{Effect, Refusal, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::feature_requests::{self as requests, Feature, Here, Setup};
use crate::proposals::{Thing, Wanted};
use crate::sandbox_features::{self as features, Features};
use crate::toolset::FOUND_PREFIX;

pub const REQUEST: &str = "request_feature";

/// How long the request waits for the software of a feature to be downloaded.
const PATIENCE: Duration = Duration::from_secs(240);
const LOOK_EVERY: Duration = Duration::from_secs(3);

/// `needed`: something a request may need is off, so the tool is always offered.
pub fn tool(sandbox: Option<SandboxClient>, initial: Features, setup: Setup, needed: bool) -> Arc<dyn Tool> {
    Arc::new(RequestFeature {
        sandbox,
        initial,
        setup,
        needed,
    })
}

struct RequestFeature {
    sandbox: Option<SandboxClient>,
    /// The features on until an administrator chooses.
    initial: Features,
    setup: Setup,
    needed: bool,
}

static FOUND: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    core: false,
    ..DEF.clone()
});

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: REQUEST,
    title: "Ask for a feature that is off",
    description: "Asks for a feature of this instance that is off or not set up, when the request needs \
                  it: `code` (run programs), `internet` (programs that reach the internet), `browser` \
                  (read and use web pages), `app_builds` (apps in Rust), `workshop` (install software and \
                  keep it), `search` (a web search service), `voice` (speech kept on this server: voice \
                  already works with the browser's own), `chat_app` \
                  (talking to you from Telegram, WhatsApp…: name it), `kit` (a science kit for the \
                  workshop: name it), `images`, `videos`, `music`, `sounds` (sound effects), `speech` (a text \
                  read aloud in a file): a service that creates them. The person sees the request and approves it; an administrator turns \
                  it on at once, anyone else asks their administrators. Say in `reason`, in the person's \
                  language, what it is for: administrators read it, so leave out private details.",
    parameters: json!({
        "type": "object",
        "properties": {
            "feature": { "enum": Feature::ALL.map(Feature::as_str) },
            "reason": { "type": "string", "minLength": 3, "maxLength": requests::MAX_NOTE }
        },
        "required": ["feature", "reason"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Critical,
    timeout: Duration::from_secs(300),
    internal: false,
    core: true,
});

/// What is known when the tool is called.
struct Asked {
    feature: Feature,
    here: Here,
    /// It is there already.
    on: bool,
    admin: bool,
    waiting: bool,
    locale: String,
}

fn feature_of(args: &Value) -> Result<Feature, ToolError> {
    args["feature"]
        .as_str()
        .and_then(Feature::parse)
        .ok_or_else(|| ToolError::Invalid("No such feature.".into()))
}

impl RequestFeature {
    async fn look(&self, ctx: &ToolCtx, args: &Value) -> Result<Asked, ToolError> {
        let feature = feature_of(args)?;
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let on = features::current(&mut tx, self.initial).await?;
        let admin = bragnan_db::can(&mut tx, feature.capability()).await?;
        let waiting = requests::asked_at(&mut tx, feature).await?.is_some();
        let created = requests::created(&mut tx, feature, false).await?;
        let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        let here = Here {
            features: on,
            sandbox: self.sandbox.is_some(),
            setup: self.setup.clone(),
        };
        Ok(Asked {
            feature,
            on: created || feature.is_on(&here),
            here,
            admin,
            waiting,
            locale: locale.unwrap_or_else(|| "en".into()),
        })
    }

    /// What a card proposes to this administrator, instead of asking: a service to add, on its screen, or a part of the
    /// server. Never a part once the request has read outside content: a page may be behind it, and installing asks for
    /// a password.
    fn card(asked: &Asked, outside: bool) -> Option<Thing> {
        if asked.on || !asked.admin {
            return None;
        }
        if asked.feature.creates().is_some() {
            return Some(Thing::Feature(asked.feature));
        }
        asked.feature.part().filter(|_| !outside).and_then(Thing::named)
    }

    /// Why there is nothing to ask, if so.
    async fn pointless(&self, asked: &Asked, outside: bool) -> Option<Refusal> {
        let refused = |summary: &'static str, told: String| Some(Refusal { summary, told });
        let feature = asked.feature;
        if asked.on {
            return refused(
                "This is already on.",
                "This feature is already on: use its tools (find_tools finds them).".into(),
            );
        }
        if !asked.admin && asked.waiting {
            return refused(
                "Already asked: the administrators have not answered yet.",
                "The person already sent this request and no administrator has answered yet. Tell them so \
                 and do what you can without it."
                    .into(),
            );
        }
        if Self::card(asked, outside).is_some() {
            return None;
        }
        // Set up in Administration, where the service is chosen and the server may ask for a recent
        // sign-in: an administrator gets a card with it filled in or goes there, anyone else asks them to.
        if let Some((_, path)) = feature.set_up_in() {
            let card = match feature.proposed_as() {
                Some(ids) => format!("Propose it with {PROPOSE} ({ids}), or give"),
                None => "Give".to_owned(),
            };
            return asked.admin.then(|| Refusal {
                summary: "An administrator sets this up in Administration.",
                told: format!(
                    "The person is an administrator and sets this up themselves. {card} them this link to \
                     the screen: [words]({path}). Tell them in a sentence what it brings, and do what you can \
                     without it."
                ),
            });
        }
        let Some(sandbox) = &self.sandbox else {
            return refused(
                "The code sandbox is not installed on this server.",
                "The code sandbox itself is not installed, and this feature needs it: ask for `code`.".into(),
            );
        };
        match sandbox.health().await {
            Ok(h) => feature.impossible(&h).and_then(|why| {
                refused(
                    "This server cannot offer it.",
                    format!("{why} Tell the person; an administrator can fix it on the server."),
                )
            }),
            Err(_) => refused(
                "The code sandbox does not answer.",
                "The code sandbox does not answer at the moment. Tell the person, and do what you can \
                 without it."
                    .into(),
            ),
        }
    }

    /// Waits for the software of a feature just turned on. Says where it stands at the end.
    async fn software(&self, ctx: &ToolCtx, sandbox: &SandboxClient, feature: Feature) -> Option<ImageState> {
        let until = tokio::time::Instant::now() + PATIENCE;
        loop {
            let state = sandbox.health().await.ok().and_then(|h| feature.software(&h));
            if state != Some(ImageState::Downloading) || tokio::time::Instant::now() >= until {
                return state;
            }
            tokio::select! {
                () = ctx.cancel.cancelled() => return state,
                () = tokio::time::sleep(LOOK_EVERY) => {}
            }
        }
    }
}

impl Tool for RequestFeature {
    fn def(&self) -> &ToolDef {
        if self.needed { &DEF } else { &FOUND }
    }

    fn refusal<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async move {
            let asked = self.look(ctx, args).await.ok()?;
            self.pointless(&asked, ctx.outside).await
        })
    }

    fn only_shows_a_card<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.look(ctx, args)
                .await
                .is_ok_and(|asked| Self::card(&asked, ctx.outside).is_some())
        })
    }

    /// Why, in the assistant's words, then what approving does.
    fn approval_words<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let asked = self.look(ctx, args).await.ok()?;
            let t = text::texts(&asked.locale);
            let note = if asked.admin {
                t.feature_note_admin
            } else {
                t.feature_note_member
            };
            let what = text::fill(note, &[("feature", asked.feature.name(&asked.locale))]);
            let reason = args["reason"].as_str()?.trim();
            Some(format!(
                "{}\n\n{what}",
                text::fill(t.assistant_reason, &[("reason", reason)])
            ))
        })
    }

    /// Interrupted after the answer: what it changed is in the database.
    fn reconcile(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<Option<ToolOutput>, ToolError>> {
        Box::pin(async move {
            let asked = self.look(&ctx, &args).await?;
            let done = |content: &str, summary: crate::said::Said| {
                Ok(Some(ToolOutput {
                    content: content.into(),
                    summary,
                    subject: None,
                }))
            };
            if asked.on {
                done("It is on. Go on with the request.", said!("Turned on."))
            } else if asked.waiting {
                done(
                    "Your administrators received the request; nobody has answered yet.",
                    said!("Asked the administrators."),
                )
            } else {
                Ok(None)
            }
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            // The approval may have waited: what was true then may not be any more.
            let asked = self.look(&ctx, &args).await?;
            if let Some(no) = self.pointless(&asked, ctx.outside).await {
                return Err(ToolError::Failed(no.told));
            }
            if let Some(part) = Self::card(&asked, ctx.outside) {
                let reason = args["reason"].as_str().unwrap_or_default();
                return propose::keep(&ctx, part, &Wanted::new(), reason).await;
            }
            let feature = asked.feature;
            let sandbox = match &self.sandbox {
                Some(s) if asked.admin && feature.in_sandbox() => s,
                _ => {
                    let reason = args["reason"].as_str().unwrap_or_default();
                    requests::ask(&ctx.db, ctx.scope, feature, reason).await?;
                    return Ok(ToolOutput {
                        content: "Your administrators received the request. The feature stays off until one \
                                  of them accepts; the person is notified of the answer and can then ask \
                                  you again. Do what you can without it, and say what waits."
                            .into(),
                        summary: said!("Asked the administrators."),
                        subject: None,
                    });
                }
            };
            let on = requests::turn_on(&ctx.db, ctx.scope, feature, self.initial, sandbox)
                .await
                .map_err(|e| match e.kind {
                    ErrorKind::Forbidden => ToolError::Invalid(e.message),
                    _ => e.into(),
                })?;
            let state = self.software(&ctx, sandbox, feature).await;
            let mut content = String::new();
            let (before, after) = (asked.here.features.off_tools(), on.off_tools());
            let new: Vec<&str> = before.into_iter().filter(|t| !after.contains(t)).collect();
            if !new.is_empty() {
                // Read back from the transcript: these tools are offered from the next turn on.
                content = format!("{FOUND_PREFIX}{}.\n", new.join(", "));
            }
            let summary = match state {
                None | Some(ImageState::Ready) => {
                    content.push_str("It is on, for everyone on this instance. Go on with the request.");
                    said!("Turned on.")
                }
                Some(ImageState::NoRoom) => {
                    content.push_str(
                        "It is on, but its software was not downloaded: the server's disk is nearly full. \
                         Tell the person to free some space; it is tried again every hour.",
                    );
                    said!("Turned on, but the server's disk is nearly full.")
                }
                Some(ImageState::Failed | ImageState::Absent) => {
                    content.push_str(
                        "It is on, but its software could not be downloaded. Tell the person: \
                         Administration, Instance says why, and it is tried again every hour.",
                    );
                    said!("Turned on, but its software could not be downloaded.")
                }
                Some(ImageState::Downloading) => {
                    content.push_str(
                        "It is on, and its software is still being downloaded to the server: tell the \
                         person it will work in a few minutes.",
                    );
                    said!("Turned on; its software is being downloaded.")
                }
            };
            Ok(ToolOutput {
                content,
                summary,
                subject: (feature == Feature::Workshop)
                    .then(|| Subject::new("workshop", "home"))
                    .flatten(),
            })
        })
    }
}
