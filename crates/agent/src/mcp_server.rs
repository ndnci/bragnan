//! Bragnan as an MCP server (C-003, ADR-0023): other programs (an editor, another assistant) use
//! the person's tools with one of their API tokens.
//!
//! Only tools that would run without asking are offered: not internal, not from another MCP
//! server, never critical, allowed by the person's rules right now (a kill switch hides them
//! all), and only read-only ones for a read-only token. Each call is a run of its own (trigger
//! `mcp`) with one tool step, so it appears in Activity, counts against limited rules and is
//! cut off by the same timeouts. The call goes through the same schema validation and policy
//! decision as the agent's calls, at the time of the call.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err};
use bragnan_memory::embed::SharedEmbedder;
use bragnan_vault::Envelope;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::own_checks::{self, Verdict};
use crate::policy::{self, Decision};
use crate::protocol::StepStatus;
use crate::runs::{self, Outcome};
use crate::steps::{self, ToolResultRecord};
use crate::tools::{Effect, Registry, Risk, ToolCtx, ToolDef, mcp::is_mcp_tool};

/// What the caller's credentials allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Read-only tools only.
    Read,
    Full,
}

fn exposable(def: &ToolDef, access: Access) -> bool {
    !def.internal
        && !is_mcp_tool(def.name)
        // Another app has a model of its own, which nobody here knows (ADR-0217).
        && def.name != crate::tools::health_data::READ
        && def.risk != Risk::Critical
        && (access == Access::Full || def.effect == Effect::Read)
}

/// The tools this caller may use now.
pub async fn tools(
    db: &Db,
    scope: Scope,
    registry: &Registry,
    access: Access,
) -> Result<Vec<ToolDef>, Error> {
    let mut tx = db.scoped(scope).await?;
    let mut out = Vec::new();
    for def in registry.defs().filter(|d| exposable(d, access)) {
        if policy::decide(&mut tx, scope, def).await? == Decision::Allow {
            out.push(def.clone());
        }
    }
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// A finished call: what to give back, and whether it is an error the caller's model should see.
#[derive(Debug, Clone, PartialEq)]
pub struct CallResult {
    pub text: String,
    pub is_error: bool,
    pub run_id: Option<uuid::Uuid>,
}

impl CallResult {
    fn refused(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
            run_id: None,
        }
    }
}

