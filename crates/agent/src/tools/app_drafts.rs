//! Writing apps for the person (PL-007, ADR-0032). The agent drafts an app (`app_draft_write`),
//! builds and tests it in the sandbox (`app_draft_build`), and offers to install it for the person
//! alone (`app_draft_install`) or to submit it to the registry this instance serves
//! (`app_draft_submit`). Installing and submitting are critical: the person approves each one,
//! whatever their policies say, and sees the permissions or the notes in the approval.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_apps::drafts::{self, BuildReport, Draft};
use bragnan_apps::publish::CheckStatus;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::app_build::{self, Builder};

pub const GUIDE: &str = "app_authoring_guide";
pub const WRITE: &str = "app_draft_write";
pub const READ: &str = "app_draft_read";
pub const BUILD: &str = "app_draft_build";
pub const INSTALL: &str = "app_draft_install";
pub const SUBMIT: &str = "app_draft_submit";

const OVERVIEW: &str = include_str!("app_guide.md");
const RUST: &str = include_str!("app_guide_rust.md");
const PYTHON: &str = include_str!("../../../../docs/apps/python.md");
const PYTHON_SCRIPT: &str = include_str!("../../../../examples/apps/expenses/app.py");
const PYTHON_MANIFEST: &str = include_str!("../../../../examples/apps/expenses/manifest.json");
const MANIFEST: &str = include_str!("../../../../docs/apps/manifest.md");
const INTERFACE: &str = include_str!("../../../../docs/apps/interfaces.md");
const JAVASCRIPT: &str = include_str!("../../../../docs/apps/javascript.md");
const EXAMPLE_SCRIPT: &str = include_str!("../../../../examples/apps/shopping/app.js");
const EXAMPLE_MANIFEST: &str = include_str!("../../../../examples/apps/shopping/manifest.json");
const EXAMPLE_MIGRATION: &str = include_str!("../../../../examples/apps/shopping/migrations/0001_items.sql");
const RUST_CODE: &str = include_str!("../../../../examples/apps/habits/src/lib.rs");
const EXAMPLE_PAGE: &str = include_str!("../../../../examples/apps/habits/app/ui/index.html");

/// What the app tools need: the sandbox and runtime to build, where app data lives to install,
/// and whether this instance serves a registry to submit to.
#[derive(Clone)]
pub struct AppAuthoring {
    pub builder: Builder,
    pub data_dir: std::path::PathBuf,
    pub registry: bool,
}

pub fn all(access: AppAuthoring) -> Vec<Arc<dyn Tool>> {
    let a = Arc::new(access);
    let mut tools: Vec<Arc<dyn Tool>> = vec![
        Arc::new(Guide),
        Arc::new(Write),
        Arc::new(Read),
        Arc::new(Build(a.clone())),
        Arc::new(Install(a.clone())),
    ];
    if a.registry {
        tools.push(Arc::new(Submit(a)));
    }
    tools
}

fn draft_id(args: &Value) -> Result<Uuid, ToolError> {
    args.get("draft_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s.trim()).ok())
        .ok_or_else(|| ToolError::Invalid("draft_id must be the id of one of the person's app drafts".into()))
}

fn subject(d: &Draft) -> Option<Subject> {
    Some(Subject {
        kind: "app_draft".into(),
        id: d.id.to_string(),
    })
}

fn draft_line(d: &Draft) -> String {
    let what = match (&d.app_id, &d.version) {
        (Some(id), Some(v)) => format!("{id} {v}"),
        _ => "no valid manifest yet".into(),
    };
    format!("Draft {} (revision {}): {what}", d.id, d.revision)
}

fn not_found(e: bragnan_core::Error) -> ToolError {
    if e.kind == bragnan_core::ErrorKind::NotFound {
        ToolError::Invalid("There is no app draft with this id.".into())
    } else {
        e.into()
    }
}

struct Guide;

static GUIDE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: GUIDE,
    title: "Read the app writing guide",
    description: "How to write a Bragnan app (tools in JavaScript, an optional interface) when the person \
                  asks you to make, build or create an app: the workflow, the files, the JavaScript API, the \
                  manifest, interfaces and a complete example. Read `overview` before writing a draft; \
                  `python` or `rust` only when the person asks for an app in that language.",
    parameters: json!({
        "type": "object",
        "properties": {
            "topic": {
                "type": "string",
                "enum": ["overview", "javascript", "manifest", "interface", "example", "python", "rust"]
            }
        },
        "required": ["topic"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(5),
    internal: false,
    core: false,
});

impl Tool for Guide {
    fn def(&self) -> &ToolDef {
        &GUIDE_DEF
    }

    fn call(&self, _: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let topic = args["topic"].as_str().unwrap_or("overview");
            let content = match topic {
                "manifest" => MANIFEST.to_string(),
                "interface" => {
                    format!("{INTERFACE}\n\n## Example page (habits app)\n\n```html\n{EXAMPLE_PAGE}\n```\n")
                }
                "javascript" => JAVASCRIPT.to_string(),
                "python" => format!(
                    "{PYTHON}\n## Example: the expenses app\n\n### manifest.json\n\n```json\n{PYTHON_MANIFEST}\n```\n\n### app.py\n\n```python\n{PYTHON_SCRIPT}\n```\n"
                ),
                "example" => example(),
                "rust" => format!(
                    "{RUST}\n## Example: src/lib.rs of the habits app\n\nThree tools on the app's SQLite database, with tests.\n\n```rust\n{RUST_CODE}\n```\n"
                ),
                _ => OVERVIEW.to_string(),
            };
            Ok(ToolOutput {
                content,
                summary: format!("Read the app guide ({topic})"),
                subject: None,
            })
        })
    }
}

