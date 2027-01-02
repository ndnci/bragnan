//! Automations (T-002): something to do, when, and how.
//!
//! - **What** (`action`): run a program the assistant wrote and the person approved (`script`,
//!   see [`script`]), ask the user's agent (`agent_run`), create a task (`create_task`), or send a
//!   notification (`notify`).
//! - **When** (`trigger`): a cron or RRULE schedule in an IANA time zone, once at a given time, on
//!   an internal event (`task.created`, `task.completed`, `task.assigned`, a row added to a table,
//!   a column that takes a value), on words the person writes to their assistant (see [`words`]), on a
//!   signed webhook, or only by hand.
//! - **How**: concurrency (`skip`, `queue`, `parallel`), catch-up after downtime (`skip`,
//!   `latest`, `all`), retries with backoff, and a monthly budget for agent runs.
//!
//! Automations are personal: they act with their owner's agent and permissions (approvals still
//! apply), inside one of the owner's workspaces. Management runs in the caller's scope (row-level
//! security); execution runs in the worker (see [`engine`]).

pub mod brief;
pub mod care;
pub mod engine;
pub mod gather;
pub mod kept;
pub mod later;
pub mod of_spaces;
pub mod reminders;
pub mod schedule;
pub mod script;
pub mod tested;
pub mod uses;
pub mod webhook;
pub mod words;
pub mod zones;

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

pub use schedule::{Schedule, ScheduleError};

/// Event kinds an automation can react to.
pub const EVENT_KINDS: &[&str] = &[
    "task.created",
    "task.completed",
    "task.assigned",
    // GitHub deliveries in a repository the person can see (ADR-0078).
    "github.push",
    "github.pull_request",
    "github.issue",
    "github.comment",
    // In a table the person can change (ADR-0182): both name their table, the second a column and its value.
    ROW_ADDED,
    VALUE_SET,
    SERVICE_EVENT,
    words::EVENT,
];
pub const ROW_ADDED: &str = "table.row_added";
pub const VALUE_SET: &str = "table.value_set";
/// Something happens in a service the person connected (ADR-0166). Its filter is not a test but which service, which
/// event and what the event wants to know: `{server_id, event, arguments}`.
pub const SERVICE_EVENT: &str = "mcp.event";
/// Largest arguments of such an event.
const MAX_ARGUMENTS: usize = 8 * 1024;
/// Subject fields an event filter may test (equality; `field` and `value`: the column has just taken this value).
pub const EVENT_FILTER_KEYS: &[&str] = &[
    "list_id",
    "priority",
    "assignee_user_id",
    "repository",
    "action",
    "table_id",
    "field",
    "value",
];
/// Agent runs started per automation and hour, at most (a runaway webhook or event storm).
pub const MAX_RUNS_PER_HOUR: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "automation_trigger", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = AutomationTrigger)]
pub enum Trigger {
    Schedule,
    Once,
    Event,
    Webhook,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "automation_action", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = AutomationAction)]
pub enum Action {
    AgentRun,
    CreateTask,
    Notify,
    /// A program written by the assistant and approved by the person (ADR-0066).
    Script,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "automation_status", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = AutomationStatus)]
pub enum Status {
    Active,
    Paused,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[sqlx(type_name = "automation_concurrency", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = AutomationConcurrency)]
pub enum Concurrency {
    #[default]
    Skip,
    Queue,
    Parallel,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[sqlx(type_name = "automation_catch_up", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = AutomationCatchUp)]
pub enum CatchUp {
    Skip,
    #[default]
    Latest,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "automation_run_status", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = AutomationRunStatus)]
pub enum RunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Skipped,
    Cancelled,
}

