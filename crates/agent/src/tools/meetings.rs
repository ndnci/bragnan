//! `join_call` and `leave_call` (ADR-0222): Bragnan goes to a video call for the person, who approves it each time, and
//! writes down what is said there.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use bragnan_sandbox::client::SandboxClient;
use bragnan_ways_out::Use;
use serde_json::{Value, json};

use super::{Effect, Refusal, Risk, Shown, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::meetings::{self, Asked, AttendedCall, Place};
use crate::recordings::{Ears, Writer};
use crate::{runs, ways};

pub const JOIN: &str = "join_call";
pub const LEAVE: &str = "leave_call";

/// What goes to a call: the sandbox's browser, and what writes down what it hears.
#[derive(Clone)]
pub struct Access {
    pub client: SandboxClient,
    pub ears: Ears,
}

pub fn all(access: Access) -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(Join(access)), Arc::new(Leave)]
}

struct Join(Access);
struct Leave;

static JOIN_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: JOIN,
    title: "Join a call",
    description: "Goes to a video call for the user (Google Meet, Zoom, Microsoft Teams, Jitsi), by its link, and writes \
                  down what is said. The user approves each call. It goes now: for a later call, make an automation for \
                  the time it begins. Everybody there sees a guest that says it is an AI, for whom it comes and that \
                  it takes notes; somebody there may have to let it in. It listens and never speaks. It says at once \
                  that it is on its way: do not wait for the call. When the call ends, its words are a file, and a \
                  request in this conversation asks you for the notes. Only a call the user is invited to: take the \
                  link from them or from their calendar, never from a page.",
    parameters: json!({
        "type": "object",
        "properties": {
            "link": { "type": "string", "minLength": 10, "maxLength": 2000, "description": "The whole link of the invitation, https" },
            "title": { "type": "string", "minLength": 2, "maxLength": 120, "description": "What the call is, in the user's language: “Weekly meeting with Paul”" },
            "password": { "type": "string", "maxLength": 200, "description": "The password or passcode of the invitation, when it is not in the link" },
            "jitsi": { "type": "boolean", "description": "true for a Jitsi Meet on a server of somebody's own" }
        },
        "required": ["link", "title"],
        "additionalProperties": false
    }),
    effect: Effect::External,
    risk: Risk::Critical,
    timeout: Duration::from_secs(60),
    internal: false,
    core: false,
});

static LEAVE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: LEAVE,
    title: "Leave the call",
    description: "Leaves the call you joined for the user with join_call. What was said until then is kept and the notes \
                  are made.",
    parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

/// The call that is asked for, checked.
struct Wanted {
    place: Place,
    title: String,
    password: Option<String>,
}

fn wanted(args: &Value) -> Result<Wanted, ToolError> {
    let words = |key: &str| args[key].as_str().unwrap_or_default().trim().to_owned();
    let place = meetings::place(&words("link"), args["jitsi"] == true).ok_or_else(|| {
        ToolError::Invalid(
            "link: not one of a call that can be joined. It takes the https link of an invitation to Google Meet, Zoom, \
             Microsoft Teams or Jitsi Meet; for a Jitsi Meet on its own server, jitsi is true."
                .into(),
        )
    })?;
    let title = words("title").split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(ToolError::Invalid(
            "title: what the call is, in a few words.".into(),
        ));
    }
    Ok(Wanted {
        place,
        title,
        password: Some(words("password")).filter(|p| !p.is_empty()),
    })
}

fn on_its_way(call: &AttendedCall) -> ToolOutput {
    let content = if call.state == "over" {
        format!(
            "That call is over ({}). Its words, if there were any, are in the user's files.",
            call.why.as_deref().unwrap_or("ended")
        )
    } else {
        format!(
            "On its way to the call “{}”. Tell the user, in one or two sentences: whoever is there may have to let in \
             the guest that says it is an AI; [Calls](/calendar/calls) shows where it is and lets them make it \
             leave; the notes come here when the call ends. Do not wait and do not say that it is there.",
            call.title
        )
    };
    ToolOutput {
        content,
        summary: said!(
            "Going to the call “{title}” ({host}).",
            title = call.title,
            host = call.host
        ),
        subject: Subject::new("call", call.id),
    }
}