fn example() -> String {
    format!(
        "# Example: the shopping list app\n\nFour tools on the app's SQLite database, in JavaScript.\n\n\
         ## manifest.json\n\n```json\n{EXAMPLE_MANIFEST}\n```\n\n\
         ## migrations/0001_items.sql\n\n```sql\n{EXAMPLE_MIGRATION}\n```\n\n\
         ## app.js\n\n```js\n{EXAMPLE_SCRIPT}\n```\n"
    )
}

struct Write;

static WRITE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: WRITE,
    title: "Write an app draft",
    description: "Creates an app draft (without draft_id) or changes the files of one: each file given is \
                  written whole, each path in `remove` is deleted. Drafts are private to the person until \
                  they install or publish them. Read app_authoring_guide first.",
    parameters: json!({
        "type": "object",
        "properties": {
            "draft_id": { "type": "string", "description": "The draft to change; absent to create one" },
            "files": {
                "type": "array",
                "maxItems": drafts::MAX_FILES,
                "items": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "e.g. manifest.json, app.js, tests.json, ui/index.html" },
                        "content": { "type": "string" }
                    },
                    "required": ["path", "content"],
                    "additionalProperties": false
                }
            },
            "remove": { "type": "array", "items": { "type": "string" }, "maxItems": drafts::MAX_FILES }
        },
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

impl Tool for Write {
    fn def(&self) -> &ToolDef {
        &WRITE_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = match args.get("draft_id") {
                Some(Value::String(s)) if !s.trim().is_empty() => Some(draft_id(&args)?),
                _ => None,
            };
            let mut changes: BTreeMap<String, Option<String>> = BTreeMap::new();
            for f in args["files"].as_array().into_iter().flatten() {
                let path = f["path"].as_str().unwrap_or_default().trim().to_string();
                changes.insert(path, Some(f["content"].as_str().unwrap_or_default().to_string()));
            }
            for p in args["remove"].as_array().into_iter().flatten() {
                changes.insert(p.as_str().unwrap_or_default().trim().to_string(), None);
            }
            let d = drafts::write(&ctx.db, ctx.scope, id, changes)
                .await
                .map_err(|e| {
                    if e.kind == bragnan_core::ErrorKind::Validation {
                        ToolError::Invalid(e.message)
                    } else {
                        not_found(e)
                    }
                })?;
            let manifest = match d.manifest() {
                Ok(_) => "The manifest is valid.".to_string(),
                Err(e) => format!("The manifest is not valid yet: {e}"),
            };
            let files: Vec<String> = d
                .files
                .iter()
                .map(|(p, c)| format!("- {p} ({} bytes)", c.len()))
                .collect();
            Ok(ToolOutput {
                content: format!(
                    "{}\n{manifest}\nFiles:\n{}\nBuild it with app_draft_build when it is ready.",
                    draft_line(&d),
                    files.join("\n")
                ),
                summary: if id.is_some() {
                    format!(
                        "Changed the app draft {}",
                        d.app_id.as_deref().unwrap_or("(untitled)")
                    )
                } else {
                    format!(
                        "Started an app draft {}",
                        d.app_id.as_deref().unwrap_or("(untitled)")
                    )
                },
                subject: subject(&d),
            })
        })
    }
}

struct Read;