/// What the user (or the agent, after approval) defines.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = AutomationDefinition)]
pub struct Definition {
    pub name: String,
    pub description: Option<String>,
    pub goal: Option<String>,
    /// Defaults to the owner's personal workspace.
    pub workspace_id: Option<Uuid>,
    pub trigger: Trigger,
    /// `cron` or `rrule` (schedule trigger).
    pub schedule_kind: Option<String>,
    pub schedule: Option<String>,
    /// IANA zone; defaults to the owner's profile time zone.
    pub timezone: Option<String>,
    /// RFC 3339. DTSTART of an RRULE, and no occurrence before it.
    pub starts_at: Option<String>,
    /// RFC 3339. No occurrence after it.
    pub ends_at: Option<String>,
    /// RFC 3339 (once trigger).
    pub run_at: Option<String>,
    pub event_kind: Option<String>,
    #[schema(value_type = Object)]
    pub event_filter: Option<Value>,
    pub action: Action,
    /// `agent_run`: `{prompt, only_new?, past_limits?, for_space?}` (`only_new`: nobody is told when nothing is new; `for_space`: it
    /// works with what the shared space `workspace_id` holds, and answers all its members in a conversation there; `past_limits`: false
    /// ends a request at a limit of the instance, instead of going on as often as it allows); `create_task`: `{title, notes?, list_id?, priority?,
    /// due_in_days?, label_ids?}` (`{date}` in the title becomes the run's local date);
    /// `notify`: `{title, body?, priority?}`; `script`: `{past_limits?, rules?}` (`rules`: how the person wants the work done each
    /// time the program wakes the assistant).
    #[schema(value_type = Object)]
    pub action_config: Value,
    #[serde(default)]
    pub concurrency: Concurrency,
    #[serde(default)]
    pub catch_up: CatchUp,
    pub max_attempts: Option<i16>,
    pub monthly_budget_micros: Option<i64>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Automation {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub goal: Option<String>,
    pub trigger: Trigger,
    pub schedule_kind: Option<String>,
    pub schedule: Option<String>,
    pub timezone: String,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub ends_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub run_at: Option<OffsetDateTime>,
    pub event_kind: Option<String>,
    #[schema(value_type = Object)]
    pub event_filter: Value,
    pub action: Action,
    #[schema(value_type = Object)]
    pub action_config: Value,
    pub concurrency: Concurrency,
    pub catch_up: CatchUp,
    pub max_attempts: i16,
    pub monthly_budget_micros: Option<i64>,
    pub status: Status,
    pub created_by_agent: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub next_run_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_run_at: Option<OffsetDateTime>,
    /// Spent by this automation's agent runs this month (UTC).
    pub spent_micros: i64,
    /// How the service that starts it proves itself (only for webhook triggers), once its secret is set; the secret is
    /// never returned.
    pub webhook_scheme: Option<webhook::Scheme>,
    /// The approved version of a script automation's program (none: nothing runs yet).
    pub script_version: Option<i32>,
    /// A version of the program waits for the person's approval.
    pub script_pending: bool,
    /// The person lets the next versions run without asking, once their test passed and as long as
    /// they go no further than what was approved.
    pub script_always: bool,
    /// `automation`; `reminder` (sends its text at its time) or `alert` (a program that watches
    /// something), each with its messages in a subject of its own (ADR-0068); `brief`: what matters
    /// today (ADR-0159), set with `/me/brief`; `page`: a text kept up to date on a page (ADR-0307), set with `/kept-texts`.
    pub purpose: String,
    /// The service whose events start it (`mcp.event`); absent once the service is removed.
    #[schema(value_type = Option<Followed>)]
    pub follows: Option<sqlx::types::Json<Followed>>,
    /// Bragnan paused it, because it kept failing.
    pub gave_up: bool,
    /// A change Bragnan proposes (ADR-0194).
    #[schema(value_type = Option<care::Proposal>)]
    pub proposal: Option<sqlx::types::Json<care::Proposal>>,
    /// Whether the morning brief tells it (ADR-0250); absent for one that cannot be told there, or without a brief.
    #[sqlx(skip)]
    pub in_brief: Option<gather::InBrief>,
    /// How its runs of the last [`COUNTED_DAYS`] days ended.
    #[schema(value_type = Counts)]
    pub counts: sqlx::types::Json<Counts>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Days of runs that are counted on the card of an automation.
pub const COUNTED_DAYS: i32 = 30;

/// Runs by how they ended. One that did not begin (missed, skipped, cancelled) is not counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AutomationCounts)]
pub struct Counts {
    /// To the end.
    pub done: i64,
    /// A limit stopped it before its end: it gave what it had.
    pub stopped: i64,
    pub failed: i64,
}

/// The connected service an automation follows, and how that goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AutomationFollows)]
pub struct Followed {
    pub service: String,
    /// The person turned the service on.
    pub enabled: bool,
    /// The last time it answered (RFC 3339).
    pub seen_at: Option<String>,
    /// Why it did not, the last time: `no_events` (it does not say what happens in it), `no_event` (not this one),
    /// `arguments` (it wants other details), or the code of a service that does not answer.
    pub error: Option<String>,
    /// What the service itself said then.
    pub said: Option<String>,
}

const COLUMNS: &str = "a.id, a.workspace_id, a.name, a.description, a.goal, a.trigger, a.schedule_kind, a.schedule,
    a.timezone, a.starts_at, a.ends_at, a.run_at, a.event_kind, a.event_filter, a.action, a.action_config,
    a.concurrency, a.catch_up, a.max_attempts, a.monthly_budget_micros, a.status, a.created_by_agent,
    a.next_run_at, a.last_run_at,
    COALESCE((SELECT sum(r.cost_micros) FROM runs r WHERE r.automation_id = a.id
              AND r.created_at >= date_trunc('month', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'), 0)::bigint AS spent_micros,
    (SELECT k.scheme FROM automation_webhook_keys k WHERE k.id = a.id) AS webhook_scheme,
    (SELECT s.version FROM automation_scripts s WHERE s.id = a.script_id) AS script_version,
    EXISTS (SELECT 1 FROM automation_scripts s WHERE s.automation_id = a.id AND s.status = 'pending') AS script_pending,
    a.script_always, a.purpose,
    CASE WHEN a.event_kind = 'mcp.event' THEN (
        SELECT jsonb_build_object('service', s.name, 'enabled', s.enabled, 'seen_at', w.seen_at, 'error', w.error,
            'said', w.said)
        FROM mcp_servers s LEFT JOIN mcp_watches w ON w.automation_id = a.id
        WHERE s.id = (a.event_filter->>'server_id')::uuid AND s.user_id = a.user_id) END AS follows,
    a.gave_up,
    (SELECT jsonb_build_object('id', p.id, 'why', p.why, 'reason', p.reason, 'before', p.before, 'after', p.after)
     FROM automation_proposals p WHERE p.automation_id = a.id AND p.status = 'proposed') AS proposal,
    (SELECT jsonb_build_object(
        'done', count(*) FILTER (WHERE r.status = 'succeeded' AND r.error_code IS NULL),
        'stopped', count(*) FILTER (WHERE r.status = 'succeeded' AND r.error_code IS NOT NULL),
        'failed', count(*) FILTER (WHERE r.status = 'failed'))
     FROM automation_runs r WHERE r.automation_id = a.id AND r.created_at > now() - make_interval(days => 30)) AS counts,
    a.created_at, a.updated_at";

/// A validated definition, ready to store.
#[derive(Debug, Clone)]
pub struct Valid {
    pub name: String,
    pub description: Option<String>,
    pub goal: Option<String>,
    pub workspace_id: Option<Uuid>,
    pub trigger: Trigger,
    pub schedule_kind: Option<String>,
    pub schedule: Option<String>,
    pub timezone: String,
    pub starts_at: OffsetDateTime,
    pub ends_at: Option<OffsetDateTime>,
    pub run_at: Option<OffsetDateTime>,
    pub event_kind: Option<String>,
    pub event_filter: Value,
    pub action: Action,
    pub action_config: Value,
    pub concurrency: Concurrency,
    pub catch_up: CatchUp,
    pub max_attempts: i16,
    pub monthly_budget_micros: Option<i64>,
}

fn fe(field: &str, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.into(),
    }
}

fn text(v: Option<&str>, max: usize) -> Option<String> {
    v.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(max).collect())
}

fn parse_time(errors: &mut Vec<FieldError>, field: &str, v: Option<&str>) -> Option<OffsetDateTime> {
    let v = v.map(str::trim).filter(|s| !s.is_empty())?;
    match OffsetDateTime::parse(v, &time::format_description::well_known::Rfc3339) {
        Ok(t) => Some(t),
        Err(_) => {
            errors.push(fe(field, "invalid"));
            None
        }
    }
}

pub(crate) fn to_jiff(t: OffsetDateTime) -> jiff::Timestamp {
    jiff::Timestamp::from_second(t.unix_timestamp()).unwrap_or(jiff::Timestamp::UNIX_EPOCH)
}

pub(crate) fn from_jiff(t: jiff::Timestamp) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(t.as_second()).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn str_field(cfg: &Value, key: &str) -> Option<String> {
    cfg.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Checks an action's configuration and returns its normalized form.
/// The longest request an automation makes. Those of other agents are long.
pub const MAX_PROMPT: usize = 20_000;
/// The rules of an automation that runs a program ([`care::rules`]): they are read at each wake.
pub const MAX_RULES: usize = 4_000;

/// What is wrong with rules, if something is: they are told to the model, which never sees a secret.
fn wrong_rules(rules: &str) -> Option<&'static str> {
    if rules.chars().count() > MAX_RULES {
        Some("too_long")
    } else if bragnan_core::redact::looks_like_secret(rules) {
        Some("contains_secret")
    } else {
        None
    }
}

fn check_action(errors: &mut Vec<FieldError>, action: Action, cfg: &Value) -> Value {
    let field = |k: &str| format!("action_config.{k}");
    match action {
        Action::AgentRun => {
            let prompt = str_field(cfg, "prompt");
            match &prompt {
                None => errors.push(fe(&field("prompt"), "required")),
                Some(p) if p.chars().count() > MAX_PROMPT => errors.push(fe(&field("prompt"), "too_long")),
                _ => {}
            }
            let mut kept = json!({ "prompt": prompt });
            if care::only_new(cfg) {
                kept["only_new"] = json!(true);
            }
            if !care::past_limits(cfg) {
                kept["past_limits"] = json!(false);
            }
            if care::for_space(cfg) {
                kept["for_space"] = json!(true);
            }
            kept
        }
        Action::CreateTask => {
            let title = str_field(cfg, "title");
            match &title {
                None => errors.push(fe(&field("title"), "required")),
                Some(t) if t.chars().count() > 300 => errors.push(fe(&field("title"), "too_long")),
                _ => {}
            }
            let notes = str_field(cfg, "notes");
            if notes.as_ref().is_some_and(|n| n.chars().count() > 10_000) {
                errors.push(fe(&field("notes"), "too_long"));
            }
            let priority = cfg.get("priority").and_then(Value::as_i64);
            if priority.is_some_and(|p| !(0..=4).contains(&p)) {
                errors.push(fe(&field("priority"), "out_of_range"));
            }
            let due = cfg.get("due_in_days").and_then(Value::as_i64);
            if due.is_some_and(|d| !(0..=365).contains(&d)) {
                errors.push(fe(&field("due_in_days"), "out_of_range"));
            }
            let list_id = cfg.get("list_id").and_then(Value::as_str);
            if list_id.is_some_and(|l| Uuid::parse_str(l).is_err()) {
                errors.push(fe(&field("list_id"), "invalid"));
            }
            let labels: Vec<Value> = cfg
                .get("label_ids")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if labels.len() > 20
                || labels
                    .iter()
                    .any(|l| l.as_str().and_then(|s| Uuid::parse_str(s).ok()).is_none())
            {
                errors.push(fe(&field("label_ids"), "invalid"));
            }
            json!({
                "title": title, "notes": notes, "priority": priority, "due_in_days": due,
                "list_id": list_id, "label_ids": labels,
            })
        }
        Action::Notify => {
            let title = str_field(cfg, "title");
            match &title {
                None => errors.push(fe(&field("title"), "required")),
                Some(t) if t.chars().count() > 300 => errors.push(fe(&field("title"), "too_long")),
                _ => {}
            }
            let body = str_field(cfg, "body");
            if body.as_ref().is_some_and(|b| b.chars().count() > 2000) {
                errors.push(fe(&field("body"), "too_long"));
            }
            let priority = cfg.get("priority").and_then(Value::as_str).unwrap_or("normal");
            if !matches!(priority, "low" | "normal" | "high") {
                errors.push(fe(&field("priority"), "invalid"));
            }
            json!({ "title": title, "body": body, "priority": priority })
        }
        // The program and its settings are versions of their own (see [`script`]); it may wake the assistant.
        Action::Script => {
            let mut kept = json!({});
            if !care::past_limits(cfg) {
                kept["past_limits"] = json!(false);
            }
            if let Some(rules) = care::rules(cfg) {
                if let Some(code) = wrong_rules(rules) {
                    errors.push(fe(&field("rules"), code));
                }
                kept["rules"] = json!(rules);
            }
            kept
        }
    }
}

/// Whether a filter only tests fields it may test.
fn tests(filter: &Value) -> bool {
    filter.as_object().is_some_and(|o| {
        o.len() <= EVENT_FILTER_KEYS.len()
            && o.iter()
                .all(|(k, v)| EVENT_FILTER_KEYS.contains(&k.as_str()) && (v.is_string() || v.is_i64()))
    })
}

/// The event of a connected service, as it is kept, or the field that is wrong. Whether the service has such an
/// event is known when it is asked.
fn service_event(filter: &Value) -> Result<Value, &'static str> {
    let server = filter["server_id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or("server_id")?;
    let event = filter["event"]
        .as_str()
        .map(str::trim)
        .filter(|e| !e.is_empty() && e.len() <= 200 && !e.chars().any(char::is_control))
        .ok_or("event")?;
    let arguments = match &filter["arguments"] {
        Value::Null => json!({}),
        a if a.is_object() && a.to_string().len() <= MAX_ARGUMENTS => a.clone(),
        _ => return Err("arguments"),
    };
    Ok(json!({ "server_id": server, "event": event, "arguments": arguments }))
}

/// Validates a definition. `default_tz` is the owner's profile time zone; `now` decides whether a
/// one-time run is in the past.
pub fn validate(d: &Definition, default_tz: &str, now: OffsetDateTime) -> Result<Valid, Error> {
    let mut errors = Vec::new();
    let name = text(Some(&d.name), 120);
    if name.is_none() {
        errors.push(fe("name", "required"));
    }
    if d.description.as_ref().is_some_and(|s| s.chars().count() > 2000) {
        errors.push(fe("description", "too_long"));
    }
    if d.goal.as_ref().is_some_and(|s| s.chars().count() > 1000) {
        errors.push(fe("goal", "too_long"));
    }
    let timezone = text(d.timezone.as_deref(), 64).unwrap_or_else(|| default_tz.to_owned());
    if schedule::zone(&timezone).is_err() {
        errors.push(fe("timezone", "invalid"));
    }
    let starts_at = parse_time(&mut errors, "starts_at", d.starts_at.as_deref()).unwrap_or(now);
    let ends_at = parse_time(&mut errors, "ends_at", d.ends_at.as_deref());
    if ends_at.is_some_and(|e| e <= starts_at) {
        errors.push(fe("ends_at", "before_start"));
    }
    let run_at = parse_time(&mut errors, "run_at", d.run_at.as_deref());

    let (mut schedule_kind, mut schedule, mut event_kind, mut event_filter, mut run_at_out) =
        (None, None, None, json!({}), None);
    match d.trigger {
        Trigger::Schedule => {
            let kind = text(d.schedule_kind.as_deref(), 10).unwrap_or_else(|| "cron".into());
            let expr = text(d.schedule.as_deref(), 500);
            match &expr {
                None => errors.push(fe("schedule", "required")),
                Some(e) if errors.iter().all(|f| f.field != "timezone") => {
                    match Schedule::parse(&kind, e, &timezone, to_jiff(starts_at)) {
                        Err(err) => errors.push(fe(err.field, err.code)),
                        Ok(s) => {
                            if s.next_after(to_jiff(now.max(starts_at) - time::Duration::seconds(1)))
                                .is_none()
                            {
                                errors.push(fe("schedule", "never"));
                            }
                        }
                    }
                }
                _ => {}
            }
            schedule_kind = Some(kind);
            schedule = expr;
        }
        Trigger::Once => match run_at {
            None => errors.push(fe("run_at", "required")),
            Some(t) if t <= now => errors.push(fe("run_at", "past")),
            Some(t) => run_at_out = Some(t),
        },
        Trigger::Event => {
            let kind = text(d.event_kind.as_deref(), 60);
            if !kind.as_deref().is_some_and(|k| EVENT_KINDS.contains(&k)) {
                errors.push(fe("event_kind", "invalid"));
            }
            let filter = d.event_filter.clone().unwrap_or_else(|| json!({}));
            let (filter, ok) = if kind.as_deref() == Some(words::EVENT) {
                match words::rule(&filter) {
                    Ok(f) => (f, true),
                    Err((field, code)) => {
                        errors.push(fe(&format!("event_filter.{field}"), code));
                        (filter, true)
                    }
                }
            } else if kind.as_deref() == Some(SERVICE_EVENT) {
                match service_event(&filter) {
                    Ok(f) => (f, true),
                    Err(field) => {
                        errors.push(fe(&format!("event_filter.{field}"), "invalid"));
                        (filter, true)
                    }
                }
            } else {
                let ok = tests(&filter);
                (filter, ok)
            };
            if !ok {
                errors.push(fe("event_filter", "invalid"));
            }
            let needed: &[&str] = match kind.as_deref() {
                Some(ROW_ADDED) => &["table_id"],
                Some(VALUE_SET) => &["table_id", "field", "value"],
                _ => &[],
            };
            for key in needed {
                match str_field(&filter, key) {
                    None => errors.push(fe(&format!("event_filter.{key}"), "required")),
                    Some(id) if *key == "table_id" && Uuid::parse_str(&id).is_err() => {
                        errors.push(fe("event_filter.table_id", "invalid"));
                    }
                    Some(_) => {}
                }
            }
            event_kind = kind;
            event_filter = filter;
        }
        Trigger::Webhook | Trigger::Manual => {}
    }
    let action_config = check_action(&mut errors, d.action, &d.action_config);
    let max_attempts = d.max_attempts.unwrap_or(2);
    if !(1..=5).contains(&max_attempts) {
        errors.push(fe("max_attempts", "out_of_range"));
    }
    if d.monthly_budget_micros.is_some_and(|b| b < 0) {
        errors.push(fe("monthly_budget_micros", "out_of_range"));
    }
    if !errors.is_empty() {
        return Err(Error::validation(errors));
    }
    Ok(Valid {
        name: name.unwrap_or_default(),
        description: text(d.description.as_deref(), 2000),
        goal: text(d.goal.as_deref(), 1000),
        workspace_id: d.workspace_id,
        trigger: d.trigger,
        schedule_kind,
        schedule,
        timezone,
        starts_at,
        ends_at,
        run_at: run_at_out,
        event_kind,
        event_filter,
        action: d.action,
        action_config,
        concurrency: d.concurrency,
        catch_up: d.catch_up,
        max_attempts,
        monthly_budget_micros: d.monthly_budget_micros,
    })
}

/// The next run of a valid definition strictly after `after` (schedule and once triggers).
pub fn next_run(v: &Valid, after: OffsetDateTime) -> Option<OffsetDateTime> {
    match v.trigger {
        Trigger::Once => v.run_at.filter(|t| *t > after),
        Trigger::Schedule => {
            let s = Schedule::parse(
                v.schedule_kind.as_deref()?,
                v.schedule.as_deref()?,
                &v.timezone,
                to_jiff(v.starts_at),
            )
            .ok()?;
            let from = after.max(v.starts_at - time::Duration::seconds(1));
            let next = from_jiff(s.next_after(to_jiff(from))?);
            v.ends_at.is_none_or(|e| next <= e).then_some(next)
        }
        _ => None,
    }
}

/// What a dry run shows: the next occurrences and what the action would do, without doing it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = AutomationPreview)]
pub struct Preview {
    /// RFC 3339 instants (UTC).
    pub next_runs: Vec<String>,
    /// The same, as wall-clock times in the automation's time zone (`YYYY-MM-DDTHH:MM`).
    pub next_runs_local: Vec<String>,
    pub timezone: String,
    /// What the action would do with these settings (e.g. the task title for the first run).
    #[schema(value_type = Object)]
    pub action: Value,
}

/// Dry run: validates, checks references in the caller's scope, lists the next occurrences.
pub async fn preview(tx: &mut Tx, d: &Definition, now: OffsetDateTime) -> Result<Preview, Error> {
    let tz = user_timezone(tx).await?;
    let mut v = validate(d, &tz, now)?;
    follow_table(tx, &mut v).await?;
    let ws = resolve_workspace(tx, v.workspace_id).await?;
    check_references(tx, ws, &v).await?;
    let zone = schedule::zone(&v.timezone).map_err(|_| Error::field("timezone", "invalid"))?;
    let mut next = Vec::new();
    let mut at = now;
    for _ in 0..5 {
        match next_run(&v, at) {
            Some(t) => {
                next.push(t);
                at = t;
            }
            None => break,
        }
    }
    let local = |t: &OffsetDateTime| {
        to_jiff(*t)
            .to_zoned_datetime(zone.clone())
            .datetime()
            .strftime("%Y-%m-%dT%H:%M")
            .to_string()
    };
    let first_local_date = next
        .first()
        .map(|t| to_jiff(*t).to_zoned_datetime(zone.clone()).date().to_string())
        .unwrap_or_else(|| to_jiff(now).to_zoned_datetime(zone.clone()).date().to_string());
    let action = match v.action {
        Action::CreateTask => json!({
            "title": render_title(v.action_config["title"].as_str().unwrap_or(""), &first_local_date),
            "due_in_days": v.action_config["due_in_days"],
        }),
        _ => v.action_config.clone(),
    };
    Ok(Preview {
        next_runs: next
            .iter()
            .map(|t| {
                t.format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_default()
            })
            .collect(),
        next_runs_local: next.iter().map(local).collect(),
        timezone: v.timezone,
        action,
    })
}

/// `{date}` in a task title becomes the run's local date.
pub fn render_title(template: &str, local_date: &str) -> String {
    template.replace("{date}", local_date)
}

pub(crate) async fn user_timezone(tx: &mut Tx) -> Result<String, Error> {
    sqlx::query_scalar("SELECT timezone FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// An automation that follows a table works in the workspace of this table, and keeps the column and the value as the
/// table writes them.
async fn follow_table(tx: &mut Tx, v: &mut Valid) -> Result<(), Error> {
    let value_set = match v.event_kind.as_deref() {
        Some(ROW_ADDED) => false,
        Some(VALUE_SET) => true,
        _ => return Ok(()),
    };
    let table = str_field(&v.event_filter, "table_id")
        .and_then(|id| Uuid::parse_str(&id).ok())
        .ok_or_else(|| Error::field("event_filter.table_id", "invalid"))?;
    let field = str_field(&v.event_filter, "field").unwrap_or_default();
    let value = str_field(&v.event_filter, "value").unwrap_or_default();
    let watched =
        bragnan_tables::watch::read(tx, table, value_set.then_some((field.as_str(), value.as_str()))).await?;
    v.workspace_id = Some(watched.workspace_id);
    v.event_filter = match watched.value {
        Some((field, value)) => json!({ "table_id": table, "field": field, "value": value }),
        None => json!({ "table_id": table }),
    };
    Ok(())
}

async fn resolve_workspace(tx: &mut Tx, ws: Option<Uuid>) -> Result<Uuid, Error> {
    let found: Option<Uuid> = match ws {
        Some(ws) => sqlx::query_scalar("SELECT id FROM workspaces WHERE id = $1 AND app_can_write(id)")
            .bind(ws)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?,
        None => sqlx::query_scalar(
            "SELECT w.id FROM workspaces w JOIN memberships m ON m.workspace_id = w.id
             WHERE m.user_id = app_user() AND w.kind = 'personal' ORDER BY w.created_at LIMIT 1",
        )
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?,
    };
    found.ok_or_else(|| Error::field("workspace_id", "invalid"))
}

/// The task list and labels of a `create_task` action must exist in the automation's workspace.
async fn check_references(tx: &mut Tx, ws: Uuid, v: &Valid) -> Result<(), Error> {
    if v.event_kind.as_deref() == Some(SERVICE_EVENT) {
        // A program is started for each call: it is not kept running to say what happens (ADR-0166).
        let there: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM mcp_servers
                            WHERE id = $1::uuid AND user_id = app_user() AND transport = 'http')",
        )
        .bind(v.event_filter["server_id"].as_str())
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !there {
            return Err(Error::field("event_filter.server_id", "invalid"));
        }
    }
    if care::for_space(&v.action_config) {
        let shared: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspaces WHERE id = $1 AND kind <> 'personal')",
        )
        .bind(ws)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !shared {
            return Err(Error::field("workspace_id", "personal"));
        }
    }
    if v.action != Action::CreateTask {
        return Ok(());
    }
    if let Some(list) = v.action_config["list_id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
    {
        let ok: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM task_lists WHERE id = $1 AND workspace_id = $2)",
        )
        .bind(list)
        .bind(ws)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !ok {
            return Err(Error::field("action_config.list_id", "invalid"));
        }
    }
    let labels: Vec<Uuid> = v.action_config["label_ids"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|l| l.as_str().and_then(|s| Uuid::parse_str(s).ok()))
                .collect()
        })
        .unwrap_or_default();
    if !labels.is_empty() {
        let n: i64 =
            sqlx::query_scalar("SELECT count(*) FROM task_labels WHERE id = ANY ($1) AND workspace_id = $2")
                .bind(&labels)
                .bind(ws)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_err)?;
        if n != labels.len() as i64 {
            return Err(Error::field("action_config.label_ids", "invalid"));
        }
    }
    Ok(())
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Automation>, Error> {
    let mut all: Vec<Automation> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automations a WHERE a.user_id = app_user() ORDER BY a.created_at DESC LIMIT 500"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    gather::stand(tx, &mut all, OffsetDateTime::now_utc()).await?;
    Ok(all)
}

