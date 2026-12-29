//! Deep research (ADR-0098): the assistant turns it on for a request that needs it, with its reason,
//! and tells the person what it found on the way. Neither changes what it may do: only how long it
//! may work, within what the instance and the person allow.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::ids::new_id;
use bragnan_db::{db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::events;
use crate::protocol::EventType;
use crate::runs;

pub const RESEARCH_MODE: &str = "research_mode";
pub const SHARE_PROGRESS: &str = "share_progress";

/// Reports of one request: at most one a minute.
const REPORT_EVERY: Duration = Duration::from_secs(60);
const MAX_REPORT: usize = 1000;

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ResearchMode), Arc::new(ShareProgress)]
}

struct ResearchMode;

static RESEARCH_MODE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: RESEARCH_MODE,
    title: "Deep research",
    description: "Turns deep research on for this request when it needs much more work than usual: \
                  many sources to read and compare, a long investigation, a study. You then get far \
                  more steps, actions and time, and helpers that work side by side. Give the reason in \
                  the user's language: they see it. Do not turn it on for what a few searches answer. \
                  Turn it off when what is left is short.",
    parameters: json!({
        "type": "object",
        "properties": {
            "on": { "type": "boolean" },
            "reason": {
                "type": "string", "minLength": 3, "maxLength": 300,
                "description": "Why, in one sentence, in the user's language."
            }
        },
        "required": ["on", "reason"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: true,
    // Offered by the loop to the request itself, never to its helpers.
    core: false,
});

impl Tool for ResearchMode {
    fn def(&self) -> &ToolDef {
        &RESEARCH_MODE_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let on = args.get("on").and_then(Value::as_bool).unwrap_or(false);
            let reason: String = args
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .chars()
                .take(300)
                .collect();
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let run = runs::get(&mut tx, ctx.run_id).await?;
            let now = match (on, run.research.as_deref()) {
                (_, Some("never")) => {
                    return Err(ToolError::Failed(
                        "The user turned deep research off for this request: go on without it.".into(),
                    ));
                }
                (true, Some(_)) => {
                    return Ok(said(
                        "Deep research is already on.",
                        said!("Deep research already on."),
                    ));
                }
                (false, None) => {
                    return Ok(said(
                        "Deep research is already off.",
                        said!("Deep research already off."),
                    ));
                }
                (false, Some("person")) => {
                    return Err(ToolError::Failed(
                        "The user turned deep research on for this request: keep it on.".into(),
                    ));
                }
                (true, None) => Some("agent"),
                (false, _) => None,
            };
            sqlx::query("UPDATE runs SET research = $2, research_reason = $3 WHERE id = $1")
                .bind(ctx.run_id)
                .bind(now)
                .bind(now.map(|_| reason.as_str()))
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            let run = runs::get(&mut tx, ctx.run_id).await?;
            events::append(
                &mut tx,
                ctx.scope.tenant_id,
                ctx.run_id,
                Some(ctx.step_id),
                EventType::RunLimits,
                runs::limits_payload(&run, "agent"),
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
            Ok(if on {
                said(
                    "Deep research is on: you have more steps, actions and time from the next step on.",
                    said!("Deep research on: {reason}", reason = reason),
                )
            } else {
                said(
                    "Deep research is off: the usual limits apply again.",
                    said!("Deep research off: {reason}", reason = reason),
                )
            })
        })
    }
}

fn said(content: &str, summary: crate::said::Said) -> ToolOutput {
    ToolOutput {
        content: content.into(),
        summary,
        subject: None,
    }
}

struct ShareProgress;

static SHARE_PROGRESS_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: SHARE_PROGRESS,
    title: "Share progress",
    description: "Tells the user, while you go on working, what a long request has found so far: a \
                  milestone reached, a first result, a direction taken. Two to four sentences in the \
                  user's language, only what is new since the last time. They see it in the app and \
                  in the chat app they wrote from.",
    parameters: json!({
        "type": "object",
        "properties": {
            "text": { "type": "string", "minLength": 3, "maxLength": MAX_REPORT }
        },
        "required": ["text"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: true,
    core: false,
});

impl Tool for ShareProgress {
    fn def(&self) -> &ToolDef {
        &SHARE_PROGRESS_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let text: String = args
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .chars()
                .take(MAX_REPORT)
                .collect();
            if text.chars().count() < 3 {
                return Err(ToolError::Invalid("Say what was found.".into()));
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let recent: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM run_reports WHERE run_id = $1
                                 AND created_at > now() - make_interval(secs => $2))",
            )
            .bind(ctx.run_id)
            .bind(REPORT_EVERY.as_secs_f64())
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
            if recent {
                return Err(ToolError::Failed(
                    "A progress report was shared less than a minute ago: go on working, and share \
                     only what is new later."
                        .into(),
                ));
            }
            sqlx::query(
                "INSERT INTO run_reports (id, run_id, tenant_id, user_id, content) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(new_id())
            .bind(ctx.run_id)
            .bind(ctx.scope.tenant_id)
            .bind(ctx.scope.user_id)
            .bind(&text)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            events::append(
                &mut tx,
                ctx.scope.tenant_id,
                ctx.run_id,
                Some(ctx.step_id),
                EventType::RunReport,
                json!({ "text": text }),
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
            let summary: String = text.chars().take(200).collect();
            Ok(said("Shared with the user. Go on.", summary.into()))
        })
    }
}
