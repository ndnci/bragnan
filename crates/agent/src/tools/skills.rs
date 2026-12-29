//! Skill tools (ADR-0019, ADR-0095): the agent reads a procedure with `use_skill`, keeps a new one
//! with `save_skill` and corrects one with `improve_skill`. Whether what it writes is used at once or
//! waits for the person depends on the instance, on them, and on where it comes from
//! ([`crate::learning`]). None of them changes what the agent is allowed to do.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::config::LearningRule;
use bragnan_core::error::Error;
use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::{Effect, Registry, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::learning::{self, ChangeKind, Improved, Origin};
use crate::skill_files;
use crate::skills::{self, Draft, Skill, Status};

pub const USE_SKILL: &str = "use_skill";
pub const SAVE_SKILL: &str = "save_skill";

pub const IMPROVE_SKILL: &str = "improve_skill";

/// The tools of a request, on an instance that does `mode` with what is learned.
pub fn all(mode: LearningRule) -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(UseSkill),
        Arc::new(SaveSkill { mode, from: None }),
        Arc::new(ImproveSkill { mode, from: None }),
    ]
}

fn only(tools: Vec<Arc<dyn Tool>>) -> Registry {
    let mut r = Registry::default();
    for t in tools {
        if let Err(e) = r.register(t) {
            tracing::error!(error = %e, "learning tool rejected");
        }
    }
    r
}

/// The only tools of a look back at a request: what they keep comes from that request. A lesson is
/// remembered only when no outside content may have written it.
pub fn learning(mode: LearningRule, from: Origin) -> Registry {
    let mut tools: Vec<Arc<dyn Tool>> = vec![
        Arc::new(UseSkill),
        Arc::new(SaveSkill {
            mode,
            from: Some(from),
        }),
        Arc::new(ImproveSkill {
            mode,
            from: Some(from),
        }),
    ];
    if !from.outside {
        tools.push(super::memory::remember());
    }
    only(tools)
}

/// The only tools of a look at two skills that resemble each other.
pub fn merging(mode: LearningRule, from: Origin) -> Registry {
    only(vec![
        Arc::new(UseSkill),
        Arc::new(ImproveSkill {
            mode,
            from: Some(from),
        }),
    ])
}

struct UseSkill;

static USE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: USE_SKILL,
    title: "Use a skill",
    description: "Reads one of the user's skills (procedures, listed by name in your context) \
                  before following it. A skill may list files: read one of its references with `file` \
                  (for example references/format.md); run one of its scripts with run_skill_script.",
    parameters: json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "The skill's name, e.g. weekly-review" },
            "file": { "type": "string", "maxLength": 100, "description": "A file of the skill to read, e.g. references/format.md" }
        },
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
            let Some(s) = found else {
                let near: Vec<String> = skills::search(&mut tx, &name)
                    .await?
                    .into_iter()
                    .map(|(n, d)| format!("{n} ({d})"))
                    .collect();
                return Err(ToolError::Invalid(format!(
                    "there is no active skill called {name}; {}",
                    if near.is_empty() {
                        "use a name from your context".to_owned()
                    } else {
                        format!("these come close: {}", near.join("; "))
                    }
                )));
            };
            if let Some(path) = args["file"].as_str() {
                let file = skill_files::get(&mut tx, s.id, path.trim()).await?;
                tx.commit().await.map_err(db_err)?;
                let Some(f) = file else {
                    return Err(ToolError::Invalid(format!(
                        "the skill {name} has no file {path}; read the skill to see its files"
                    )));
                };
                let note = if skill_files::kind(&f.path) == "script" {
                    " (a script: run it with run_skill_script, never by copying it into run_code)"
                } else {
                    ""
                };
                return Ok(ToolOutput {
                    content: format!("File {} of the skill {}{note}:\n\n{}", f.path, s.name, f.content),
                    summary: said!("Read {path} of the skill {name}.", path = f.path, name = s.name),
                    subject: None,
                });
            }
            let files = skill_files::index(&mut tx, s.id).await?;
            learning::used(&mut tx, ctx.scope, &s, ctx.run_id).await?;
            tx.commit().await.map_err(db_err)?;
            let files = if files.is_empty() {
                String::new()
            } else {
                let list: Vec<String> = files.iter().map(|(p, n)| format!("- {p} ({n} bytes)")).collect();
                format!(
                    "\n\nFiles of this skill (read one with use_skill and `file`; run a script with \
                     run_skill_script, the person approves each run):\n{}",
                    list.join("\n")
                )
            };
            let tools = if s.tools.is_empty() {
                String::new()
            } else {
                format!(
                    "\nTools it uses: {} (the user's permissions still apply).",
                    s.tools.join(", ")
                )
            };
            let whose = if learning::learned(&s) {
                "you wrote it from experience"
            } else {
                "approved by the user"
            };
            Ok(ToolOutput {
                content: format!(
                    "Skill {} ({whose}), version {}: {}{tools}\n\n{}{files}\n\nIf following it shows that \
                     a step is wrong or missing, correct it with {IMPROVE_SKILL} before you finish.",
                    s.name, s.version, s.description, s.instructions
                ),
                summary: said!("Used the skill {name}.", name = s.name),
                subject: Subject::new("skill", s.id),
            })
        })
    }
}