/// A planned run, for the calendar.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = AutomationOccurrence)]
pub struct Occurrence {
    pub automation_id: Uuid,
    pub name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The longest period the calendar asks for (a month grid with its edges).
pub const CALENDAR_MAX_DAYS: i64 = 62;
/// Occurrences listed for one automation in a period: an every-minute schedule stays readable.
pub const CALENDAR_PER_AUTOMATION: usize = 100;

/// Planned runs of the caller's active automations between `from` and `to`, from `now` on
/// (past runs are in each automation's history). `true` when an automation had more than
/// [`CALENDAR_PER_AUTOMATION`] in the period.
pub async fn occurrences(
    tx: &mut Tx,
    from: OffsetDateTime,
    to: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<(Vec<Occurrence>, bool), Error> {
    if to <= from || to - from > time::Duration::days(CALENDAR_MAX_DAYS) {
        return Err(Error::field("to", "out_of_range"));
    }
    let start = from.max(now);
    let mut out = Vec::new();
    let mut truncated = false;
    for a in list(tx).await? {
        if a.status != Status::Active {
            continue;
        }
        let times: Vec<OffsetDateTime> = match a.trigger {
            Trigger::Once => a.run_at.filter(|t| *t >= start && *t < to).into_iter().collect(),
            Trigger::Schedule => {
                let (Some(kind), Some(expr)) = (a.schedule_kind.as_deref(), a.schedule.as_deref()) else {
                    continue;
                };
                let Ok(s) = Schedule::parse(kind, expr, &a.timezone, to_jiff(a.starts_at)) else {
                    continue;
                };
                let after = start.max(a.starts_at) - time::Duration::seconds(1);
                let mut times: Vec<OffsetDateTime> = s
                    .after(to_jiff(after), CALENDAR_PER_AUTOMATION + 1)
                    .into_iter()
                    .map(from_jiff)
                    .take_while(|t| *t < to && a.ends_at.is_none_or(|e| *t <= e))
                    .collect();
                if times.len() > CALENDAR_PER_AUTOMATION {
                    times.truncate(CALENDAR_PER_AUTOMATION);
                    truncated = true;
                }
                times
            }
            _ => continue,
        };
        out.extend(times.into_iter().map(|at| Occurrence {
            automation_id: a.id,
            name: a.name.clone(),
            at,
        }));
    }
    // What one of them put off to a time.
    let put_off: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT a.id, a.name, r.next_attempt_at FROM automation_runs r JOIN automations a ON a.id = r.automation_id
         WHERE a.user_id = app_user() AND a.status = 'active' AND r.trigger = $1 AND r.status = 'queued'
           AND r.next_attempt_at >= $2 AND r.next_attempt_at < $3",
    )
    .bind(later::TRIGGER)
    .bind(start)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    out.extend(put_off.into_iter().map(|(automation_id, name, at)| Occurrence {
        automation_id,
        name,
        at,
    }));
    out.sort_by_key(|o| o.at);
    Ok((out, truncated))
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Automation, Error> {
    let mut a: Automation = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automations a WHERE a.id = $1 AND a.user_id = app_user()"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    gather::stand(tx, std::slice::from_mut(&mut a), OffsetDateTime::now_utc()).await?;
    Ok(a)
}

/// What an automation is for (ADR-0068).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Automation,
    /// Sends its text at its time, once or on a repeat (see [`reminders`]).
    Reminder,
    /// A program that watches something and tells the person.
    Alert,
    /// What matters today, at the time the person chose (see [`brief`]).
    Brief,
    /// A text that stays up to date on a page (see [`kept`]).
    Page,
}

impl Purpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Purpose::Automation => "automation",
            Purpose::Reminder => "reminder",
            Purpose::Alert => "alert",
            Purpose::Brief => "brief",
            Purpose::Page => "page",
        }
    }
}

