//! Script automations (ADR-0066): the assistant writes a small program for a recurring request,
//! tries it in the code sandbox, and the person approves it once, with the sites it may reach and
//! what the assistant may do without asking when the program wakes it.
//!
//! - `create_automation_script`: a new automation whose program (version 1) waits for approval.
//! - `update_automation_script`: a new version, which waits for approval; the approved one keeps
//!   running until then.
//! - `test_automation_script`: one run of a version in the sandbox, reaching only its sites. What
//!   the program reads on the internet comes back as outside content.
//!
//! Writing a program changes nothing that runs, so it does not ask; nothing is approved by a tool. When
//! the person said that the next versions of an automation need no answer (ADR-0187), one that goes no
//! further than what they approved runs once its test passed.
//! What runs without the person cannot write programs: neither an automation nor a task left to the assistant.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_automations::script::{self as scripts, Draft, Permission, Version};
use bragnan_automations::{self as automations, Action, CatchUp, Concurrency, Definition, Trigger};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_providers::BoxFuture;
use bragnan_sandbox::client::SandboxClient;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::automations::asked_by_the_person;
use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::feature_requests::Feature;
use crate::missing::{Missing, What};

pub const CREATE: &str = "create_automation_script";
pub const UPDATE: &str = "update_automation_script";
pub const TEST: &str = "test_automation_script";

pub fn all(client: SandboxClient) -> Vec<Arc<dyn Tool>> {
    let internet = client.internet();
    vec![
        Arc::new(CreateScript),
        Arc::new(UpdateScript),
        Arc::new(TestScript { client, internet }),
    ]
}

/// How a program talks to Bragnan: shown to the model with the tools that write one.
pub(crate) const CONTRACT: &str = "The program (Python 3 or Node.js, standard library only) runs without you, in a fresh \
     sandbox, at most 60 seconds, reaching only the listed sites (HTTPS through a proxy already set in \
     the environment: Python urllib and Node.js fetch use it). It reads in/state.json (what the last run \
     kept, {} the first time) and in/input.json ({trigger, scheduled_for, data}), and writes \
     out/result.json: {\"state\": {...} (kept for the next run, at most 16 KiB), \"end\": \"nothing\" | \
     \"notify\" | \"wake\", \"title\": \"...\", \"message\": \"...\", \"data\": {...}}. \"notify\" sends the \
     title and message to the person; \"wake\" gives you wake_prompt with the data, for what a program \
     cannot do alone (judge, use memory, fill a form), at most max_wakes_per_day times a day. Without \
     out/result.json nothing happens and the state is kept. Print what helps to follow a run.";

fn draft_props() -> Value {
    json!({
        "language": { "type": "string", "enum": ["python", "node"] },
        "code": { "type": "string", "minLength": 1, "maxLength": scripts::MAX_CODE },
        "sites": {
            "type": "array", "maxItems": scripts::MAX_SITES,
            "items": { "type": "string", "maxLength": 253 },
            "description": "Exact host names the program reaches, e.g. www.shop.example. No wildcard."
        },
        "summary": { "type": "string", "minLength": 1, "maxLength": 1000,
                     "description": "What the program does, in plain words, for the person to approve." },
        "wake_prompt": { "type": "string", "maxLength": 4000,
                         "description": "What you are asked when the program ends with wake." },
        "max_wakes_per_day": { "type": "integer", "minimum": 0, "maximum": scripts::MAX_WAKES_PER_DAY },
        "permissions": {
            "type": "array", "maxItems": scripts::MAX_PERMISSIONS,
            "description": "What you may do without asking in the runs the program wakes, so many times a \
                            day, on its sites only (e.g. browser_act for job applications). Payments always \
                            follow the person's purchase rules.",
            "items": {
                "type": "object",
                "properties": {
                    "tool": { "type": "string", "enum": scripts::GRANTABLE },
                    "per_day": { "type": "integer", "minimum": 1, "maximum": scripts::MAX_PER_DAY },
                    "label": { "type": "string", "minLength": 1, "maxLength": 120 }
                },
                "required": ["tool", "per_day", "label"],
                "additionalProperties": false
            }
        }
    })
}