/// What the model wrote, as a draft. A secret is refused before anything is stored.
fn draft(args: &Value, name: String, before: Option<&Skill>) -> Result<Draft, ToolError> {
    let text = |k: &str| args[k].as_str().map(str::to_string);
    let tools = args["tools"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect());
    let draft = Draft {
        name,
        description: text("description")
            .or_else(|| before.map(|s| s.description.clone()))
            .unwrap_or_default(),
        instructions: text("instructions").unwrap_or_default(),
        tools: tools
            .or_else(|| before.map(|s| s.tools.clone()))
            .unwrap_or_default(),
    };
    if bragnan_core::redact::looks_like_secret(&draft.instructions) {
        return Err(ToolError::Invalid(
            "the instructions look like they contain a secret; skills never hold secrets".into(),
        ));
    }
    Ok(draft)
}

fn refused(e: Error, name: &str) -> ToolError {
    match e.fields.first() {
        Some(f) if f.code == "taken" => ToolError::Invalid(format!(
            "a skill called {name} already exists: improve it with {IMPROVE_SKILL}, or choose another name"
        )),
        Some(f) => ToolError::Invalid(format!("invalid skill ({}: {})", f.field, f.code)),
        None => ToolError::Failed(e.message),
    }
}

struct SaveSkill {
    mode: LearningRule,
    /// The request looked back at; none during a request, which it then comes from.
    from: Option<Origin>,
}

static SAVE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: SAVE_SKILL,
    title: "Keep a skill",
    description: "Keeps a reusable procedure: when the user asks you to remember how to do something step by \
                  step, or when you worked out how to do something that will come back. The result says whether \
                  it can be used now or waits for the user's review in Skills. Never put passwords, \
                  keys or other secrets in a skill.",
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

    fn minds_outside_content(&self) -> bool {
        true
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let name = args["name"].as_str().unwrap_or_default().to_string();
            let from = self.from.unwrap_or(Origin {
                run_id: Some(ctx.run_id),
                outside: ctx.outside,
            });
            let draft = draft(&args, name.clone(), None)?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let saved = skills::create(
                &mut tx,
                ctx.scope,
                draft,
                "agent",
                json!({ "run_id": from.run_id }),
            )
            .await
            .map_err(|e| refused(e, &name))?;
            let now = learning::at_once(learning::mode(&mut tx, self.mode).await?, from);
            if now {
                skills::activate(&mut tx, saved.id).await?;
            }
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: if now {
                    format!(
                        "Saved {}. It can be used from now on; the user sees it in Skills and can \
                         change it or turn it off.",
                        saved.name
                    )
                } else {
                    format!(
                        "Saved {} for the user's review. It can be used once they approve it in Skills.",
                        saved.name
                    )
                },
                summary: if now {
                    said!("Learned the skill {name}.", name = saved.name)
                } else {
                    said!(
                        "Proposed the skill {name} (waiting for review).",
                        name = saved.name
                    )
                },
                subject: Subject::new("skill", saved.id),
            })
        })
    }
}