static READ_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: READ,
    title: "Read app drafts",
    description: "Lists the person's app drafts (without draft_id), or shows one: its files (all, or the \
                  `paths` asked for) and its last build.",
    parameters: json!({
        "type": "object",
        "properties": {
            "draft_id": { "type": "string" },
            "paths": { "type": "array", "items": { "type": "string" }, "maxItems": 20 }
        },
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

impl Tool for Read {
    fn def(&self) -> &ToolDef {
        &READ_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            if args.get("draft_id").and_then(Value::as_str).is_none() {
                let list = drafts::list(&ctx.db, ctx.scope).await?;
                let lines: Vec<String> = list
                    .iter()
                    .map(|d| {
                        let state = match &d.build {
                            Some(b) if b.passed() => "built",
                            Some(_) => "build failed",
                            None => "not built",
                        };
                        format!("- {} — {state}", draft_line(d))
                    })
                    .collect();
                return Ok(ToolOutput {
                    content: if lines.is_empty() {
                        "The person has no app drafts.".into()
                    } else {
                        lines.join("\n")
                    },
                    summary: format!("Listed {} app draft(s)", list.len()),
                    subject: None,
                });
            }
            let d = drafts::get(&ctx.db, ctx.scope, draft_id(&args)?)
                .await
                .map_err(not_found)?;
            let wanted: Vec<&str> = args["paths"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let mut out = vec![draft_line(&d)];
            for (p, c) in &d.files {
                if wanted.is_empty() || wanted.contains(&p.as_str()) {
                    out.push(format!("\n=== {p} ===\n{c}"));
                }
            }
            if let Some(b) = &d.build {
                out.push(format!("\n=== last build ===\n{}", report_text(b)));
            }
            Ok(ToolOutput {
                content: out.join("\n"),
                summary: format!(
                    "Read the app draft {}",
                    d.app_id.as_deref().unwrap_or("(untitled)")
                ),
                subject: subject(&d),
            })
        })
    }
}

/// A build report as the model reads it.
fn report_text(b: &BuildReport) -> String {
    let mut out = vec![if b.passed() {
        format!("Revision {} built and its tests passed.", b.revision)
    } else {
        format!("Revision {} failed at the {} stage.", b.revision, b.stage)
    }];
    if let Some(t) = &b.tests {
        out.push(format!("Tests:\n{t}"));
    }
    if let Some(l) = b.log.as_deref().filter(|l| !l.is_empty()) {
        out.push(format!("Messages:\n{l}"));
    }
    if !b.screenshots.is_empty() {
        out.push(format!("Screenshots: {}", b.screenshots.join(", ")));
    }
    for c in &b.checks {
        let mark = match c.status {
            CheckStatus::Pass => "ok",
            CheckStatus::Warn => "warning",
            CheckStatus::Fail => "FAILED",
        };
        out.push(format!("Check {} [{mark}]: {}", c.code, c.detail));
    }
    for n in &b.notes {
        out.push(format!("Note: {n}"));
    }
    out.join("\n")
}

struct Build(Arc<AppAuthoring>);

static BUILD_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: BUILD,
    title: "Build and test an app draft",
    description: "Checks an app draft and runs its tests: a JavaScript app is loaded and its tests.json \
                  run in seconds; a Rust app is compiled to WebAssembly and tested in the sandbox. Takes \
                  screenshots of its interface from preview.json when the server can, packages it and \
                  runs the checks a registry would. Returns the errors, the test output and the checks: \
                  fix the draft and build again until it passes.",
    parameters: json!({
        "type": "object",
        "properties": { "draft_id": { "type": "string" } },
        "required": ["draft_id"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(u64::from(app_build::BUILD_TIMEOUT) + 240),
    internal: false,
    core: false,
});

impl Tool for Build {
    fn def(&self) -> &ToolDef {
        &BUILD_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = draft_id(&args)?;
            let report = app_build::build(&ctx.db, ctx.scope, &self.0.builder, id, &ctx.cancel)
                .await
                .map_err(not_found)?;
            let d = drafts::get(&ctx.db, ctx.scope, id).await?;
            let name = d.app_id.clone().unwrap_or_else(|| "(untitled)".into());
            Ok(ToolOutput {
                content: format!(
                    "{}\n{}{}",
                    draft_line(&d),
                    report_text(&report),
                    if report.passed() {
                        "\nYou may now offer to install it for the person (app_draft_install)."
                    } else {
                        ""
                    }
                ),
                summary: if report.passed() {
                    format!("Built and tested the app draft {name}")
                } else {
                    format!("The app draft {name} failed at the {} stage", report.stage)
                },
                subject: subject(&d),
            })
        })
    }
}

struct Install(Arc<AppAuthoring>);

static INSTALL_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: INSTALL,
    title: "Install an app draft",
    description: "Installs the last successful build of an app draft for the person alone, as a draft \
                  version, after they approve it. `permissions` must be the app's permission list as \
                  the build reported it (the person sees it in the approval). Offer it; never install \
                  without their agreement.",
    parameters: json!({
        "type": "object",
        "properties": {
            "draft_id": { "type": "string" },
            "permissions": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Everything the app may do, e.g. network:api.example.org, storage:5, tool:add_note:write"
            }
        },
        "required": ["draft_id", "permissions"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Critical,
    timeout: Duration::from_secs(60),
    internal: false,
    core: false,
});

