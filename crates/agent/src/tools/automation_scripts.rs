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

use bragnan_automations::script::{self as scripts, Draft, Permission, Place, Version};
use bragnan_automations::tested::{self, Tested};
use bragnan_automations::uses::{self, Use};
use bragnan_automations::{self as automations, Action, CatchUp, Concurrency, Definition, Trigger};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_providers::BoxFuture;
use bragnan_sandbox::asking::Answers;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::{RunRequest, RunResult};
use bragnan_ways_out::Tunnels;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::automations::asked_by_the_person;
use super::{Effect, Registry, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::feature_requests::Feature;
use crate::missing::{Missing, What};
use crate::program_uses::{self, Desk, Did};
use crate::tested_code;
use crate::workshops::{self, Bench};

pub const CREATE: &str = "create_automation_script";
pub const UPDATE: &str = "update_automation_script";
pub const TEST: &str = "test_automation_script";

pub fn all(client: SandboxClient, tunnels: Option<Tunnels>) -> Vec<Arc<dyn Tool>> {
    let (internet, workshop) = (client.internet(), client.workshop());
    vec![
        Arc::new(CreateScript),
        Arc::new(UpdateScript),
        Arc::new(TestScript {
            client,
            tunnels,
            internet,
            workshop,
        }),
    ]
}

/// How a program talks to Bragnan: shown to the model with the tools that write one.
pub(crate) const CONTRACT: &str = "The program (Python 3 or Node.js) runs without you, reaching only the listed sites (HTTPS through a proxy already set in \
     the environment: Python urllib and Node.js fetch use it). It reads in/state.json (the state of the last \
     run as it was written, not inside another object; {} the first time) and in/input.json ({trigger, scheduled_for, data}), and writes \
     out/result.json: {\"state\": {...} (kept for the next run, at most 16 KiB), \"end\": \"nothing\" | \
     \"notify\" | \"wake\", \"title\": \"...\", \"message\": \"...\", \"data\": {...}}. \"notify\" sends the \
     title and message to the person; \"wake\" gives you wake_prompt with the data, for what a program \
     cannot do alone (judge, use memory, fill a form), at most max_wakes_per_day times a day (what it \
     finds after that waits for the next day: leave room for what may really happen). Without \
     out/result.json nothing happens and the state is kept. Print what helps to follow a run. By default \
     (place sandbox) it is in a fresh sandbox, with the standard library only, for at most 60 seconds. With place \
     workshop it runs beside the person's workshop: the software installed there by workshop_install is on its path \
     and can be imported, but is read-only; the folder it starts in is its own and stays from one run to the next \
     (a database, a cache, files it downloads; 1 GiB); it may last up to minutes (30 at most). Choose it when a \
     program needs a package, files that stay or more than a minute, and install what it needs first. Nothing it \
     starts outlives it. The program can use Bragnan by itself, without waking you: the person's tables, tasks, files, \
     calendar and connected APIs (with their saved key, which it never sees). Declare each use in uses, and call it by \
     the name and with the arguments of your own tool, through the module beside the program: Python \
     `import bragnan; found = bragnan.use(\"find_rows\", table=\"Books\", limit=50)`, Node.js \
     `import bragnan from \"./bragnan.cjs\"; const found = bragnan.use(\"find_rows\", { table: \"Books\", limit: 50 });` \
     (it waits: no await). It gives data: find_rows {total, rows: [{id, cells: {column key: value}}]}, or with count_by or \
     measures {total, groups}; save_rows {created, updated, unchanged} (ids); list_tasks {tasks: [{id, title, notes, status, \
     priority, due, list}]}; find_files {files: [{id, name, type, size}]}; read_file {text, part, parts}; \
     calendar_list_events {events}; api_read and api_write {status, body, cut, retry_after}; the others {id, text}. What is \
     refused raises bragnan.Refused with the reason. No site has to be listed for an API used this way. Prefer this to \
     waking you for reading, sorting, writing or publishing something already written, and keep wake for judging and writing.";

/// How a program is laid out, for its tests to call it.
const CODE: &str = "Put the work in functions, and start it only when the program itself runs: in Python under \
     `if __name__ == \"__main__\":`; in Node.js, export the functions and write `if (process.argv[1] === import.meta.filename) await main();`.";

/// What `test_automation_script` does with tests.
const TESTS: &str = "The tests of the program, in its language: a second file beside it, kept with it. Given, only they run, with no site, \
     nothing of the person's and an empty state, and nobody is asked. You are told when they are wanted, and how to write them.";

/// What a version may declare to use.
fn uses_prop() -> Value {
    json!({
        "type": "array", "maxItems": uses::MOST_USES,
        "description": "Each thing in Bragnan the program uses by itself, which the person approves with it. Nothing else works.",
        "items": {
            "type": "object",
            "properties": {
                "tool": { "type": "string", "enum": uses::KNOWN.map(|k| k.tool) },
                "on": { "type": "string", "maxLength": 200,
                        "description": "find_rows and save_rows: the table. api_read and api_write: the connected API. Its name or id." },
                "operation": { "type": "string", "maxLength": 310,
                               "description": "api_write: the one operation, as POST /posts or PATCH /pages/{id}. Never DELETE." },
                "per_day": { "type": "integer", "minimum": 1, "maximum": uses::MOST_A_DAY,
                             "description": "api_write and calendar_create_event: how many times a day at most." }
            },
            "required": ["tool"],
            "additionalProperties": false
        }
    })
}

fn draft_props() -> Value {
    json!({
        "language": { "type": "string", "enum": ["python", "node"] },
        "code": { "type": "string", "minLength": 1, "maxLength": scripts::MAX_CODE, "description": CODE },
        "sites": {
            "type": "array", "maxItems": scripts::MAX_SITES,
            "items": { "type": "string", "maxLength": 253 },
            "description": "Exact host names the program reaches, e.g. www.shop.example. No wildcard."
        },
        "place": { "type": "string", "enum": ["sandbox", "workshop"],
                   "description": "sandbox unless the program needs installed software, files that stay or more than a minute." },
        "minutes": { "type": "integer", "minimum": 1, "maximum": scripts::MAX_MINUTES,
                     "description": "With place workshop, how long it may run. 10 by default." },
        "summary": { "type": "string", "minLength": 1, "maxLength": 1000,
                     "description": "What the program does, in plain words, for the person to approve." },
        "wake_prompt": { "type": "string", "maxLength": 4000,
                         "description": "What you are asked when the program ends with wake. Woken, you can put the rest of the work off to a time with finish_later, when some hours are not right for it." },
        "max_wakes_per_day": { "type": "integer", "minimum": 0, "maximum": scripts::MAX_WAKES_PER_DAY },
        "uses": uses_prop(),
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

/// How long the test of a program beside the workshop may last.
const TEST_MINUTES: i16 = 5;

static TEST_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: TEST,
    title: "Test an automation program",
    description: "Runs a version of a script automation's program once in the sandbox (the newest by \
                  default), reaching only its sites, and returns what it printed and its result, then how the tests kept \
                  with it ended. With tests, it keeps them and runs only them. Nothing \
                  is notified, nobody is woken and the state is not kept: pass state to try a later run. One that \
                  runs beside the workshop starts in an empty folder, deleted afterwards, and has 5 minutes at most. What \
                  it uses in Bragnan is read for real and never changed nor sent: you are told what it would have done.",
    parameters: json!({
        "type": "object",
        "properties": {
            "automation_id": { "type": "string", "format": "uuid" },
            "version": { "type": "integer", "minimum": 1 },
            "tests": { "type": "string", "minLength": 1, "maxLength": scripts::MAX_CODE, "description": TESTS },
            "state": { "type": "object" },
            "data": { "type": "object", "description": "What in/input.json carries as data." }
        },
        "required": ["automation_id"],
        "additionalProperties": false
    }),
    effect: Effect::External,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(TEST_MINUTES.unsigned_abs() as u64 * 60 + 180),
    internal: false,
    core: false,
});

/// What is wrong with a declared use, so that it is right the next time.
fn wrong_use(code: &str) -> Option<&'static str> {
    Some(match code {
        "on" => {
            "find_rows, save_rows, api_read and api_write each need on, the name of one table or one connected API"
        }
        "operation" => {
            "api_write needs operation, one method and one path such as POST /posts; DELETE is never for a program"
        }
        "per_day" => "api_write and calendar_create_event need per_day, a number of times a day",
        "twice" => "the same use is there twice",
        "tool" => "a program cannot use this tool",
        "too_many" => "too many; declare only what the program calls",
        _ => return None,
    })
}

fn tool_error(e: Error) -> ToolError {
    if e.kind == ErrorKind::Validation && !e.fields.is_empty() {
        let fields: Vec<String> = e
            .fields
            .iter()
            .map(|f| match (f.field.as_str(), wrong_use(&f.code)) {
                ("uses", Some(why)) => format!("uses: {why}"),
                _ => format!("{}: {}", f.field, f.code),
            })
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

/// What a version uses in Bragnan, when it does.
fn in_bragnan(v: &Version) -> Option<String> {
    v.uses()
        .ok()
        .filter(|u| !u.is_empty())
        .map(|u| program_uses::told(&u))
}

fn waiting(name: &str, v: &Version) -> String {
    let sites = if v.sites.is_empty() {
        "no site".to_owned()
    } else {
        v.sites.join(", ")
    };
    let uses = in_bragnan(v)
        .map(|u| format!("; in Bragnan: {u}"))
        .unwrap_or_default();
    format!(
        "Version {} of “{name}” waits for the person's approval (sites: {sites}{uses}). Nothing runs before: \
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
    let uses: Option<Vec<Use>> = match args.get("uses") {
        Some(u) => {
            Some(serde_json::from_value(u.clone()).map_err(|e| ToolError::Invalid(format!("uses: {e}")))?)
        }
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
        // Given to the test of a version, not with its code (ADR-0294): the next versions keep them.
        tests: base.and_then(|b| b.tests.clone()),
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
        uses: uses
            .or_else(|| base.and_then(|b| b.uses().ok()))
            .unwrap_or_default(),
        place: args
            .get("place")
            .and_then(|p| serde_json::from_value(p.clone()).ok())
            .or_else(|| base.map(|b| b.place))
            .unwrap_or_default(),
        minutes: args
            .get("minutes")
            .and_then(Value::as_i64)
            .map(|n| n.clamp(0, 100) as i16)
            .or_else(|| base.filter(|b| b.place == Place::Workshop).map(|b| b.minutes)),
    })
}

/// Nothing before Node.js 24 knows `import.meta.main`, the sandbox included: the program would do nothing, without a word.
fn starts(d: &Draft) -> Result<(), ToolError> {
    if d.language == "node" && d.code.contains("import.meta.main") {
        return Err(ToolError::Invalid(
            "code: the sandbox does not know import.meta.main, and the program would do nothing. Write \
             if (process.argv[1] === import.meta.filename) instead."
                .into(),
        ));
    }
    Ok(())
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
            let mut draft = draft_of(&args, None)?;
            starts(&draft)?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            asked_by_the_person(&mut tx, ctx.run_id).await?;
            program_uses::resolve(&mut tx, &mut draft.uses).await?;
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
                summary: said!(
                    "Wrote the program of “{name}”; it waits for your approval.",
                    name = a.name
                ),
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
            let mut draft = draft_of(&args, base.as_ref())?;
            starts(&draft)?;
            // What is kept from the last version is already written with its id.
            if args.get("uses").is_some() {
                program_uses::resolve(&mut tx, &mut draft.uses).await?;
            }
            let v = scripts::propose(&mut tx, id, &draft, None)
                .await
                .map_err(tool_error)?;
            let alone = scripts::needs_only_its_test(&mut tx, &v).await?;
            if !alone {
                notify_pending(&mut tx, ctx.scope, &a.name, &v).await?;
            }
            tx.commit().await.map_err(db_err)?;
            let (content, then) = if alone {
                (only_to_test(&a.name, &v), said!("It runs once its test passes."))
            } else {
                (waiting(&a.name, &v), said!("It waits for your approval."))
            };
            Ok(ToolOutput {
                content,
                summary: said!(
                    "{done} {then}",
                    done = said!(
                        "Wrote version {version} of “{name}”.",
                        version = v.version,
                        name = a.name
                    ),
                    then = then
                ),
                subject: Subject::new("automation", a.id),
            })
        })
    }
}

