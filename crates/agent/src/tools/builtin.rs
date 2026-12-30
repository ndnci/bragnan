//! Built-in tools. Modules (memory, tasks, files, connectors...) register their own tools next to
//! these. `update_plan` and `delegate` are internal: the loop executes them itself.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_db::{db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::events;
use crate::protocol::EventType;

pub const UPDATE_PLAN: &str = "update_plan";
pub const DELEGATE: &str = "delegate";
pub const FIND_TOOLS: &str = "find_tools";
pub const MAX_PLAN_STEPS: usize = 20;

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(CurrentTime),
        Arc::new(SearchConversations),
        Arc::new(UpdatePlan),
        Arc::new(Delegate),
        Arc::new(FindTools),
    ]
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

// ── get_current_time ─────────────────────────────────────────────────────────

struct CurrentTime;

static CURRENT_TIME: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: "get_current_time",
    title: "Check the time",
    description: "Current date and time. Without a time zone, uses the user's own time zone. \
                  Use IANA names such as Europe/Paris or America/New_York.",
    parameters: json!({
        "type": "object",
        "properties": { "timezone": { "type": "string", "maxLength": 64 } },
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(5),
    internal: false,
    core: true,
});

impl Tool for CurrentTime {
    fn def(&self) -> &ToolDef {
        &CURRENT_TIME
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let tz = match str_arg(&args, "timezone").filter(|s| !s.trim().is_empty()) {
                Some(tz) => tz.trim().to_string(),
                None => {
                    let mut tx = ctx.db.scoped(ctx.scope).await?;
                    let tz: String = sqlx::query_scalar("SELECT timezone FROM users WHERE id = $1")
                        .bind(ctx.scope.user_id)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(db_err)?;
                    tx.commit().await.map_err(db_err)?;
                    tz
                }
            };
            let zoned = jiff::Timestamp::now()
                .in_tz(&tz)
                .map_err(|_| ToolError::Invalid(format!("unknown time zone: {tz}")))?;
            let text = zoned.strftime("%A %Y-%m-%d %H:%M:%S (UTC%:z)").to_string();
            Ok(ToolOutput {
                content: format!("{text} in {tz}"),
                summary: said!("Checked the time in {tz}.", tz = tz),
                subject: None,
            })
        })
    }
}

// ── search_conversations ─────────────────────────────────────────────────────

struct SearchConversations;

static SEARCH_CONVERSATIONS: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: "search_conversations",
    title: "Search past conversations",
    description: "Searches the user's past conversations with you, by words and by meaning. Returns the \
                  messages that match best, with their date.",
    parameters: json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "minLength": 2, "maxLength": 200 },
            "limit": { "type": "integer", "minimum": 1, "maximum": 20 }
        },
        "required": ["query"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

/// Escapes LIKE wildcards so the query is matched literally.
pub(crate) fn like_pattern(q: &str) -> String {
    let escaped = q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{escaped}%")
}

impl Tool for SearchConversations {
    fn def(&self) -> &ToolDef {
        &SEARCH_CONVERSATIONS
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let query = str_arg(&args, "query").unwrap_or_default().trim().to_string();
            let limit = args.get("limit").and_then(Value::as_i64).unwrap_or(8);
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let rows = bragnan_memory::search::messages(
                &mut tx,
                ctx.embedder.as_deref(),
                &query,
                Some(ctx.run_id),
                limit,
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
            if rows.is_empty() {
                return Ok(ToolOutput {
                    content: format!("No past message is about “{query}”."),
                    summary: said!("Searched past conversations: nothing found."),
                    subject: None,
                });
            }
            let lines: Vec<String> = rows
                .iter()
                .map(|m| {
                    let who = if m.role == "agent" { "you" } else { "user" };
                    let excerpt: String = m.excerpt.chars().take(500).collect();
                    format!("- {} ({who}): {excerpt}", m.created_at.date())
                })
                .collect();
            Ok(ToolOutput {
                content: lines.join("\n"),
                summary: said!("Searched past conversations: {n} match(es).", n = rows.len()),
                subject: None,
            })
        })
    }
}

// ── update_plan (internal) ───────────────────────────────────────────────────

/// What a step may be about: the icons the app has for them (`apps/web/src/lib/runSteps.ts`).
const PLAN_ICONS: &[&str] = &[
    "search",
    "read",
    "write",
    "think",
    "compare",
    "calculate",
    "calendar",
    "task",
    "mail",
    "message",
    "file",
    "web",
    "code",
    "person",
    "place",
    "money",
    "image",
    "data",
    "app",
    "check",
];

struct UpdatePlan;