/// Begins, goes on or stops following the event of a connected service, as the automation now says. One that
/// follows the same event as before goes on from where it was, and what failed no longer counts.
async fn follow(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    const WANTED: &str = "a.status = 'active' AND a.trigger = 'event' AND a.event_kind = 'mcp.event'";
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM mcp_watches w USING automations a WHERE w.automation_id = $1 AND a.id = w.automation_id
           AND NOT ({WANTED} AND a.event_filter = jsonb_build_object(
                'server_id', w.server_id, 'event', w.event, 'arguments', w.arguments))"
    )))
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mcp_watches (id, automation_id, tenant_id, user_id, server_id, event, arguments)
         SELECT $2, a.id, a.tenant_id, a.user_id, s.id, a.event_filter->>'event', a.event_filter->'arguments'
         FROM automations a JOIN mcp_servers s ON s.id = (a.event_filter->>'server_id')::uuid
         WHERE a.id = $1 AND {WANTED}
         ON CONFLICT (automation_id) DO UPDATE
            SET id = EXCLUDED.id, schema = NULL, error = NULL, said = NULL, next_at = now()"
    )))
    .bind(id)
    .bind(Uuid::now_v7())
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// Creates an automation for the caller. `by_agent`: created by the agent after approval.
pub async fn create(
    tx: &mut Tx,
    d: &Definition,
    by_agent: bool,
    now: OffsetDateTime,
) -> Result<Automation, Error> {
    create_for(tx, d, by_agent, now, Purpose::Automation).await
}

