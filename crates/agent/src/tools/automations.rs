//! Automation tools (T-002): the agent can see the user's automations and propose a new one. Creating
//! asks the user first (sensitive), shows the next runs in the approval, and is refused inside a run
//! started by an automation, so automations never multiply themselves. Webhooks are created by people
//! only: their secret is shown once, to a person.
//!
//! Script automations (ADR-0066): the agent writes a program for a recurring request
//! (`create_automation_script`), changes it (`update_automation_script`) and tries it in the code
//! sandbox (`test_automation_script`). Writing a program changes nothing that runs: every version
//! waits for the person, who approves it on screen with its sites and permissions. Testing reaches
//! the program's sites, so it is sensitive, like code with internet access.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_automations::brief::{self, Brief, Day, NewBrief, Source};
use bragnan_automations::gather::{self, Gathers, InBrief};
use bragnan_automations::kept::{self, NewKept};
use bragnan_automations::of_spaces::{self, Spaces};
use bragnan_automations::{self as automations, Action, Definition, Status, Trigger};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Effect, Refusal, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const LIST_AUTOMATIONS: &str = "list_automations";
pub const CREATE_AUTOMATION: &str = "create_automation";
pub const SET_BRIEF: &str = "set_morning_brief";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ListAutomations), create(true), Arc::new(SetBrief)]
}

pub(super) fn tool_error(e: Error) -> ToolError {
    if e.kind == ErrorKind::Validation && !e.fields.is_empty() {
        let fields: Vec<String> = e
            .fields
            .iter()
            .map(|f| format!("{}: {}", f.field, f.code))
            .collect();
        ToolError::Invalid(format!("invalid automation ({})", fields.join(", ")))
    } else {
        ToolError::Failed(e.message)
    }
}

pub(super) fn describe(a: &automations::Automation) -> String {
    let when = match a.trigger {
        Trigger::Schedule => format!(
            "{} “{}” in {}",
            a.schedule_kind.as_deref().unwrap_or("schedule"),
            a.schedule.as_deref().unwrap_or_default(),
            a.timezone
        ),
        Trigger::Once => format!("once at {}", a.run_at.map(|t| t.to_string()).unwrap_or_default()),
        Trigger::Event if a.event_kind.as_deref() == Some(automations::SERVICE_EVENT) => {
            let event = a.event_filter["event"].as_str().unwrap_or_default();
            match &a.follows {
                Some(f) if f.error.is_some() => {
                    format!("on “{event}” in {}, which did not answer last time", f.service)
                }
                Some(f) => format!("on “{event}” in {}", f.service),
                None => format!("on “{event}” in a service that is no longer connected"),
            }
        }
        Trigger::Event if a.event_kind.as_deref() == Some(automations::words::EVENT) => {
            format!("when the user writes one of {}", a.event_filter["words"])
        }
        Trigger::Event => format!("on {}", a.event_kind.as_deref().unwrap_or_default()),
        Trigger::Webhook => "on a signed webhook".into(),
        Trigger::Manual => "by hand".into(),
    };
    let what = match a.action {
        Action::AgentRun => "asks the agent",
        Action::CreateTask => "creates a task",
        Action::Notify => "sends a notification",
        Action::Script => "runs a program",
    };
    let mut parts = vec![format!("[{}] {}", a.id, a.name), when, what.into()];
    if a.action == Action::Script {
        match a.script_version {
            Some(v) => parts.push(format!("program version {v} approved")),
            None => parts.push("program not approved yet".into()),
        }
        if a.script_pending {
            parts.push("a new version waits for approval".into());
        }
    }
    if automations::care::only_new(&a.action_config) {
        parts.push("only when something is new".into());
    }
    if !automations::care::past_limits(&a.action_config) {
        parts.push("stops at the limits of one request".into());
    }
    match a.in_brief {
        Some(InBrief::Told) => parts.push("told in the morning brief".into()),
        Some(InBrief::Proposed) => parts.push(format!(
            "comes around the time of the morning brief, which could tell it ({SET_BRIEF})"
        )),
        _ => {}
    }
    let ran = a.counts.done + a.counts.stopped + a.counts.failed;
    if ran > 0 {
        parts.push(format!(
            "in {} days: {} done, {} stopped at a limit, {} failed",
            automations::COUNTED_DAYS,
            a.counts.done,
            a.counts.stopped,
            a.counts.failed
        ));
    }
    if a.purpose == automations::Purpose::Page.as_str() {
        parts.push("a text kept up to date on a page, changed there by the user".into());
    }
    if a.proposal.is_some() {
        parts.push("a change you proposed waits for the user".into());
    }
    if a.gave_up {
        parts.push("paused because it kept failing (read_automation says why)".into());
    } else if a.status == Status::Paused {
        parts.push("paused".into());
    } else if let Some(n) = a.next_run_at {
        parts.push(format!("next {n}"));
    }
    format!("- {}", parts.join(" · "))
}