static UPDATE_PLAN_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: UPDATE_PLAN,
    title: "Update the plan",
    description: "For tasks needing several steps, write or update a short plan the user follows on \
                  screen: first, before acting. Do not use it for simple questions. Always send every \
                  step, in order; mark them in_progress and done as you go, add or change some when \
                  the work changes. Leave out reading the request and answering it: they are shown \
                  already.",
    parameters: json!({
        "type": "object",
        "properties": {
            "steps": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_PLAN_STEPS,
                "items": {
                    "type": "object",
                    "properties": {
                        "title": {
                            "type": "string", "minLength": 1, "maxLength": 200,
                            "description": "Two to four words, in the user's language."
                        },
                        "about": {
                            "type": "string", "maxLength": 200,
                            "description": "What it is for, in under ten words, in the user's language."
                        },
                        "icon": {
                            "type": "string", "maxLength": 40,
                            "description": format!("What it is about: {}.", PLAN_ICONS.join(", "))
                        },
                        "status": { "type": "string", "enum": ["pending", "in_progress", "done"] }
                    },
                    "required": ["title", "status"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["steps"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(5),
    internal: true,
    core: true,
});

impl Tool for UpdatePlan {
    fn def(&self) -> &ToolDef {
        &UPDATE_PLAN_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut steps = args.get("steps").cloned().unwrap_or_else(|| json!([]));
            // An icon it made up is dropped: a plan does not fail for its looks.
            for step in steps.as_array_mut().into_iter().flatten() {
                let known = step["icon"].as_str().is_some_and(|i| PLAN_ICONS.contains(&i));
                if let Some(step) = step.as_object_mut().filter(|_| !known) {
                    step.remove("icon");
                }
            }
            let n = steps.as_array().map_or(0, Vec::len);
            let done = steps
                .as_array()
                .map_or(0, |a| a.iter().filter(|s| s["status"] == "done").count());
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            sqlx::query("UPDATE runs SET plan = $2 WHERE id = $1")
                .bind(ctx.run_id)
                .bind(&steps)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            events::append(
                &mut tx,
                ctx.scope.tenant_id,
                ctx.run_id,
                Some(ctx.step_id),
                EventType::PlanUpdated,
                json!({ "steps": steps }),
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: "Plan saved.".into(),
                summary: said!("Plan updated: {done}/{n} step(s) done.", done = done, n = n),
                subject: None,
            })
        })
    }
}

// ── delegate (internal, executed by the loop) ────────────────────────────────

struct Delegate;

static DELEGATE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: DELEGATE,
    title: "Delegate a sub-task",
    description: "Hands a self-contained sub-task to a helper agent that works with the same \
                  permissions (never more) and returns its result. Use it only for independent parts \
                  of a larger task. The helper cannot ask the user for approval. Set kind to \"code\" \
                  when the sub-task is writing, running or fixing code (programs, apps, automation \
                  scripts): the helper then works on the stronger models when they are available.",
    parameters: json!({
        "type": "object",
        "properties": {
            "task": { "type": "string", "minLength": 3, "maxLength": 4000 },
            "title": {
                "type": "string",
                "maxLength": 80,
                "description": "What this helper is for, in 2 to 6 words and in the user's language: they watch \
                                their helpers work."
            },
            "tools": {
                "type": "array",
                "items": { "type": "string", "maxLength": 64 },
                "maxItems": 20,
                "description": "Tool names the helper may use (a subset of yours). Empty: none."
            },
            "kind": {
                "type": "string",
                "enum": ["general", "code"],
                "default": "general",
                "description": "\"code\" for a sub-task that writes, runs or fixes code; otherwise \"general\"."
            }
        },
        "required": ["task"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(600),
    internal: true,
    core: true,
});

impl Tool for Delegate {
    fn def(&self) -> &ToolDef {
        &DELEGATE_DEF
    }

    fn call(&self, _ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async {
            Err(ToolError::Failed(
                "delegation is executed by the agent loop".into(),
            ))
        })
    }
}

// ── find_tools (internal, executed by the loop) ──────────────────────────────

struct FindTools;

static FIND_TOOLS_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: FIND_TOOLS,
    title: "Look for a tool",
    description: "Only some of your tools are listed. When none of them fits, describe what you need \
                  to do (in English works best) and the matching tools become available for the rest \
                  of this task. It never grants permissions: the usual approvals still apply.",
    parameters: json!({
        "type": "object",
        "properties": { "need": { "type": "string", "minLength": 3, "maxLength": 300 } },
        "required": ["need"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(30),
    internal: true,
    // Offered only when some tools are left out (see crate::toolset).
    core: false,
});

impl Tool for FindTools {
    fn def(&self) -> &ToolDef {
        &FIND_TOOLS_DEF
    }

    fn call(&self, _ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async {
            Err(ToolError::Failed(
                "tool discovery is executed by the agent loop".into(),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_patterns_are_literal() {
        assert_eq!(like_pattern("50%_off\\"), "%50\\%\\_off\\\\%");
    }
}