/// [`create`] with a purpose.
pub async fn create_for(
    tx: &mut Tx,
    d: &Definition,
    by_agent: bool,
    now: OffsetDateTime,
    purpose: Purpose,
) -> Result<Automation, Error> {
    let tz = user_timezone(tx).await?;
    let mut v = validate(d, &tz, now)?;
    follow_table(tx, &mut v).await?;
    let ws = resolve_workspace(tx, v.workspace_id).await?;
    check_references(tx, ws, &v).await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM automations WHERE user_id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= 200 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "You have reached the limit of 200 automations.",
        ));
    }
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO automations (id, tenant_id, workspace_id, user_id, name, description, goal, trigger, schedule_kind,
            schedule, timezone, starts_at, ends_at, run_at, event_kind, event_filter, action, action_config, concurrency,
            catch_up, max_attempts, monthly_budget_micros, created_by_agent, next_run_at, purpose)
         VALUES ($1, app_tenant(), $2, app_user(), $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
                 $18, $19, $20, $21, $22, $23)",
    )
    .bind(id)
    .bind(ws)
    .bind(&v.name)
    .bind(&v.description)
    .bind(&v.goal)
    .bind(v.trigger)
    .bind(&v.schedule_kind)
    .bind(&v.schedule)
    .bind(&v.timezone)
    .bind(v.starts_at)
    .bind(v.ends_at)
    .bind(v.run_at)
    .bind(&v.event_kind)
    .bind(&v.event_filter)
    .bind(v.action)
    .bind(&v.action_config)
    .bind(v.concurrency)
    .bind(v.catch_up)
    .bind(v.max_attempts)
    .bind(v.monthly_budget_micros)
    .bind(by_agent)
    .bind(next_run(&v, now))
    .bind(purpose.as_str())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    follow(tx, id).await?;
    get(tx, id).await
}