// ── list_automations ────────────────────────────────────────────────────────

struct ListAutomations;

static LIST: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: LIST_AUTOMATIONS,
    title: "List automations",
    description: "Lists the user's automations (scheduled, one-time, event and webhook routines): what \
                  starts them, what they do, whether they are paused and when they run next.",
    parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for ListAutomations {
    fn def(&self) -> &ToolDef {
        &LIST
    }

    fn call(&self, ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let all = automations::list(&mut tx).await?;
            tx.commit().await.map_err(db_err)?;
            if all.is_empty() {
                return Ok(ToolOutput {
                    content: "The user has no automations.".into(),
                    summary: said!("Looked at automations: none."),
                    subject: None,
                });
            }
            Ok(ToolOutput {
                content: all.iter().map(describe).collect::<Vec<_>>().join("\n"),
                summary: said!("Looked at {n} automation(s).", n = all.len()),
                subject: None,
            })
        })
    }
}

// ── create_automation ───────────────────────────────────────────────────────

struct CreateAutomation {
    /// The instance keeps texts up to date on pages (ADR-0307).
    kept_texts: bool,
}

pub fn create(kept_texts: bool) -> Arc<dyn Tool> {
    Arc::new(CreateAutomation { kept_texts })
}

static CREATE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CREATE_AUTOMATION,
    title: "Create an automation",
    description: "Sets up a routine for the user, after their approval: on a schedule (5-field cron, or an \
                  RRULE such as FREQ=WEEKLY;BYDAY=MO;BYHOUR=9;BYMINUTE=0), once at a date and time, or when \
                  a task is created, completed or assigned, or when a table gets a row (table.row_added, with \
                  event_filter.table_id) or a choice, a tag or a checkbox of a row takes a value \
                  (table.value_set, with table_id, field and value), or when something happens in a service the user \
                  connected (event_kind mcp.event, event_filter {server_id, event, arguments}: read them with \
                  list_service_events first), or when the user writes certain words to you (event_kind \
                  words.said, event_filter {words, once_a_day}: whole words, so give their other forms too; no \
                  model is needed to notice them; for “when I speak of X, remind me of Y”, with notify). It \
                  then asks you something (action agent_run, config {prompt, only_new?}; only_new: they are \
                  told only when something is new since last time, right for anything that is watched), creates a task (create_task, config {title, notes?, priority?, \
                  due_in_days?}; {date} in the title becomes the run's date) or sends a notification \
                  (notify, config {title, body?}). For a row of a table, {the name of a column} in the title, \
                  the notes or the body becomes what the row has there. For a text that stays up to date on one of \
                  their pages, `for_page`, then change_page puts it there. Never change the user's own data to try \
                  an automation. Times are in the user's time zone unless timezone is set.",
    parameters: json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "minLength": 1, "maxLength": 120 },
            "goal": { "type": "string", "maxLength": 1000, "description": "Why it exists; shown with each run." },
            "trigger": { "type": "string", "enum": ["schedule", "once", "event"] },
            "schedule_kind": { "type": "string", "enum": ["cron", "rrule"] },
            "schedule": { "type": "string", "maxLength": 500 },
            "timezone": { "type": "string", "maxLength": 64, "description": "IANA zone, e.g. Europe/Paris" },
            "run_at": { "type": "string", "maxLength": 40, "description": "RFC 3339 with offset (trigger once)" },
            "event_kind": { "type": "string", "enum": automations::EVENT_KINDS },
            "event_filter": {
                "type": "object",
                "properties": {
                    "priority": { "type": "integer", "minimum": 0, "maximum": 4 },
                    "table_id": { "type": "string", "maxLength": 36 },
                    "field": { "type": "string", "maxLength": 80, "description": "The column, by its key or name" },
                    "value": { "type": "string", "maxLength": 80, "description": "A choice by its name; true or false for a checkbox" },
                    "server_id": { "type": "string", "format": "uuid", "description": "mcp.event only" },
                    "event": { "type": "string", "maxLength": 200, "description": "mcp.event only" },
                    "arguments": { "type": "object", "description": "mcp.event only" },
                    "words": { "type": "array", "maxItems": automations::words::MAX_WORDS, "items": { "type": "string", "maxLength": automations::words::MAX_CHARS }, "description": "words.said only" },
                    "once_a_day": { "type": "boolean", "description": "words.said only; true unless said otherwise" }
                },
                "additionalProperties": false
            },
            "action": { "type": "string", "enum": ["agent_run", "create_task", "notify"] },
            "action_config": { "type": "object" },
            "monthly_budget_micros": { "type": "integer", "minimum": 0, "description": "Spending cap for agent runs, in millionths of the user's currency" },
            "for_page": {
                "type": "boolean",
                "description": "agent_run only: its answer is a short text on a page of the user's, written again each time, and they are sent \
                                no message. Needs monthly_budget_micros (ask the user for the cap) and a schedule that is an RRULE: \
                                FREQ=HOURLY;INTERVAL=1, 2, 3, 6 or 12, or FREQ=WEEKLY;BYDAY=MO,TU;BYHOUR=8;BYMINUTE=0"
            }
        },
        "required": ["name", "trigger", "action", "action_config"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

/// Whether the request runs without the person: an automation started it, or a goal, or a task done alone.
pub(super) async fn by_itself(tx: &mut Tx, run: Uuid) -> Result<bool, ToolError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM runs r LEFT JOIN runs p ON p.id = r.parent_run_id
                        WHERE r.id = $1 AND (coalesce(p.automation_id, r.automation_id) IS NOT NULL
                                             OR coalesce(p.trigger, r.trigger) = ANY ($2)))",
    )
    .bind(run)
    .bind([crate::alone::TRIGGER, crate::goals::TRIGGER])
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?)
}

