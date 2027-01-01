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
use crate::tools::{Effect, Plain, Registry, Risk, Subject, Tool, ToolCtx, ToolDef, mcp::is_mcp_tool};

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

    let who = Outside {
        db,
        envelope,
        embedder,
        registry,
        scope,
    };
    if let Some(why) = who.held_back(&def, &args).await? {
        return Ok(CallResult::refused(why));
    }
    let run = runs::start_mcp(db, scope).await?;
    let done = who
        .carry_out(run.id, "mcp", tool.as_ref(), &def, args, Plain::default())
        .await?;
    let finished = if done.record.is_error {
        Outcome::Failed {
            code: "tool_failed".into(),
            message: done.summary,
        }
    } else {
        Outcome::Succeeded
    };
    runs::finish(db, scope, run.id, finished).await?;
    Ok(CallResult {
        text: done.record.content,
        is_error: done.record.is_error,
        run_id: Some(run.id),
    })
}

/// Who calls a tool from outside a conversation: another app, or the program of an automation (ADR-0290).
pub(crate) struct Outside<'a> {
    pub db: &'a Db,
    pub envelope: &'a Envelope,
    pub embedder: Option<SharedEmbedder>,
    pub registry: &'a Registry,
    pub scope: Scope,
}

/// How a call ended, kept with its step.
pub(crate) struct Done {
    pub summary: String,
    /// What it made or changed.
    pub subject: Option<Subject>,
    pub record: ToolResultRecord,
}

impl Outside<'_> {
    /// Why a check that people wrote stops this call, if one does: what it asks cannot be asked from here either (ADR-0212).
    pub async fn held_back(&self, def: &ToolDef, args: &Value) -> Result<Option<String>, Error> {
        let Some(runtime) = self.registry.own_checks().filter(|_| !def.internal) else {
            return Ok(None);
        };
        let action = own_checks::Action { def, args, run: None };
        Ok(
            match own_checks::before(self.db, self.scope, runtime, &action).await? {
                Verdict::Pass => None,
                Verdict::Refuse(why) => Some(format!("Not allowed: {why}")),
                Verdict::Ask(why) | Verdict::Failed(why) => Some(format!(
                    "“{}” needs the person's approval, which cannot be given from here: a check that they or their \
                 administrator wrote asks for it ({why}).",
                    def.title
                )),
            },
        )
    }

    /// Calls a tool that may run, as a step of `run_id`.
    pub async fn carry_out(
        &self,
        run_id: uuid::Uuid,
        call_id: &str,
        tool: &dyn Tool,
        def: &ToolDef,
        args: Value,
        plain: Plain,
    ) -> Result<Done, Error> {
        let (db, scope) = (self.db, self.scope);
        let checked = self
            .registry
            .own_checks()
            .filter(|_| !def.internal)
            .map(|runtime| (runtime, args.clone()));
        let changed = async |content: String| match &checked {
            Some((runtime, args)) => {
                let action = own_checks::Action { def, args, run: None };
                own_checks::after(db, scope, runtime, &action, content).await
            }
            None => Ok(content),
        };
        let step = steps::tool_step(db, scope, run_id, call_id, def.title, def.name).await?;
        let ctx = ToolCtx {
            db: db.clone(),
            scope,
            run_id,
            step_id: step.id,
            idempotency_key: format!("{run_id}:{call_id}"),
            cancel: CancellationToken::new(),
            embedder: self.embedder.clone(),
            envelope: self.envelope.clone(),
            // What another app writes is outside content, and so is what a program read somewhere.
            outside: true,
            plain,
        };
        let outcome = tokio::time::timeout(def.timeout, tool.call_among(ctx, args, self.registry)).await;
        let failed = |content: String, subject| ToolResultRecord {
            content,
            is_error: true,
            subject,
            blocked: None,
            trap: None,
        };
        let mut subject = None;
        let (status, summary, record): (StepStatus, String, ToolResultRecord) = match outcome {
            Ok(Ok(out)) => {
                subject = out.subject;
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
                failed(changed(e.told()).await?, e.into_subject()),
            ),
            Err(_) if def.effect == Effect::Read => (
                StepStatus::Failed,
                "Timed out.".into(),
                failed("The action timed out.".into(), None),
            ),
            Err(_) => (
                StepStatus::Uncertain,
                "Timed out: whether this action took effect is unknown.".into(),
                failed(
                    "The action timed out; whether it took effect is uncertain. Do not repeat it.".into(),
                    None,
                ),
            ),
        };
        steps::finish_tool(db, scope, run_id, step.id, status, &summary, &record).await?;
        Ok(Done {
            summary,
            subject,
            record,
        })
    }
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