/// Replaces the definition. The next run is computed again from now.
pub async fn update(tx: &mut Tx, id: Uuid, d: &Definition, now: OffsetDateTime) -> Result<Automation, Error> {
    let current = get(tx, id).await?;
    // A brief is changed by what the person ticks, never by its sentence; a text on a page, where it is, with its cap.
    if [Purpose::Brief, Purpose::Page]
        .iter()
        .any(|p| current.purpose == p.as_str())
    {
        return Err(Error::field("action", "invalid"));
    }
    replace(tx, current, d, now).await
}

pub(crate) async fn replace(
    tx: &mut Tx,
    current: Automation,
    d: &Definition,
    now: OffsetDateTime,
) -> Result<Automation, Error> {
    let id = current.id;
    seen(tx, id).await?;
    // A script automation stays one (its program is approved apart), and nothing becomes one here.
    if (current.action == Action::Script) != (d.action == Action::Script) {
        return Err(Error::field("action", "invalid"));
    }
    let tz = user_timezone(tx).await?;
    let mut v = validate(d, &tz, now)?;
    follow_table(tx, &mut v).await?;
    let ws = resolve_workspace(tx, v.workspace_id.or(Some(current.workspace_id))).await?;
    check_references(tx, ws, &v).await?;
    care::outdated(tx, id).await?;
    sqlx::query(
        "UPDATE automations SET workspace_id = $2, name = $3, description = $4, goal = $5, trigger = $6,
            schedule_kind = $7, schedule = $8, timezone = $9, starts_at = $10, ends_at = $11, run_at = $12,
            event_kind = $13, event_filter = $14, action = $15, action_config = $16, concurrency = $17,
            catch_up = $18, max_attempts = $19, monthly_budget_micros = $20,
            next_run_at = CASE WHEN status = 'active' THEN $21 ELSE NULL END, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(ws)
    .bind(&v.name)
    .bind(&v.description)
    .bind(&v.goal)
    .bind(v.trigger)
    .bind(&v.schedule_kind)
    .bind(&v.schedule)
    .bind(&v.timezone)
    .bind(v.starts_at)
    .bind(v.ends_at)
    .bind(v.run_at)
    .bind(&v.event_kind)
    .bind(&v.event_filter)
    .bind(v.action)
    .bind(&v.action_config)
    .bind(v.concurrency)
    .bind(v.catch_up)
    .bind(v.max_attempts)
    .bind(v.monthly_budget_micros)
    .bind(next_run(&v, now))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    follow(tx, id).await?;
    get(tx, id).await
}

pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    seen(tx, id).await?;
    bragnan_notify::follow::settled_about(tx, "automation.approval", id).await?;
    let r = sqlx::query("DELETE FROM automations WHERE id = $1 AND user_id = app_user()")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if r.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

/// What an automation is now, as it would be defined.
pub fn definition_of(a: &Automation) -> Definition {
    let fmt = |t: OffsetDateTime| t.format(&time::format_description::well_known::Rfc3339).ok();
    Definition {
        name: a.name.clone(),
        description: a.description.clone(),
        goal: a.goal.clone(),
        workspace_id: Some(a.workspace_id),
        trigger: a.trigger,
        schedule_kind: a.schedule_kind.clone(),
        schedule: a.schedule.clone(),
        timezone: Some(a.timezone.clone()),
        starts_at: fmt(a.starts_at),
        ends_at: a.ends_at.and_then(fmt),
        run_at: a.run_at.and_then(fmt),
        event_kind: a.event_kind.clone(),
        event_filter: Some(a.event_filter.clone()),
        action: a.action,
        action_config: a.action_config.clone(),
        concurrency: a.concurrency,
        catch_up: a.catch_up,
        max_attempts: Some(a.max_attempts),
        monthly_budget_micros: a.monthly_budget_micros,
    }
}

/// Whoever changes an automation has seen it: what they were told about it is read.
async fn seen(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    bragnan_notify::follow::opened(tx, "automation", Some(&id.to_string()))
        .await
        .map(|_| ())
}

/// How the person wants its work done ([`care::rules`]); nothing takes the rules away. Only for one that runs a program: the
/// request of any other says it.
pub async fn set_rules(tx: &mut Tx, id: Uuid, rules: Option<&str>) -> Result<Automation, Error> {
    let rules = rules.map(str::trim).filter(|r| !r.is_empty());
    if let Some(code) = rules.and_then(wrong_rules) {
        return Err(Error::field("rules", code));
    }
    if get(tx, id).await?.action != Action::Script {
        return Err(Error::field("rules", "invalid"));
    }
    let changed = sqlx::query(
        "UPDATE automations SET action_config = CASE WHEN $2::text IS NULL THEN action_config - 'rules'
                ELSE action_config || jsonb_build_object('rules', $2::text) END, updated_at = now()
         WHERE id = $1 AND user_id = app_user()",
    )
    .bind(id)
    .bind(rules)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if changed.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    get(tx, id).await
}

/// Whether its requests go on past the limits the instance sets for one request ([`care::past_limits`]).
pub async fn set_past_limits(tx: &mut Tx, id: Uuid, on: bool) -> Result<Automation, Error> {
    let changed = sqlx::query(
        "UPDATE automations SET action_config = CASE WHEN $2 THEN action_config - 'past_limits'
                ELSE action_config || '{\"past_limits\": false}' END, updated_at = now()
         WHERE id = $1 AND user_id = app_user()",
    )
    .bind(id)
    .bind(on)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if changed.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    get(tx, id).await
}

/// Pauses: nothing runs, queued runs are cancelled. Resuming computes the next run from now
/// (missed occurrences while paused are not caught up).
pub async fn set_paused(
    tx: &mut Tx,
    id: Uuid,
    paused: bool,
    now: OffsetDateTime,
) -> Result<Automation, Error> {
    seen(tx, id).await?;
    let a = get(tx, id).await?;
    let next = if paused {
        None
    } else {
        // A one-time run in the past cannot be resumed.
        let tz = user_timezone(tx).await?;
        let mut d = definition_of(&a);
        if a.trigger == Trigger::Once && a.run_at.is_some_and(|t| t <= now) {
            d.run_at = None;
        }
        let v = validate(&d, &tz, now)?;
        next_run(&v, now)
    };
    sqlx::query(
        "UPDATE automations SET status = $2::automation_status, next_run_at = $3, gave_up = false, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(if paused { "paused" } else { "active" })
    .bind(next)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if paused {
        sqlx::query(
            "UPDATE automation_runs SET status = 'cancelled', error_code = 'paused', finished_at = now()
             WHERE automation_id = $1 AND status = 'queued'",
        )
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    // What happened in a service meanwhile is not caught up either.
    sqlx::query("DELETE FROM mcp_watches WHERE automation_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    follow(tx, id).await?;
    get(tx, id).await
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct AutomationRun {
    pub id: Uuid,
    pub automation_id: Uuid,
    pub trigger: String,
    #[serde(with = "time::serde::rfc3339")]
    pub scheduled_for: OffsetDateTime,
    pub status: RunStatus,
    pub attempt: i16,
    pub run_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub notification_id: Option<Uuid>,
    pub cost_micros: i64,
    pub error_code: Option<String>,
    /// Script runs (ADR-0066): the program's version, how it ended (`nothing`, `notify`, `wake`)
    /// and what it printed (cut). `with_brief`: the morning brief did it and told it (ADR-0250).
    pub script_version: Option<i32>,
    pub ending: Option<String>,
    pub log: Option<String>,
    /// What its program did in Bragnan by itself (ADR-0290): the request that shows it.
    pub used_run_id: Option<Uuid>,
    /// What the assistant put off (ADR-0282): what is left to do then, in its words.
    pub note: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const RUN_COLUMNS: &str =
    "id, automation_id, trigger, CASE WHEN trigger = 'later' THEN next_attempt_at ELSE scheduled_for END AS scheduled_for, status, attempt, run_id, task_id, notification_id,
    cost_micros, error_code, script_version, ending, log, used_run_id,
    CASE WHEN trigger = 'later' THEN input->'finish'->>'note' END AS note, started_at, finished_at, created_at";

/// History, newest first.
pub async fn runs(tx: &mut Tx, automation_id: Uuid, limit: i64) -> Result<Vec<AutomationRun>, Error> {
    get(tx, automation_id).await?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM automation_runs WHERE automation_id = $1 AND error_code IS DISTINCT FROM '{}'
         ORDER BY created_at DESC LIMIT $2",
        later::REPLACED
    )))
    .bind(automation_id)
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// One run of the caller.
pub async fn get_run(tx: &mut Tx, id: Uuid) -> Result<AutomationRun, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM automation_runs WHERE id = $1 AND user_id = app_user()"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Queues a run now (the "Run now" button, or a retry of a finished run).
pub async fn run_now(
    tx: &mut Tx,
    automation_id: Uuid,
    trigger: &str,
    now: OffsetDateTime,
) -> Result<AutomationRun, Error> {
    let a = get(tx, automation_id).await?;
    if a.status == Status::Paused {
        return Err(Error::new(ErrorKind::Conflict, "This automation is paused."));
    }
    if a.action == Action::Script && a.script_version.is_none() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This automation waits for your approval of its program.",
        ));
    }
    // One manual run per automation and second: a double click does not run twice.
    begin(
        tx,
        automation_id,
        trigger,
        now,
        &format!("{trigger}:{}", now.unix_timestamp()),
    )
    .await
}

/// Puts a run in the queue, to start at once. `dedup`: there is one of each.
async fn begin(
    tx: &mut Tx,
    automation_id: Uuid,
    trigger: &str,
    now: OffsetDateTime,
    dedup: &str,
) -> Result<AutomationRun, Error> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, next_attempt_at, dedup_key)
         VALUES ($1, app_tenant(), $2, app_user(), $3, $4, $4, $5)",
    )
    .bind(id)
    .bind(automation_id)
    .bind(trigger)
    .bind(now)
    .bind(dedup)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_run(tx, id).await
}