/// What runs without the person never sets up more work of the kind, nor takes a task for itself.
pub(super) async fn asked_by_the_person(tx: &mut Tx, run: Uuid) -> Result<(), ToolError> {
    if by_itself(tx, run).await? {
        return Err(ToolError::Failed(
            "what runs without the user cannot give itself more to do without them: suggest it to the user \
             instead. Only the rest of this same work can wait for another time, with finish_later, when an automation \
             started it"
                .into(),
        ));
    }
    Ok(())
}

fn definition(args: &Value) -> Result<Definition, ToolError> {
    let mut d: Definition = serde_json::from_value(args.clone())
        .map_err(|e| ToolError::Invalid(format!("invalid automation: {e}")))?;
    if matches!(d.trigger, Trigger::Webhook | Trigger::Manual) {
        return Err(ToolError::Invalid(
            "trigger must be schedule, once or event".into(),
        ));
    }
    // The agent never chooses where the automation lives or how it retries: the defaults apply.
    d.workspace_id = None;
    d.max_attempts = None;
    Ok(d)
}

/// A text that stays on a page (ADR-0307), when that is what is asked.
fn for_page(on: bool, args: &Value, d: &Definition) -> Result<Option<NewKept>, ToolError> {
    if args["for_page"] != true {
        return Ok(None);
    }
    if !on {
        return Err(ToolError::Failed(
            "texts kept up to date on a page are turned off on this instance".into(),
        ));
    }
    let asks = d.action_config["prompt"].as_str().unwrap_or_default();
    if d.action != Action::AgentRun || asks.trim().is_empty() {
        return Err(ToolError::Invalid(
            "for_page goes with the action agent_run and its prompt".into(),
        ));
    }
    let (hours, time, days) = d
        .schedule
        .as_deref()
        .and_then(kept::rhythm)
        .ok_or_else(|| {
            ToolError::Invalid(
                "for_page: schedule is an RRULE, FREQ=HOURLY;INTERVAL=1, 2, 3, 6 or 12, or FREQ=WEEKLY with BYDAY, BYHOUR and BYMINUTE"
                    .into(),
            )
        })?;
    let Some(most) = d.monthly_budget_micros.filter(|m| *m > 0) else {
        return Err(ToolError::Invalid(
            "for_page needs monthly_budget_micros: ask the user the most it may cost in a month".into(),
        ));
    };
    Ok(Some(NewKept {
        name: Some(d.name.clone()),
        asks: asks.to_owned(),
        hours,
        time,
        days,
        monthly_budget_micros: most,
    }))
}