/// Calls one tool. `Err` (not found) when this caller may not see the tool at all.
#[allow(clippy::too_many_arguments)]
pub async fn call(
    db: &Db,
    envelope: &Envelope,
    embedder: Option<SharedEmbedder>,
    registry: &Registry,
    scope: Scope,
    access: Access,
    name: &str,
    args: Value,
) -> Result<CallResult, Error> {
    let unknown = || Error::new(ErrorKind::NotFound, format!("Unknown tool: {name}"));
    let tool = registry.get(name).cloned().ok_or_else(unknown)?;
    if !exposable(tool.def(), access) {
        return Err(unknown());
    }
    // The policy decides on this call's risk: an upload asks, which cannot be done from here.
    let def = crate::tools::for_call(tool.as_ref(), &args);
    if let Err(m) = crate::tools::validate(&def, &args) {
        return Ok(CallResult::refused(m));
    }
    let decision = {
        let mut tx = db.scoped(scope).await?;
        let d = policy::decide(&mut tx, scope, &def).await?;
        tx.commit().await.map_err(db_err)?;
        d
    };
    match decision {
        Decision::Allow => {}
        Decision::Deny(reason) => return Ok(CallResult::refused(format!("Not allowed: {reason}"))),
        Decision::Ask => {
            return Ok(CallResult::refused(format!(
                "“{}” asks for the person's approval, which cannot be given from here. They can allow it in \
                 Bragnan → My Bragnan → Permissions.",
                def.title
            )));
        }
    }

    // The checks people wrote: what one of them asks cannot be asked from here either (ADR-0212).
    let checks = registry.own_checks().filter(|_| !def.internal);
    if let Some(runtime) = checks {
        let action = own_checks::Action {
            def: &def,
            args: &args,
            run: None,
        };
        match own_checks::before(db, scope, runtime, &action).await? {
            Verdict::Pass => {}
            Verdict::Refuse(why) => return Ok(CallResult::refused(format!("Not allowed: {why}"))),
            Verdict::Ask(why) | Verdict::Failed(why) => {
                return Ok(CallResult::refused(format!(
                    "“{}” needs the person's approval, which cannot be given from here: a check that they or \
                     their administrator wrote asks for it ({why}).",
                    def.title
                )));
            }
        }
    }
    let checked = checks.map(|runtime| (runtime, args.clone()));
    let changed = async |content: String| match &checked {
        Some((runtime, args)) => {
            let action = own_checks::Action {
                def: &def,
                args,
                run: None,
            };
            own_checks::after(db, scope, runtime, &action, content).await
        }
        None => Ok(content),
    };

    let run = runs::start_mcp(db, scope).await?;
    let call_id = "mcp";
    let step = steps::tool_step(db, scope, run.id, call_id, def.title, def.name).await?;
    let ctx = ToolCtx {
        db: db.clone(),
        scope,
        run_id: run.id,
        step_id: step.id,
        idempotency_key: format!("{}:{call_id}", run.id),
        cancel: CancellationToken::new(),
        embedder,
        envelope: envelope.clone(),
        // What another app writes is outside content.
        outside: true,
    };
    let outcome = tokio::time::timeout(def.timeout, tool.call(ctx, args)).await;
    let (status, summary, record): (StepStatus, String, ToolResultRecord) = match outcome {
        Ok(Ok(out)) => {
            let mut tx = db.scoped(scope).await?;
            policy::consume(&mut tx, def.name).await?;
            tx.commit().await.map_err(db_err)?;
            let text: String = changed(out.content)
                .await?
                .chars()
                .take(crate::executor::MAX_TOOL_OUTPUT_CHARS)
                .collect();
            (
                StepStatus::Succeeded,
                out.summary.to_string(),
                ToolResultRecord {
                    content: text,
                    is_error: false,
                    subject: None,
                    blocked: None,
                    trap: None,
                },
            )
        }
        Ok(Err(e)) => (
            StepStatus::Failed,
            e.shown().to_owned(),
            ToolResultRecord {
                content: changed(e.told()).await?,
                is_error: true,
                blocked: None,
                trap: None,
                subject: e.into_subject(),
            },
        ),
        Err(_) if def.effect == Effect::Read => (
            StepStatus::Failed,
            "Timed out.".into(),
            ToolResultRecord {
                content: "The action timed out.".into(),
                is_error: true,
                subject: None,
                blocked: None,
                trap: None,
            },
        ),
        Err(_) => (
            StepStatus::Uncertain,
            "Timed out: whether this action took effect is unknown.".into(),
            ToolResultRecord {
                content: "The action timed out; whether it took effect is uncertain. Do not repeat it."
                    .into(),
                is_error: true,
                subject: None,
                blocked: None,
                trap: None,
            },
        ),
    };
    steps::finish_tool(db, scope, run.id, step.id, status, &summary, &record).await?;
    let finished = if record.is_error {
        Outcome::Failed {
            code: "tool_failed".into(),
            message: summary,
        }
    } else {
        Outcome::Succeeded
    };
    runs::finish(db, scope, run.id, finished).await?;
    Ok(CallResult {
        text: record.content,
        is_error: record.is_error,
        run_id: Some(run.id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn def(name: &'static str, effect: Effect, risk: Risk, internal: bool) -> ToolDef {
        ToolDef {
            name,
            description: "d",
            title: "t",
            parameters: serde_json::json!({"type": "object"}),
            effect,
            risk,
            timeout: Duration::from_secs(1),
            internal,
            core: false,
        }
    }

    #[test]
    fn what_is_offered() {
        assert!(exposable(
            &def("get_current_time", Effect::Read, Risk::Low, false),
            Access::Read
        ));
        assert!(!exposable(
            &def("create_task", Effect::Write, Risk::Low, false),
            Access::Read
        ));
        assert!(exposable(
            &def("create_task", Effect::Write, Risk::Low, false),
            Access::Full
        ));
        assert!(!exposable(
            &def("mail_send", Effect::External, Risk::Critical, false),
            Access::Full
        ));
        assert!(!exposable(
            &def("update_plan", Effect::Write, Risk::Low, true),
            Access::Full
        ));
        assert!(!exposable(
            &def("mcp_notes_search", Effect::Read, Risk::Low, false),
            Access::Full
        ));
    }
}