// ── test_automation_script ──────────────────────────────────────────────────

struct TestScript {
    client: SandboxClient,
    tunnels: Option<Tunnels>,
    /// Internet access and workshops until an administrator chooses (ADR-0045).
    internet: bool,
    workshop: bool,
}

fn now_text() -> String {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// How many of the things a test would have done are kept with the version.
const WOULD: usize = 20;

/// What a test would have changed or sent, for the assistant.
fn would(did: &Did) -> String {
    if did.would.is_empty() {
        return String::new();
    }
    let mut out = String::from("\nNothing was changed nor sent. When it runs, it would have done this:");
    for w in did.would.iter().take(WOULD) {
        let what = program_uses::told(std::slice::from_ref(&w.what));
        out.push_str(&format!("\n- {what}: {}", w.with.replace('\n', "; ")));
    }
    if let more @ 1.. = did.would.len().saturating_sub(WOULD) {
        out.push_str(&format!("\n- and {more} more"));
    }
    out
}

impl TestScript {
    /// Where the version runs. Beside the workshop, in a folder that goes with the test: the files that the version
    /// in use keeps are never touched.
    async fn run(
        &self,
        ctx: &ToolCtx,
        place: Place,
        req: &RunRequest,
        answers: Option<&dyn Answers>,
    ) -> Result<RunResult, Error> {
        if place == Place::Sandbox {
            return match answers {
                Some(answers) => self.client.run_asking(req, answers).await,
                None => self.client.run(req).await,
            };
        }
        let bench = Bench {
            db: &ctx.db,
            client: &self.client,
            scope: ctx.scope,
        };
        let home = Uuid::now_v7();
        let done = bench.beside(home, req, answers).await;
        if let Err(e) = self.client.delete_workshop(home).await {
            tracing::warn!(error = %e, "the folder of a test was not deleted now");
            workshops::remove_later(&ctx.db, home).await?;
        }
        done
    }

    /// The same, as the assistant is told of it.
    async fn tried(
        &self,
        ctx: &ToolCtx,
        place: Place,
        req: &RunRequest,
        answers: Option<&dyn Answers>,
    ) -> Result<RunResult, ToolError> {
        tokio::select! {
            r = self.run(ctx, place, req, answers) => r.map_err(|e| match e.kind {
                ErrorKind::Validation => ToolError::Invalid(e.message),
                _ => e.into(),
            }),
            () = ctx.cancel.cancelled() => Err(ToolError::Failed("Cancelled.".into())),
        }
    }

    /// The tests of a version, run beside it.
    async fn checked(&self, ctx: &ToolCtx, v: &Version, tests: &str) -> Result<Tested, ToolError> {
        let req = tested::request(&v.language, &v.code, tests);
        Ok(tested::read(&self.tried(ctx, v.place, &req, None).await?))
    }

    /// Tests that are given: they are kept with the version, and only they run.
    async fn only_tests(&self, ctx: &ToolCtx, v: &Version, tests: &str) -> Result<ToolOutput, ToolError> {
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        scripts::keep_tests(&mut tx, v.id, tests)
            .await
            .map_err(tool_error)?;
        tx.commit().await.map_err(db_err)?;
        let t = self.checked(ctx, v, tests).await?;
        // How its last try ended stays: it is the same program.
        let mut test = v
            .test
            .clone()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({ "log": "" }));
        let tried = !test["ending"].is_null();
        test["ok"] = json!(tried && t.passed());
        test["tests"] = json!(t);
        test["at"] = json!(now_text());
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        scripts::record_test(&mut tx, v.id, &test).await?;
        let now = OffsetDateTime::now_utc();
        let runs = scripts::run_once_tested(&mut tx, ctx.scope, v.automation_id, v.id, now)
            .await?
            .is_some();
        tx.commit().await.map_err(db_err)?;
        let mut content = tested_code::told(&t);
        if !tried {
            content.push_str("\nThe program itself has not worked yet: test it without tests.");
        }
        if runs {
            content.push_str(&runs_now(v));
        }
        Ok(ToolOutput {
            content,
            summary: if tried && t.passed() {
                said!(
                    "Tested version {version} of the program: it works.",
                    version = v.version
                )
            } else {
                said!(
                    "Tested version {version} of the program: it failed.",
                    version = v.version
                )
            },
            subject: Subject::new("automation", v.automation_id),
        })
    }

    /// Programs run beside the workshop only where there are workshops.
    async fn place(&self, ctx: &ToolCtx, v: &Version) -> Result<(), ToolError> {
        if v.place == Place::Sandbox {
            return Ok(());
        }
        let initial = crate::sandbox_features::Features {
            workshop: self.workshop,
            ..Default::default()
        };
        if crate::sandbox_features::read(&ctx.db, ctx.scope, initial)
            .await?
            .workshop
        {
            return Ok(());
        }
        Err(ToolError::Missing(Missing::new(
            What::Feature(Feature::Workshop),
            "This program runs beside the workshop, which is off on this instance.",
        )))
    }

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

/// The version that has just passed needs no answer (ADR-0187).
fn runs_now(v: &Version) -> String {
    format!(
        "\nVersion {} runs from now on, without asking the person: they allowed it. Tell them what \
         changed.",
        v.version
    )
}

/// The tests given to a call, which then reaches nothing and leaves nothing: there is nothing to ask the person.
fn given_tests(args: &Value) -> Option<&str> {
    args.get("tests")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty())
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
        Box::pin(async move { given_tests(args).is_some() || self.allowed_for_good(ctx, args).await })
    }

    /// Also once the request has read what the last runs found, which every repair does.
    fn stays_on_site<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, bool> {
        Box::pin(async move { given_tests(args).is_some() || self.allowed_for_good(ctx, args).await })
    }

    fn approval_note<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let id = automation_id(args).ok()?;
            let number = args.get("version").and_then(Value::as_i64).map(|n| n as i32);
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let v = scripts::version(&mut tx, id, number).await.ok()?;
            let uses = in_bragnan(&v)
                .map(|u| format!("; in Bragnan: {u}"))
                .unwrap_or_default();
            Some(if v.sites.is_empty() {
                format!("version {}, without internet access{uses}", v.version)
            } else {
                format!("version {}, reaching {}{uses}", v.version, v.sites.join(", "))
            })
        })
    }

    fn call(&self, _ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async { Err(ToolError::Failed("It is called among the others.".into())) })
    }

    fn call_among<'a>(
        &'a self,
        ctx: ToolCtx,
        args: Value,
        tools: &'a Registry,
    ) -> BoxFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = automation_id(&args)?;
            let number = args.get("version").and_then(Value::as_i64).map(|n| n as i32);
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let v = scripts::version(&mut tx, id, number).await.map_err(tool_error)?;
            tx.commit().await.map_err(db_err)?;
            self.place(&ctx, &v).await?;
            if let Some(tests) = given_tests(&args) {
                return self.only_tests(&ctx, &v, tests).await;
            }
            let sites = self.sites(&ctx, &v).await?;
            let state = args.get("state").cloned().unwrap_or_else(|| json!({}));
            let input = json!({
                "trigger": "test",
                "scheduled_for": now_text(),
                "data": args.get("data"),
            });
            let minutes = v.minutes.min(TEST_MINUTES);
            let mut req = scripts::request(&v.language, &v.code, &sites, &state, &input, minutes);
            if req.network {
                req.out = crate::ways::of_program(&ctx, self.tunnels.as_ref()).await?;
            }
            let uses = v.uses()?;
            let desk = (!uses.is_empty()).then(|| {
                let test = Some(ctx.clone());
                Desk::new(
                    &ctx.db,
                    &ctx.envelope,
                    ctx.embedder.clone(),
                    tools,
                    ctx.scope,
                    id,
                    uses,
                    test,
                )
            });
            let answers = desk.as_ref().map(|d| d as &dyn Answers);
            let r = self.tried(&ctx, v.place, &req, answers).await?;
            let did = match &desk {
                Some(desk) => desk.end().await?,
                None => Did::default(),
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
            let checked = match &v.tests {
                Some(tests) if ok => Some(self.checked(&ctx, &v, tests).await?),
                _ => None,
            };
            let ok = ok && checked.as_ref().is_none_or(Tested::passed);
            let test = json!({
                "ok": ok,
                "ending": ending,
                "log": scripts::log_of(&r),
                // What it would have changed or sent, for the person who approves it.
                "would": did.would.iter().take(WOULD).collect::<Vec<_>>(),
                "tests": checked,
                "at": now_text(),
            });
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            scripts::record_test(&mut tx, v.id, &test).await?;
            let now = OffsetDateTime::now_utc();
            let runs = scripts::run_once_tested(&mut tx, ctx.scope, id, v.id, now)
                .await?
                .is_some();
            let wanted = ok && checked.is_none() && tested_code::wanted(&mut tx, tools, ctx.run_id).await?;
            tx.commit().await.map_err(db_err)?;
            let mut then = if runs { runs_now(&v) } else { String::new() };
            if let Some(t) = &checked {
                then.push('\n');
                then.push_str(&tested_code::told(t));
            }
            if wanted {
                then.push_str(&tested_code::ask(&v.language));
            }
            Ok(ToolOutput {
                content: format!("{}\n{verdict}{}{then}", super::code::describe(&r), would(&did)),
                summary: if runs {
                    said!(
                        "Tested version {version} of the program: it works, and runs from now on.",
                        version = v.version
                    )
                } else if ok {
                    said!(
                        "Tested version {version} of the program: it works.",
                        version = v.version
                    )
                } else {
                    said!(
                        "Tested version {version} of the program: it failed.",
                        version = v.version
                    )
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
        let mut using = ok.clone();
        using["uses"] = json!([{ "tool": "find_rows", "on": "Books" }]);
        assert!(super::super::validate(&CREATE_DEF, &using).is_ok());
        using["uses"][0]["tool"] = json!("delete_rows");
        assert!(
            super::super::validate(&CREATE_DEF, &using).is_err(),
            "only what a program may use"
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
            tests: Some("t".into()),
            sites: vec!["a.example".into()],
            summary: "s".into(),
            wake_prompt: None,
            max_wakes_per_day: 0,
            permissions: json!([]),
            uses: json!([{ "tool": "list_tasks" }]),
            place: Place::Workshop,
            minutes: 20,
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
        assert_eq!(d.tests.as_deref(), Some("t"), "and so do its tests");
        assert_eq!(d.sites, ["b.example"]);
        assert_eq!(d.uses.len(), 1, "what is not changed stays");
        assert_eq!((d.place, d.minutes), (Place::Workshop, Some(20)));
        assert!(super::super::validate(&TEST_DEF, &json!({ "automation_id": Uuid::nil() })).is_ok());
    }
}