static CREATE_DEF: LazyLock<ToolDef> = LazyLock::new(|| {
    let mut props = draft_props();
    let more = json!({
        "name": { "type": "string", "minLength": 1, "maxLength": 120 },
        "goal": { "type": "string", "maxLength": 1000 },
        "trigger": { "type": "string", "enum": ["schedule", "once", "manual"] },
        "schedule_kind": { "type": "string", "enum": ["cron", "rrule"] },
        "schedule": { "type": "string", "maxLength": 500, "description": "At most every 5 minutes." },
        "timezone": { "type": "string", "maxLength": 64 },
        "run_at": { "type": "string", "maxLength": 40 },
        "monthly_budget_micros": { "type": "integer", "minimum": 0,
            "description": "Spending cap for the runs the program wakes, in millionths of the user's currency" },
        "alert": { "type": "boolean",
            "description": "True when the program watches a condition and tells the person (a product back in \
                            stock, a price under a limit): it is listed with their alerts. Its messages get \
                            a subject of their own in the inbox either way." }
    });
    if let (Some(p), Some(m)) = (props.as_object_mut(), more.as_object()) {
        p.extend(m.clone());
    }
    ToolDef {
        name: CREATE,
        title: "Write an automation program",
        description: Box::leak(
            format!(
                "Sets up a recurring task as a small program that runs on its own, for requests such as \
                 watching a stock, a price or new job offers. Prefer it to create_automation whenever a \
                 program can check something by itself. The person approves the program before it ever \
                 runs: tell them so, and test it first with test_automation_script. {CONTRACT}"
            )
            .into_boxed_str(),
        ),
        parameters: json!({
            "type": "object",
            "properties": props,
            "required": ["name", "trigger", "language", "code", "summary"],
            "additionalProperties": false
        }),
        effect: Effect::Write,
        risk: Risk::Low,
        timeout: Duration::from_secs(15),
        internal: false,
        core: false,
    }
});

static UPDATE_DEF: LazyLock<ToolDef> = LazyLock::new(|| {
    let mut props = draft_props();
    if let Some(p) = props.as_object_mut() {
        p.insert(
            "automation_id".into(),
            json!({ "type": "string", "format": "uuid" }),
        );
    }
    ToolDef {
        name: UPDATE,
        title: "Change an automation program",
        description: Box::leak(
            format!(
                "Writes a new version of a script automation's program (fields left out stay as in the \
                 newest version). The new version waits for the person's approval; the approved one keeps \
                 running until then. {CONTRACT}"
            )
            .into_boxed_str(),
        ),
        parameters: json!({
            "type": "object",
            "properties": props,
            "required": ["automation_id", "summary"],
            "additionalProperties": false
        }),
        effect: Effect::Write,
        risk: Risk::Low,
        timeout: Duration::from_secs(15),
        internal: false,
        core: false,
    }
});

static TEST_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: TEST,
    title: "Test an automation program",
    description: "Runs a version of a script automation's program once in the sandbox (the newest by \
                  default), reaching only its sites, and returns what it printed and its result. Nothing \
                  is notified, nobody is woken and the state is not kept: pass state to try a later run.",
    parameters: json!({
        "type": "object",
        "properties": {
            "automation_id": { "type": "string", "format": "uuid" },
            "version": { "type": "integer", "minimum": 1 },
            "state": { "type": "object" },
            "data": { "type": "object", "description": "What in/input.json carries as data." }
        },
        "required": ["automation_id"],
        "additionalProperties": false
    }),
    effect: Effect::External,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(u64::from(scripts::TIMEOUT_SECS) + 120),
    internal: false,
    core: false,
});

fn tool_error(e: Error) -> ToolError {
    if e.kind == ErrorKind::Validation && !e.fields.is_empty() {
        let fields: Vec<String> = e
            .fields
            .iter()
            .map(|f| format!("{}: {}", f.field, f.code))
            .collect();
        ToolError::Invalid(format!("invalid program ({})", fields.join(", ")))
    } else {
        e.into()
    }
}