struct ImproveSkill {
    mode: LearningRule,
    from: Option<Origin>,
}

static IMPROVE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: IMPROVE_SKILL,
    title: "Improve a skill",
    description: "Gives one of the user's skills a better text: a step that was wrong or missing, a faster \
                  way, or what the user asks to change in it. Read it first with use_skill, then send the whole \
                  new text, with what was right kept. The result says whether it is in place or waits for the \
                  user; every earlier text is kept. With `replaces`, the text also covers another skill, \
                  which would then be turned off. Never put passwords, keys or other secrets in a skill.",
    parameters: json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "The skill to improve, e.g. weekly-review" },
            "instructions": { "type": "string", "description": "All the steps, in Markdown, as they should be now" },
            "reason": { "type": "string", "maxLength": 300, "description": "What changes and why, in one sentence for the user" },
            "description": { "type": "string", "description": "When to use it, if that changes" },
            "tools": { "type": "array", "items": { "type": "string" }, "description": "Tools the steps use, if they change" },
            "replaces": { "type": "string", "description": "Another skill this text makes useless" }
        },
        "required": ["name", "instructions", "reason"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

impl Tool for ImproveSkill {
    fn def(&self) -> &ToolDef {
        &IMPROVE
    }

    fn minds_outside_content(&self) -> bool {
        true
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let name = args["name"].as_str().unwrap_or_default().trim().to_string();
            let reason = args["reason"].as_str().unwrap_or_default().trim().to_string();
            let from = self.from.unwrap_or(Origin {
                run_id: Some(ctx.run_id),
                outside: ctx.outside,
            });
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let all = skills::list(&mut tx).await?;
            let find = |name: &str| {
                all.iter()
                    .find(|s| s.name == name && s.status != Status::Disabled)
                    .ok_or_else(|| ToolError::Invalid(format!("there is no skill called {name} in use")))
            };
            let skill = find(&name)?;
            let draft = draft(&args, name.clone(), Some(skill))?
                .checked()
                .map_err(|e| refused(e, &name))?;
            if (&draft.description, &draft.instructions, &draft.tools)
                == (&skill.description, &skill.instructions, &skill.tools)
            {
                return Err(ToolError::Invalid("this is the text it already has".into()));
            }
            let other = args["replaces"]
                .as_str()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(find)
                .transpose()?;
            if other.is_some_and(|o| o.id == skill.id) {
                return Err(ToolError::Invalid("a skill cannot replace itself".into()));
            }
            let applied = if let Some(other) = other {
                // Turning off another skill is the person's decision, always.
                learning::propose(
                    &mut tx,
                    ctx.scope,
                    ChangeKind::Merge,
                    skill,
                    Some(other.id),
                    Some(&draft),
                    Some(&reason),
                    from.run_id,
                )
                .await?;
                None
            } else {
                let mode = learning::mode(&mut tx, self.mode).await?;
                match learning::improve(&mut tx, ctx.scope, mode, from, skill, draft, &reason).await? {
                    Improved::Applied(s) => Some(s),
                    Improved::Proposed => None,
                }
            };
            tx.commit().await.map_err(db_err)?;
            Ok(match applied {
                Some(s) if s.status == Status::Active => ToolOutput {
                    content: format!("{name} now has this text (version {}).", s.version),
                    summary: said!("Improved the skill {name}.", name = name),
                    subject: Subject::new("skill", s.id),
                },
                Some(s) => ToolOutput {
                    content: format!("{name} has this text; it still waits for the user's review."),
                    summary: said!("Improved the skill {name} (waiting for review).", name = name),
                    subject: Subject::new("skill", s.id),
                },
                None => ToolOutput {
                    content: format!(
                        "Proposed to the user, who decides in Skills. {name} stays as it is until then."
                    ),
                    summary: said!("Proposed a change to the skill {name}.", name = name),
                    subject: Subject::new("skill", skill.id),
                },
            })
        })
    }
}
