//! Skill tools (ADR-0019): the agent reads an approved procedure with `use_skill`, and can propose
//! a new one with `save_skill`, which waits for the person's review before it can be used. Neither
//! changes what the agent is allowed to do.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::skills::{self, Draft};

pub const USE_SKILL: &str = "use_skill";
pub const SAVE_SKILL: &str = "save_skill";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(UseSkill), Arc::new(SaveSkill)]
}

struct UseSkill;

static USE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: USE_SKILL,
    title: "Use a skill",
    description: "Reads one of the user's skills (approved procedures, listed by name in your context) \
                  before following it.",
    parameters: json!({
        "type": "object",
        "properties": { "name": { "type": "string", "description": "The skill's name, e.g. weekly-review" } },
        "required": ["name"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: true,
});

impl Tool for UseSkill {
    fn def(&self) -> &ToolDef {
        &USE
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let name = args["name"].as_str().unwrap_or_default().trim().to_string();
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let found = skills::active_by_name(&mut tx, &name).await?;
            tx.commit().await.map_err(db_err)?;
            let Some(s) = found else {
                return Err(ToolError::Invalid(format!(
                    "there is no active skill called {name}; use a name from your context"
                )));
            };
            let tools = if s.tools.is_empty() {
                String::new()
            } else {
                format!(
                    "\nTools it uses: {} (the user's permissions still apply).",
                    s.tools.join(", ")
                )
            };
            Ok(ToolOutput {
                content: format!(
                    "Skill {} (approved by the user), version {}: {}{tools}\n\n{}",
                    s.name, s.version, s.description, s.instructions
                ),
                summary: format!("Used the skill {}.", s.name),
                subject: None,
            })
        })
    }
}

struct SaveSkill;

static SAVE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: SAVE_SKILL,
    title: "Propose a skill",
    description: "Proposes a reusable procedure when the user asks you to remember how to do something \
                  step by step. It waits for the user's review in Apps → Skills before it can be used. \
                  Never put passwords, keys or other secrets in a skill.",
    parameters: json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "lowercase-with-hyphens, e.g. weekly-review" },
            "description": { "type": "string", "description": "When to use it, in one sentence" },
            "instructions": { "type": "string", "description": "The steps, in Markdown" },
            "tools": { "type": "array", "items": { "type": "string" }, "description": "Tools the steps use" }
        },
        "required": ["name", "description", "instructions"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

impl Tool for SaveSkill {
    fn def(&self) -> &ToolDef {
        &SAVE
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let text = |k: &str| args[k].as_str().unwrap_or_default().to_string();
            let draft = Draft {
                name: text("name"),
                description: text("description"),
                instructions: text("instructions"),
                tools: args["tools"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                    .unwrap_or_default(),
            };
            if bragnan_core::redact::looks_like_secret(&draft.instructions) {
                return Err(ToolError::Invalid(
                    "the instructions look like they contain a secret; skills never hold secrets".into(),
                ));
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let saved = skills::create(
                &mut tx,
                ctx.scope,
                draft,
                "agent",
                json!({ "run_id": ctx.run_id }),
            )
            .await
            .map_err(|e| match e.fields.first() {
                Some(f) if f.code == "taken" => {
                    ToolError::Invalid(format!("a skill called {} already exists", text("name")))
                }
                Some(f) => ToolError::Invalid(format!("invalid skill ({}: {})", f.field, f.code)),
                None => ToolError::Failed(e.message),
            })?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!(
                    "Saved {} for the user's review. It can be used once they approve it in Apps → Skills.",
                    saved.name
                ),
                summary: format!("Proposed the skill {} (waiting for review).", saved.name),
                subject: None,
            })
        })
    }
}