/// Tells the person a version waits for them (ADR-0066), in their language.
pub(crate) async fn notify_pending(tx: &mut Tx, scope: Scope, name: &str, v: &Version) -> Result<(), Error> {
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(scope.user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let t = bragnan_notify::text::texts(&locale);
    bragnan_notify::notify(
        tx,
        bragnan_notify::New {
            user_id: scope.user_id,
            kind: "automation.approval",
            title: bragnan_notify::text::fill(t.script_title, &[("name", name)]),
            body: Some(t.script_body.into()),
            subject: json!({ "kind": "automation", "id": v.automation_id }),
            priority: bragnan_notify::Priority::High,
            group_key: Some(format!("automation:{}", v.automation_id)),
            dedup_key: Some(format!("automation.approval:{}", v.id)),
        },
    )
    .await?;
    Ok(())
}

fn waiting(name: &str, v: &Version) -> String {
    let sites = if v.sites.is_empty() {
        "no site".to_owned()
    } else {
        v.sites.join(", ")
    };
    format!(
        "Version {} of “{name}” waits for the person's approval (sites: {sites}). Nothing runs before: \
         tell them to read it and approve it on the card shown with your answer, or in Automations. Test \
         it with {TEST} if you have not.",
        v.version
    )
}

/// The person said that the next versions need no answer: this one runs once its test passes.
fn only_to_test(name: &str, v: &Version) -> String {
    format!(
        "Version {} of “{name}” does not wait for the person: they let the next versions of this automation run \
         without asking, and this one goes no further than what they approved. It runs as soon as its test \
         passes: call {TEST} now, then tell them what changed. If the test fails, write another version.",
        v.version
    )
}

fn draft_of(args: &Value, base: Option<&Version>) -> Result<Draft, ToolError> {
    let text = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
    let permissions: Option<Vec<Permission>> = match args.get("permissions") {
        Some(p) => Some(
            serde_json::from_value(p.clone()).map_err(|e| ToolError::Invalid(format!("permissions: {e}")))?,
        ),
        None => None,
    };
    let sites: Option<Vec<String>> = args
        .get("sites")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect());
    let missing = || ToolError::Invalid("language and code are required".into());
    Ok(Draft {
        language: text("language")
            .or_else(|| base.map(|b| b.language.clone()))
            .ok_or_else(missing)?,
        code: text("code")
            .or_else(|| base.map(|b| b.code.clone()))
            .ok_or_else(missing)?,
        sites: sites
            .or_else(|| base.map(|b| b.sites.clone()))
            .unwrap_or_default(),
        summary: text("summary").unwrap_or_default(),
        wake_prompt: text("wake_prompt").or_else(|| base.and_then(|b| b.wake_prompt.clone())),
        max_wakes_per_day: args
            .get("max_wakes_per_day")
            .and_then(Value::as_i64)
            .map(|n| n.clamp(-1, 100) as i16)
            .or_else(|| base.map(|b| b.max_wakes_per_day)),
        permissions: permissions
            .or_else(|| base.and_then(|b| serde_json::from_value(b.permissions.clone()).ok()))
            .unwrap_or_default(),
    })
}

// ── create_automation_script ────────────────────────────────────────────────

struct CreateScript;

fn definition(args: &Value) -> Result<Definition, ToolError> {
    let text = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
    let trigger = match args.get("trigger").and_then(Value::as_str) {
        Some("schedule") => Trigger::Schedule,
        Some("once") => Trigger::Once,
        Some("manual") => Trigger::Manual,
        _ => {
            return Err(ToolError::Invalid(
                "trigger must be schedule, once or manual".into(),
            ));
        }
    };
    Ok(Definition {
        name: text("name").unwrap_or_default(),
        description: None,
        goal: text("goal"),
        // The agent never chooses where the automation lives or how it retries.
        workspace_id: None,
        trigger,
        schedule_kind: text("schedule_kind"),
        schedule: text("schedule"),
        timezone: text("timezone"),
        starts_at: None,
        ends_at: None,
        run_at: text("run_at"),
        event_kind: None,
        event_filter: None,
        action: Action::Script,
        action_config: json!({}),
        concurrency: Concurrency::Skip,
        catch_up: CatchUp::Latest,
        max_attempts: None,
        monthly_budget_micros: args.get("monthly_budget_micros").and_then(Value::as_i64),
    })
}

impl Tool for CreateScript {
    fn def(&self) -> &ToolDef {
        &CREATE_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let d = definition(&args)?;
            let draft = draft_of(&args, None)?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            asked_by_the_person(&mut tx, ctx.run_id).await?;
            let now = OffsetDateTime::now_utc();
            let alert = args.get("alert").and_then(Value::as_bool).unwrap_or(false);
            let (a, v) = scripts::create(&mut tx, &d, &draft, now, alert)
                .await
                .map_err(tool_error)?;
            notify_pending(&mut tx, ctx.scope, &a.name, &v).await?;
            crate::advice::automated(&mut tx, ctx.run_id).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!("Created automation [{}]. {}", a.id, waiting(&a.name, &v)),
                summary: format!("Wrote the program of “{}”; it waits for your approval.", a.name),
                subject: Subject::new("automation", a.id),
            })
        })
    }
}