impl Tool for CreateAutomation {
    fn def(&self) -> &ToolDef {
        &CREATE
    }

    /// What is wrong with it is said to the model, never put to the person first.
    fn refusal<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let checked = async {
                let d = definition(args)?;
                for_page(self.kept_texts, args, &d)?;
                automations::preview(&mut tx, &d, OffsetDateTime::now_utc())
                    .await
                    .map_err(tool_error)
            };
            match checked.await {
                Err(ToolError::Invalid(told) | ToolError::Failed(told)) => Some(Refusal {
                    summary: "This automation is not complete.",
                    told,
                }),
                _ => None,
            }
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let d = definition(&args)?;
            let text = format!("{} {}", d.name, d.action_config);
            if bragnan_core::redact::looks_like_secret(&text) {
                return Err(ToolError::Invalid("automations must not contain secrets".into()));
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            asked_by_the_person(&mut tx, ctx.run_id).await?;
            let now = OffsetDateTime::now_utc();
            if let Some(new) = for_page(self.kept_texts, &args, &d)? {
                let text = kept::create(&mut tx, &new, true, now).await.map_err(tool_error)?;
                tx.commit().await.map_err(db_err)?;
                return Ok(ToolOutput {
                    content: format!(
                        "Created [{}] “{}”. Its first text is being written. It is on no page yet, and stops if it stays so: put it on \
                         one now with change_page, a widget of the kind written with this automation_id.",
                        text.automation_id, text.name
                    ),
                    summary: said!("Created the automation “{name}”.", name = text.name),
                    subject: Subject::new("automation", text.automation_id),
                });
            }
            let preview = automations::preview(&mut tx, &d, now).await.map_err(tool_error)?;
            let a = automations::create(&mut tx, &d, true, now)
                .await
                .map_err(tool_error)?;
            crate::advice::automated(&mut tx, ctx.run_id).await?;
            tx.commit().await.map_err(db_err)?;
            let next = if preview.next_runs_local.is_empty() {
                String::new()
            } else {
                format!(
                    " Next runs ({}): {}.",
                    preview.timezone,
                    preview
                        .next_runs_local
                        .iter()
                        .take(3)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            // Known from the times alone: the person decides.
            let near = if a.in_brief == Some(InBrief::Proposed) {
                format!(
                    " It comes around the time of the user's morning brief: say in one sentence that the brief can tell it instead, in \
                     one message and one request, and do it with {SET_BRIEF} if they agree."
                )
            } else {
                String::new()
            };
            Ok(ToolOutput {
                content: format!("Created automation [{}] “{}”.{next}{near}", a.id, a.name),
                summary: said!("Created the automation “{name}”.", name = a.name),
                subject: Subject::new("automation", a.id),
            })
        })
    }
}

// ── set_morning_brief ───────────────────────────────────────────────────────

struct SetBrief;

static BRIEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: SET_BRIEF,
    title: "Set the morning brief",
    description: "Sets up or changes the user's morning brief (one each, prefer it to create_automation for a \
                  summary of the day): at its time, on its days, you read what they chose and tell them what \
                  matters today. What is not given stays as it is; at first: 07:30, Monday to Friday, \
                  calendar, tasks, reminders and inbox. `on: false` pauses it. It can also tell what the user's automations \
                  ask, in one message and one request instead of several: `gathers` for all that come around its time, \
                  `tells` and `leaves_out` for some of them. In the same way it tells what the automations of the user's shared \
                  spaces answered before it, all their spaces at first: `spaces`.",
    parameters: json!({
        "type": "object",
        "properties": {
            "on": { "type": "boolean" },
            "time": { "type": "string", "pattern": "^[0-2][0-9]:[0-5][0-9]$", "description": "HH:MM, the user's time" },
            "days": {
                "type": "array", "minItems": 1, "maxItems": 7,
                "items": { "type": "string", "enum": ["MO", "TU", "WE", "TH", "FR", "SA", "SU"] }
            },
            "reads": {
                "type": "array", "maxItems": 5,
                "items": { "type": "string", "enum": ["calendar", "tasks", "reminders", "mail", "inbox"] },
                "description": "mail needs a connected email account; inbox is what is unread in Bragnan"
            },
            "words": {
                "type": "string", "maxLength": brief::MAX_WORDS,
                "description": "Something more to ask each time, in the user's words: the weather in a city, some news. Empty removes it."
            },
            "past_limits": {
                "type": "boolean",
                "description": "Whether it goes on past the limits the instance sets for one request (true at first); the budgets always stop it"
            },
            "gathers": {
                "type": "string", "enum": Gathers::ALL,
                "description": "The automations it tells by itself: those that come at the same time, or within one, two or three hours. chosen (at first): only those put there one by one"
            },
            "spaces": {
                "type": "string", "enum": ["all", "only", "none"],
                "description": "The shared spaces whose automations it tells too, as near its time as gathers says: all, only those of only_spaces, or none"
            },
            "only_spaces": {
                "type": "array", "minItems": 1, "maxItems": of_spaces::MOST_SPACES, "items": { "type": "string", "maxLength": 120 },
                "description": "The names of these spaces, with only"
            },
            "tells": {
                "type": "array", "maxItems": gather::MOST, "items": { "type": "string", "format": "uuid" },
                "description": "Automations to tell in the brief, on the days both come: those that ask you something, once a day at most; also one of a shared space, that answers before the brief"
            },
            "leaves_out": {
                "type": "array", "maxItems": 50, "items": { "type": "string", "format": "uuid" },
                "description": "Automations that always come alone"
            }
        },
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

#[derive(serde::Deserialize)]
struct Wanted {
    on: Option<bool>,
    time: Option<String>,
    days: Option<Vec<Day>>,
    reads: Option<Vec<Source>>,
    words: Option<String>,
    past_limits: Option<bool>,
    gathers: Option<Gathers>,
    spaces: Option<Spaces>,
    #[serde(default)]
    only_spaces: Vec<String>,
    #[serde(default)]
    tells: Vec<Uuid>,
    #[serde(default)]
    leaves_out: Vec<Uuid>,
}

impl Wanted {
    /// What it asks for, over what is there or the first choices.
    fn over(self, there: Option<&Brief>, named: Vec<Uuid>) -> NewBrief {
        NewBrief {
            time: self
                .time
                .or_else(|| there.map(|b| b.time.clone()))
                .unwrap_or_else(|| "07:30".into()),
            days: self
                .days
                .or_else(|| there.map(|b| b.days.clone()))
                .unwrap_or_else(|| Day::ALL[..5].to_vec()),
            reads: self
                .reads
                .or_else(|| there.map(|b| b.reads.clone()))
                .unwrap_or_else(|| vec![Source::Calendar, Source::Tasks, Source::Reminders, Source::Inbox]),
            words: self.words.or_else(|| there.and_then(|b| b.words.clone())),
            past_limits: self.past_limits,
            gathers: self.gathers,
            // Naming some is choosing them.
            spaces: self.spaces.or((!named.is_empty()).then_some(Spaces::Only)),
            space_ids: Some(named),
        }
    }
}

/// The shared spaces of the caller that have these names.
async fn shared_spaces(tx: &mut Tx, names: &[String]) -> Result<Vec<Uuid>, ToolError> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mine: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM workspaces WHERE id = ANY (app_workspaces()) AND kind <> 'personal' ORDER BY name",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut found = Vec::new();
    for name in names {
        let same = |n: &str| n.trim().to_lowercase() == name.trim().to_lowercase();
        let Some((id, _)) = mine.iter().find(|(_, n)| same(n)) else {
            let all: Vec<&str> = mine.iter().map(|(_, n)| n.as_str()).collect();
            return Err(ToolError::Invalid(format!(
                "the user has no shared space named {name:?}; theirs are: {}",
                json!(all)
            )));
        };
        found.push(*id);
    }
    Ok(found)
}

impl Tool for SetBrief {
    fn def(&self) -> &ToolDef {
        &BRIEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let wanted: Wanted = serde_json::from_value(args)
                .map_err(|e| ToolError::Invalid(format!("invalid brief: {e}")))?;
            if wanted
                .words
                .as_deref()
                .is_some_and(bragnan_core::redact::looks_like_secret)
            {
                return Err(ToolError::Invalid("a brief must not contain secrets".into()));
            }
            let now = OffsetDateTime::now_utc();
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            asked_by_the_person(&mut tx, ctx.run_id).await?;
            let there = brief::get(&mut tx).await?;
            let off = wanted.on == Some(false);
            let placed: Vec<(Uuid, bool)> = (wanted.tells.iter().map(|id| (*id, true)))
                .chain(wanted.leaves_out.iter().map(|id| (*id, false)))
                .collect();
            if off && there.is_none() {
                return Ok(ToolOutput {
                    content: "The user has no morning brief: nothing to turn off.".into(),
                    summary: said!("No morning brief to turn off."),
                    subject: None,
                });
            }
            let named = shared_spaces(&mut tx, &wanted.only_spaces).await?;
            let b = brief::set(&mut tx, &wanted.over(there.as_ref(), named), true, now)
                .await
                .map_err(tool_error)?;
            // Once the brief is there, with its days.
            for (id, told) in placed {
                let of_space = b.from_spaces.iter().find(|a| a.automation_id == id);
                let chosen = match of_space {
                    Some(a) => of_spaces::choose(&mut tx, a.workspace_id, id, Some(told), now).await,
                    None => gather::choose(&mut tx, id, Some(told)).await.map(drop),
                };
                chosen.map_err(|e| {
                    if e.kind == ErrorKind::Validation {
                        ToolError::Invalid(format!(
                            "the brief cannot tell the automation {id}: only one that asks you something, once a day at most, on a \
                             day of the brief, and not only when something is new; one of a shared space, only when it comes before the brief"
                        ))
                    } else {
                        tool_error(e)
                    }
                })?;
            }
            if off {
                automations::set_paused(&mut tx, b.automation_id, true, now)
                    .await
                    .map_err(tool_error)?;
            }
            tx.commit().await.map_err(db_err)?;
            let (content, summary) = if off {
                (
                    "The morning brief is paused.".to_owned(),
                    said!("Paused the morning brief."),
                )
            } else {
                (
                    format!(
                        "The morning brief is on: {}. Next one: {}. The user changes it in \
                         [My Bragnan, Morning brief](/account/brief).",
                        json!({ "time": b.time, "days": b.days, "reads": b.reads, "words": b.words, "past_limits": b.past_limits, "gathers": b.gathers, "spaces": b.spaces, "from_spaces": b.from_spaces, "timezone": b.timezone }),
                        b.next_at.map(|t| t.to_string()).unwrap_or_default()
                    ),
                    said!("Set the morning brief."),
                )
            };
            Ok(ToolOutput {
                content,
                summary,
                subject: Subject::new("automation", b.automation_id),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn webhooks_and_placement_are_not_for_the_agent() {
        let base =
            json!({"name": "n", "trigger": "webhook", "action": "notify", "action_config": {"title": "t"}});
        assert!(definition(&base).is_err());
        let mut ok = base.clone();
        ok["trigger"] = json!("event");
        ok["event_kind"] = json!("task.completed");
        let d = definition(&ok).unwrap();
        assert_eq!(d.workspace_id, None);
        assert!(super::super::validate(&CREATE, &ok).is_ok());
        let mut extra = ok.clone();
        extra["workspace_id"] = json!(Uuid::nil());
        assert!(super::super::validate(&CREATE, &extra).is_err());
    }
}