/// Retries a failed, skipped or cancelled run (a new run, linked by its trigger).
pub async fn retry(tx: &mut Tx, run_id: Uuid, now: OffsetDateTime) -> Result<AutomationRun, Error> {
    let r = get_run(tx, run_id).await?;
    if !matches!(
        r.status,
        RunStatus::Failed | RunStatus::Skipped | RunStatus::Cancelled
    ) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only a failed, skipped or cancelled run can be retried.",
        ));
    }
    if get(tx, r.automation_id).await?.status != Status::Paused
        && let Some(again) = later::again(tx, &r, now).await?
    {
        return Ok(again);
    }
    run_now(tx, r.automation_id, "retry", now).await
}

/// Cancels a queued run, or asks the agent run of a running one to stop (the engine records the
/// outcome when it stops).
pub async fn cancel(tx: &mut Tx, run_id: Uuid) -> Result<AutomationRun, Error> {
    let r = get_run(tx, run_id).await?;
    match r.status {
        RunStatus::Queued => {
            sqlx::query(
                "UPDATE automation_runs SET status = 'cancelled', error_code = 'cancelled', finished_at = now() WHERE id = $1",
            )
            .bind(run_id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        }
        RunStatus::Running => {
            if let Some(agent_run) = r.run_id {
                sqlx::query("UPDATE runs SET cancel_requested = true WHERE id = $1 AND status NOT IN ('succeeded', 'failed', 'cancelled')")
                    .bind(agent_run)
                    .execute(&mut **tx)
                    .await
                    .map_err(db_err)?;
            }
        }
        _ => return Err(Error::new(ErrorKind::Conflict, "This run has already finished.")),
    }
    get_run(tx, run_id).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::macros::datetime;

    fn def(trigger: Trigger, action: Action, cfg: Value) -> Definition {
        Definition {
            name: "Weekly review".into(),
            description: None,
            goal: None,
            workspace_id: None,
            trigger,
            schedule_kind: Some("rrule".into()),
            schedule: Some("FREQ=WEEKLY;BYDAY=FR;BYHOUR=17;BYMINUTE=0".into()),
            timezone: None,
            starts_at: None,
            ends_at: None,
            run_at: None,
            event_kind: None,
            event_filter: None,
            action,
            action_config: cfg,
            concurrency: Concurrency::Skip,
            catch_up: CatchUp::Latest,
            max_attempts: None,
            monthly_budget_micros: None,
        }
    }

    fn codes(e: Error) -> Vec<(String, String)> {
        e.fields.into_iter().map(|f| (f.field, f.code)).collect()
    }

    #[test]
    fn validation_reports_every_problem() {
        let now = datetime!(2027-01-04 10:00 UTC);
        let v = validate(
            &def(
                Trigger::Schedule,
                Action::CreateTask,
                json!({"title": "Review {date}"}),
            ),
            "Europe/Paris",
            now,
        )
        .unwrap();
        assert_eq!(v.timezone, "Europe/Paris");
        assert_eq!(next_run(&v, now), Some(datetime!(2027-01-08 16:00 UTC)));

        let mut d = def(Trigger::Once, Action::AgentRun, json!({}));
        d.run_at = Some("2026-01-01T00:00:00Z".into());
        d.max_attempts = Some(9);
        d.timezone = Some("Nowhere/Land".into());
        let mut got = codes(validate(&d, "UTC", now).unwrap_err());
        got.sort();
        assert_eq!(
            got,
            vec![
                ("action_config.prompt".into(), "required".into()),
                ("max_attempts".into(), "out_of_range".into()),
                ("run_at".into(), "past".into()),
                ("timezone".into(), "invalid".into()),
            ]
        );
        let mut d = def(
            Trigger::Event,
            Action::Notify,
            json!({"title": "Done", "priority": "loud"}),
        );
        d.event_kind = Some("task.exploded".into());
        d.event_filter = Some(json!({"title": "x"}));
        let got = codes(validate(&d, "UTC", now).unwrap_err());
        assert!(got.contains(&("event_kind".into(), "invalid".into())));
        assert!(got.contains(&("event_filter".into(), "invalid".into())));
        assert!(got.contains(&("action_config.priority".into(), "invalid".into())));

        let mut d = def(Trigger::Schedule, Action::Notify, json!({"title": "x"}));
        d.schedule_kind = Some("cron".into());
        d.schedule = Some("0 0 30 2 *".into());
        assert_eq!(
            codes(validate(&d, "UTC", now).unwrap_err()),
            vec![("schedule".into(), "never".into())]
        );
        d.schedule = Some("0 9 * * *".into());
        d.ends_at = Some("2027-01-04T09:30:00Z".into());
        d.starts_at = Some("2027-01-01T00:00:00Z".into());
        let v = validate(&d, "UTC", now).unwrap();
        assert_eq!(next_run(&v, now), None, "ended");
    }

    #[test]
    fn the_runs_that_are_counted_are_of_the_days_that_are_said() {
        assert!(COLUMNS.contains(&format!("make_interval(days => {COUNTED_DAYS})")));
    }

    #[test]
    fn titles_take_the_local_date() {
        assert_eq!(
            render_title("Weekly review {date}", "2027-01-08"),
            "Weekly review 2027-01-08"
        );
    }
}