// ── update_automation_script ────────────────────────────────────────────────

struct UpdateScript;

fn automation_id(args: &Value) -> Result<Uuid, ToolError> {
    args.get("automation_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| ToolError::Invalid("automation_id must be an automation's id".into()))
}

impl Tool for UpdateScript {
    fn def(&self) -> &ToolDef {
        &UPDATE_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = automation_id(&args)?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            asked_by_the_person(&mut tx, ctx.run_id).await?;
            let a = automations::get(&mut tx, id).await.map_err(tool_error)?;
            let base = scripts::version(&mut tx, id, None).await.ok();
            let draft = draft_of(&args, base.as_ref())?;
            let v = scripts::propose(&mut tx, id, &draft, None)
                .await
                .map_err(tool_error)?;
            let alone = scripts::needs_only_its_test(&mut tx, &v).await?;
            if !alone {
                notify_pending(&mut tx, ctx.scope, &a.name, &v).await?;
            }
            tx.commit().await.map_err(db_err)?;
            let (content, then) = if alone {
                (only_to_test(&a.name, &v), "it runs once its test passes")
            } else {
                (waiting(&a.name, &v), "it waits for your approval")
            };
            Ok(ToolOutput {
                content,
                summary: format!("Wrote version {} of “{}”; {then}.", v.version, a.name),
                subject: Subject::new("automation", a.id),
            })
        })
    }
}

// ── test_automation_script ──────────────────────────────────────────────────

struct TestScript {
    client: SandboxClient,
    /// Internet access until an administrator chooses (ADR-0045).
    internet: bool,
}

impl TestScript {
    /// The sites a run may reach now, or why it cannot reach them.
    async fn sites(&self, ctx: &ToolCtx, v: &Version) -> Result<Vec<String>, ToolError> {
        if v.sites.is_empty() {
            return Ok(Vec::new());
        }
        let initial = crate::sandbox_features::Features {
            internet: self.internet,
            ..Default::default()
        };
        let features = crate::sandbox_features::read(&ctx.db, ctx.scope, initial).await?;
        if !features.internet {
            return Err(ToolError::Missing(Missing::new(
                What::Feature(Feature::Internet),
                "This program reaches websites, and programs have no internet access on this instance.",
            )));
        }
        let instance = crate::sandbox_features::read_sites(&ctx.db, ctx.scope).await?;
        Ok(scripts::allowed_sites(&v.sites, instance.as_deref()))
    }

    /// The person let the next versions of this automation run without asking (ADR-0187), and this one goes
    /// no further than the one that runs: its test does nothing that its next run would not do.
    async fn allowed_for_good(&self, ctx: &ToolCtx, args: &Value) -> bool {
        let Ok(id) = automation_id(args) else {
            return false;
        };
        let number = args.get("version").and_then(Value::as_i64).map(|n| n as i32);
        let Ok(mut tx) = ctx.db.scoped(ctx.scope).await else {
            return false;
        };
        let Ok(v) = scripts::version(&mut tx, id, number).await else {
            return false;
        };
        matches!(v.status.as_str(), "pending" | "approved")
            && scripts::needs_only_its_test(&mut tx, &v).await.unwrap_or(false)
    }
}

impl Tool for TestScript {
    fn def(&self) -> &ToolDef {
        &TEST_DEF
    }

    /// The program reads web pages.
    fn outside_content(&self) -> bool {
        true
    }

    fn standing_approval<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, bool> {
        Box::pin(self.allowed_for_good(ctx, args))
    }

    /// Also once the request has read what the last runs found, which every repair does.
    fn stays_on_site<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, bool> {
        Box::pin(self.allowed_for_good(ctx, args))
    }

