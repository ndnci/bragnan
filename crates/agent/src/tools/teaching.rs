//! Teaching a small model one task (ADR-0114, level 2), from a conversation. The assistant only prepares
//! the examples: reading them, choosing the service and its limit, and sending them stay with the person,
//! on the screen.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::app_links;
use bragnan_core::error::ErrorKind;
use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Effect, Registry, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::teaching::{self, New, NewExample, Status, Teaching};

pub const TEACH: &str = "teach_model";
const SAVE: &str = "save_examples";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(Teach)]
}

/// The only tool of a request that writes examples.
pub fn writing(teaching: Uuid, count: i64) -> Registry {
    let mut r = Registry::default();
    if let Err(e) = r.register(Arc::new(Save { teaching, count })) {
        tracing::error!(error = %e, "teaching tool rejected");
    }
    r
}

fn refused(e: &bragnan_core::Error) -> ToolError {
    match e.kind {
        ErrorKind::NotFound => {
            ToolError::Invalid("There is no such model: `list` gives those there are.".into())
        }
        ErrorKind::Conflict => ToolError::Invalid(e.message.clone()),
        ErrorKind::Validation => {
            let why: Vec<String> = e
                .fields
                .iter()
                .map(|f| match (f.field.as_str(), f.code.as_str()) {
                    ("examples", _) => format!(
                        "examples: from {} to {}",
                        teaching::MIN_EXAMPLES,
                        teaching::MAX_EXAMPLES
                    ),
                    ("task", "too_long") => format!("task: at most {} characters", teaching::MAX_TASK),
                    (field, code) => format!("{field}: {code}"),
                })
                .collect();
            ToolError::Invalid(format!("Not possible. {}.", why.join("; ")))
        }
        _ => ToolError::Failed(e.message.clone()),
    }
}

/// Where it stands, as the model tells it.
fn described(t: &Teaching) -> String {
    let link = app_links::teaching(t.id);
    let state = match t.status {
        Status::Writing => format!(
            "Its examples are being written: {} of {}. The person gets a notification when they can be read.",
            t.examples, t.wanted
        ),
        Status::Review => format!(
            "{} examples wait for the person: they read them, correct them, then choose where to send them, on \
             its page ({link}). Only they can do it.",
            t.examples
        ),
        Status::Sending => "Its examples are at the training service, which checks them.".to_owned(),
        Status::Training => "It is being trained at the service.".to_owned(),
        Status::Ready => format!(
            "It is ready. Its name at the service: {}. Its page ({link}) says how to use it.",
            t.model.as_deref().unwrap_or("unknown")
        ),
        Status::Failed => format!(
            "It ended without a model (reason: {}). Its page ({link}) says what to do.",
            t.error.as_deref().unwrap_or("unknown")
        ),
        Status::Stopped => "It was stopped.".to_owned(),
    };
    format!("“{}” (teaching_id: {}). {state}", t.name, t.id)
}

static TEACH_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: TEACH,
    title: "Teach a small model a task",
    description: "Prepares a small model that does one precise task by itself, always the same way: answer in the \
                  person's tone, sort messages, turn notes into a fixed format. `prepare`: the person's model \
                  writes examples from `task`, which takes minutes; the person then reads them and sends them \
                  themselves to the training service, which may cost money: you cannot. `list` and `look`: where \
                  each one stands. For figures or categories in a table, use train_model. Often a skill is \
                  enough, and free: say so when it is.",
    parameters: json!({
        "type": "object",
        "properties": {
            "action": { "type": "string", "enum": ["prepare", "list", "look"] },
            "teaching_id": { "type": "string", "format": "uuid", "description": "look: which one." },
            "name": { "type": "string", "minLength": 1, "maxLength": 120, "description": "prepare: a short name, in the person's language." },
            "task": { "type": "string", "minLength": 1, "maxLength": teaching::MAX_TASK, "description": "prepare: what the model receives, what it must answer, the tone, the format, what it must refuse. In the language it will work in. No personal data." },
            "examples": { "type": "integer", "minimum": teaching::MIN_EXAMPLES, "maximum": teaching::MAX_EXAMPLES, "description": "prepare: how many to write; 50 by default." }
        },
        "required": ["action"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

struct Teach;

impl Tool for Teach {
    fn def(&self) -> &ToolDef {
        &TEACH_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let word = |k: &str| args[k].as_str().unwrap_or_default().to_owned();
            if args["action"] == "prepare" {
                let new = New {
                    name: word("name"),
                    task: word("task"),
                    examples: args["examples"].as_i64().and_then(|n| i32::try_from(n).ok()),
                };
                let t = teaching::start(&ctx.db, ctx.scope, &new)
                    .await
                    .map_err(|e| refused(&e))?;
                return Ok(ToolOutput {
                    content: format!("{} Do not wait for it.", described(&t)),
                    summary: said!("Started writing examples for “{name}”.", name = t.name),
                    subject: Subject::new("teaching", t.id),
                });
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            if args["action"] == "look" {
                let id = word("teaching_id")
                    .parse()
                    .map_err(|_| ToolError::Invalid("teaching_id is needed: `list` gives them.".into()))?;
                let t = teaching::get(&mut tx, id).await.map_err(|e| refused(&e))?;
                tx.commit().await.map_err(db_err)?;
                return Ok(ToolOutput {
                    content: described(&t),
                    summary: said!("Looked at “{name}”.", name = t.name),
                    subject: Subject::new("teaching", t.id),
                });
            }
            let all = teaching::list(&mut tx).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: if all.is_empty() {
                    "No small model was taught yet.".into()
                } else {
                    let lines: Vec<String> = all
                        .iter()
                        .take(50)
                        .map(|t| format!("- {}", described(t)))
                        .collect();
                    lines.join("\n")
                },
                summary: "Looked at the small models.".into(),
                subject: None,
            })
        })
    }
}

static SAVE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: SAVE,
    title: "Save examples",
    description: "Keeps the examples you wrote for the small model.",
    parameters: json!({
        "type": "object",
        "properties": {
            "examples": {
                "type": "array", "minItems": 1, "maxItems": 20,
                "items": {
                    "type": "object",
                    "properties": {
                        "question": { "type": "string", "minLength": 1, "maxLength": teaching::MAX_TEXT, "description": "What the small model receives." },
                        "answer": { "type": "string", "minLength": 1, "maxLength": teaching::MAX_TEXT, "description": "The ideal answer, exactly as it should be given." }
                    },
                    "required": ["question", "answer"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["examples"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(20),
    internal: true,
    core: true,
});

struct Save {
    teaching: Uuid,
    count: i64,
}

impl Tool for Save {
    fn def(&self) -> &ToolDef {
        &SAVE_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let pairs: Vec<NewExample> = serde_json::from_value(args["examples"].clone())
                .map_err(|e| ToolError::Invalid(format!("These are not valid: {e}.")))?;
            let wanted = usize::try_from(self.count).unwrap_or(usize::MAX);
            let given = pairs.len().min(wanted);
            let saved = teaching::writing::save(&ctx.db, ctx.scope, self.teaching, &pairs[..given])
                .await
                .map_err(|e| refused(&e))?;
            let new = match saved {
                Ok(new) => new,
                Err(why) => return Err(ToolError::Invalid(why.into())),
            };
            Ok(ToolOutput {
                content: if new == given {
                    format!("{new} saved.")
                } else {
                    format!("{new} saved; the others ask a question that exists already.")
                },
                summary: said!("Saved {new} examples.", new = new),
                subject: Subject::new("teaching", self.teaching),
            })
        })
    }
}