impl Tool for Install {
    fn def(&self) -> &ToolDef {
        &INSTALL_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = draft_id(&args)?;
            let accepted: Vec<String> = args["permissions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            let d = drafts::get(&ctx.db, ctx.scope, id).await.map_err(not_found)?;
            let needed = d.manifest().map_err(ToolError::Invalid)?.permission_list();
            let mut a = accepted.clone();
            let mut n = needed.clone();
            a.sort();
            n.sort();
            if a != n {
                return Err(ToolError::Invalid(format!(
                    "The app's permissions are: [{}]. Ask again with exactly this list.",
                    needed.join(", ")
                )));
            }
            let done = drafts::install(
                &ctx.db,
                ctx.scope,
                &self.0.builder.runtime,
                &self.0.data_dir,
                id,
                &accepted,
            )
            .await
            .map_err(|e| match e.kind {
                bragnan_core::ErrorKind::Conflict | bragnan_core::ErrorKind::Validation => {
                    ToolError::Invalid(e.message)
                }
                _ => not_found(e),
            })?;
            Ok(ToolOutput {
                content: format!(
                    "Installed {} for the person (version of draft revision {}). Its tools are \
                     available from their next request; its page is under Apps.",
                    done.app_id, d.revision
                ),
                summary: format!("Installed the app draft {}", done.app_id),
                subject: Some(Subject {
                    kind: "app".into(),
                    id: done.app_id,
                }),
            })
        })
    }
}

struct Submit(Arc<AppAuthoring>);

static SUBMIT_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: SUBMIT,
    title: "Submit an app to the registry",
    description: "Submits the last successful build of an app draft to this instance's app registry, \
                  signed with the person's publisher key, for the administrators to review and publish. \
                  Only when the person explicitly asks to publish it; they approve each submission. \
                  Drafts that hold anything looking like a secret are refused.",
    parameters: json!({
        "type": "object",
        "properties": {
            "draft_id": { "type": "string" },
            "notes": { "type": "string", "maxLength": 4000, "description": "For the reviewers: what the app does and how to try it" }
        },
        "required": ["draft_id", "notes"],
        "additionalProperties": false
    }),
    effect: Effect::External,
    risk: Risk::Critical,
    timeout: Duration::from_secs(60),
    internal: false,
    core: false,
});

impl Tool for Submit {
    fn def(&self) -> &ToolDef {
        &SUBMIT_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = draft_id(&args)?;
            let notes = args["notes"].as_str().unwrap_or_default();
            let s = drafts::submit(
                &ctx.db,
                &ctx.envelope,
                ctx.scope,
                &self.0.builder.runtime,
                id,
                notes,
            )
            .await
            .map_err(|e| match e.kind {
                bragnan_core::ErrorKind::Conflict | bragnan_core::ErrorKind::Validation => {
                    ToolError::Invalid(e.message)
                }
                _ => not_found(e),
            })?;
            let outcome = if s.status == "pending" {
                "It waits for the administrators' review; the person is notified of their decision."
                    .to_string()
            } else {
                format!(
                    "The automatic checks refused it: {}",
                    s.reason.clone().unwrap_or_default()
                )
            };
            Ok(ToolOutput {
                content: format!("Submitted {} {}. {outcome}", s.app_id, s.version),
                summary: format!("Submitted {} {} to the registry", s.app_id, s.version),
                subject: Some(Subject {
                    kind: "app_submission".into(),
                    id: s.id.to_string(),
                }),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_fits_in_a_tool_result() {
        for text in [
            OVERVIEW.to_string(),
            JAVASCRIPT.to_string(),
            MANIFEST.to_string(),
            format!("{INTERFACE}{EXAMPLE_PAGE}"),
            example(),
            format!("{RUST}{RUST_CODE}"),
            format!("{PYTHON}{PYTHON_MANIFEST}{PYTHON_SCRIPT}"),
        ] {
            assert!(
                text.chars().count() < crate::executor::MAX_TOOL_OUTPUT_CHARS - 500,
                "{}",
                text.len()
            );
        }
    }

    #[test]
    fn installing_and_publishing_always_ask() {
        assert_eq!(INSTALL_DEF.risk, Risk::Critical);
        assert_eq!(SUBMIT_DEF.risk, Risk::Critical);
        assert_eq!(SUBMIT_DEF.effect, Effect::External);
    }
}