    fn approval_note<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let id = automation_id(args).ok()?;
            let number = args.get("version").and_then(Value::as_i64).map(|n| n as i32);
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let v = scripts::version(&mut tx, id, number).await.ok()?;
            Some(if v.sites.is_empty() {
                format!("version {}, without internet access", v.version)
            } else {
                format!("version {}, reaching {}", v.version, v.sites.join(", "))
            })
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = automation_id(&args)?;
            let number = args.get("version").and_then(Value::as_i64).map(|n| n as i32);
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let v = scripts::version(&mut tx, id, number).await.map_err(tool_error)?;
            tx.commit().await.map_err(db_err)?;
            let sites = self.sites(&ctx, &v).await?;
            let state = args.get("state").cloned().unwrap_or_else(|| json!({}));
            let input = json!({
                "trigger": "test",
                "scheduled_for": OffsetDateTime::now_utc()
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_default(),
                "data": args.get("data"),
            });
            let req = scripts::request(&v.language, &v.code, &sites, &state, &input);
            let result = tokio::select! {
                r = self.client.run(&req) => r,
                () = ctx.cancel.cancelled() => return Err(ToolError::Failed("Cancelled.".into())),
            };
            let r = match result {
                Ok(r) => r,
                Err(e) if e.kind == ErrorKind::Validation => return Err(ToolError::Invalid(e.message)),
                Err(e) => return Err(e.into()),
            };
            let reading = scripts::read(&r);
            let (ok, ending, verdict) = match &reading {
                Ok(x) => (
                    true,
                    Some(x.end.as_str()),
                    format!(
                        "Result: end {}{}{}{}.",
                        x.end.as_str(),
                        x.title
                            .as_deref()
                            .map(|t| format!(", title “{t}”"))
                            .unwrap_or_default(),
                        x.message
                            .as_deref()
                            .map(|m| format!(", message “{m}”"))
                            .unwrap_or_default(),
                        x.state
                            .as_ref()
                            .map(|s| format!(", state {s}"))
                            .unwrap_or_default(),
                    ),
                ),
                Err(code) => (false, None, format!("The run failed: {code}.")),
            };
            let test = json!({
                "ok": ok,
                "ending": ending,
                "log": scripts::log_of(&r),
                "at": OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339).unwrap_or_default(),
            });
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            scripts::record_test(&mut tx, v.id, &test).await?;
            let now = OffsetDateTime::now_utc();
            let runs = scripts::run_once_tested(&mut tx, ctx.scope, id, v.id, now)
                .await?
                .is_some();
            tx.commit().await.map_err(db_err)?;
            let then = if runs {
                format!(
                    "\nVersion {} runs from now on, without asking the person: they allowed it. Tell them what \
                     changed.",
                    v.version
                )
            } else {
                String::new()
            };
            Ok(ToolOutput {
                content: format!("{}\n{verdict}{then}", super::code::describe(&r)),
                summary: if runs {
                    format!(
                        "Tested version {} of the program: it works, and runs from now on.",
                        v.version
                    )
                } else if ok {
                    format!("Tested version {} of the program: it works.", v.version)
                } else {
                    format!("Tested version {} of the program: it failed.", v.version)
                },
                subject: Subject::new("automation", id),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn schemas_and_arguments() {
        let ok = json!({
            "name": "PS5 stock", "trigger": "schedule", "schedule_kind": "cron", "schedule": "*/15 * * * *",
            "language": "python", "code": "print(1)", "sites": ["www.shop.example"],
            "summary": "Checks the PS5 page."
        });
        assert!(super::super::validate(&CREATE_DEF, &ok).is_ok());
        let d = definition(&ok).unwrap();
        assert_eq!((d.action, d.workspace_id), (Action::Script, None));
        let mut bad = ok.clone();
        bad["permissions"] = json!([{ "tool": "mail_send", "per_day": 3, "label": "x" }]);
        assert!(
            super::super::validate(&CREATE_DEF, &bad).is_err(),
            "only grantable tools"
        );
        let mut webhook = ok.clone();
        webhook["trigger"] = json!("webhook");
        assert!(definition(&webhook).is_err());
        // A new version keeps what it does not change.
        let base = Version {
            id: Uuid::nil(),
            automation_id: Uuid::nil(),
            version: 1,
            language: "node".into(),
            code: "x".into(),
            sites: vec!["a.example".into()],
            summary: "s".into(),
            wake_prompt: None,
            max_wakes_per_day: 0,
            permissions: json!([]),
            status: "approved".into(),
            test: None,
            reason: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            decided_at: None,
        };
        let d = draft_of(
            &json!({ "summary": "Now also b", "sites": ["b.example"] }),
            Some(&base),
        )
        .unwrap();
        assert_eq!((d.language.as_str(), d.code.as_str()), ("node", "x"));
        assert_eq!(d.sites, ["b.example"]);
        assert!(super::super::validate(&TEST_DEF, &json!({ "automation_id": Uuid::nil() })).is_ok());
    }
}