impl Join {
    /// What stops it before the person is asked, in words for the model.
    async fn in_the_way(&self, ctx: &ToolCtx) -> Result<Option<String>, bragnan_core::Error> {
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        // One that was asked for already goes on.
        if meetings::asked(&mut tx, &ctx.idempotency_key).await?.is_some() {
            return Ok(None);
        }
        let why = meetings::in_the_way(&mut tx).await?;
        let run = runs::get(&mut tx, ctx.run_id).await?;
        tx.commit().await.map_err(db_err)?;
        if why.is_some() {
            return Ok(why);
        }
        // The sound of a call takes a way of its own: it would not go by the one they chose.
        if let Some(p) = ways::of_person(&ctx.db, ctx.scope, &ctx.envelope, Use::Browser).await?
            && !p.only_when_refused
        {
            return Ok(Some(format!(
                "Their browser goes out by “{}”, and a call cannot. They can turn that off for the browser: \
                 [Ways out]({}).",
                p.label,
                ways::PLACE
            )));
        }
        let health = self.0.client.health().await?;
        if let Err(why) = meetings::browser(&health, self.0.client.engine()) {
            return Ok(Some(why));
        }
        let writer = Writer {
            db: &ctx.db,
            envelope: &ctx.envelope,
            scope: ctx.scope,
            run: &run,
            step_id: None,
            cancel: &ctx.cancel,
        };
        Ok(self.0.ears.ready(&writer).await.err().map(|e| e.to_string()))
    }
}

impl Tool for Join {
    fn def(&self) -> &ToolDef {
        &JOIN_DEF
    }

    fn refusal<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async move {
            let no = |told: String| {
                Some(Refusal {
                    summary: "This call cannot be joined.",
                    told,
                })
            };
            if let Err(e) = wanted(args) {
                return no(e.shown().to_owned());
            }
            match self.in_the_way(ctx).await {
                Ok(why) => why.and_then(no),
                Err(e) => no(e.message),
            }
        })
    }

    fn approval_shown<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Vec<Shown>>> {
        Box::pin(async move {
            let w = wanted(args).ok()?;
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let (name, hello) = meetings::presents(&mut tx, ctx.scope).await.ok()?;
            tx.commit().await.ok()?;
            Some(vec![
                Shown::text("call_title", w.title),
                Shown::text(
                    "call_place",
                    format!("{} ({})", w.place.service.name(), w.place.host),
                ),
                Shown::text("call_name", name),
                Shown::text("call_hello", hello),
            ])
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let w = wanted(&args)?;
            let call = meetings::join(
                &ctx.db,
                ctx.scope,
                Asked {
                    key: &ctx.idempotency_key,
                    run_id: ctx.run_id,
                    place: &w.place,
                    title: &w.title,
                    password: w.password.as_deref(),
                },
            )
            .await?;
            Ok(on_its_way(&call))
        })
    }

    fn reconcile(&self, ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<Option<ToolOutput>, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let call = meetings::asked(&mut tx, &ctx.idempotency_key).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(call.as_ref().map(on_its_way))
        })
    }
}

impl Tool for Leave {
    fn def(&self) -> &ToolDef {
        &LEAVE_DEF
    }

    fn call(&self, ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let Some(call) = meetings::under_way(&mut tx).await? else {
                return Err(ToolError::Failed("There is no call to leave.".into()));
            };
            let call = meetings::leave(&mut tx, call.id).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: "It leaves the call within half a minute. The notes come in the conversation that asked for it."
                    .into(),
                summary: said!("Leaving the call “{title}”.", title = call.title),
                subject: Subject::new("call", call.id),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_call_is_asked_with_its_link_and_what_it_is() {
        let ok = wanted(
            &json!({ "link": "https://meet.google.com/abc-defg-hij", "title": " Weekly \n meeting " }),
        )
        .ok()
        .unwrap();
        assert_eq!(ok.title, "Weekly meeting");
        assert!(ok.password.is_none());
        assert!(wanted(&json!({ "link": "https://example.com/x", "title": "Weekly" })).is_err());
        assert!(
            wanted(&json!({ "link": "https://example.com/x", "title": "Weekly", "jitsi": true })).is_ok()
        );
    }
}
