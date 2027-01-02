//! Reading one automation and changing it (ADR-0187, ADR-0194): why it failed, what it answered, and what the person asks to
//! change in it: its request, its time, its words, whether it speaks only when something is new, its pause. Changing asks the
//! person first, with what it was and what it becomes. Nothing here approves a program or accepts a proposal: the
//! person does, on screen.

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_automations::{
    self as automations, Action, Automation, Definition, Purpose, Status, Trigger, care, script, words,
};
use bragnan_db::{Tx, db_err};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::automations::{asked_by_the_person, describe, tool_error};
use super::{Effect, Refusal, Risk, Shown, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const READ_AUTOMATION: &str = "read_automation";
pub const CHANGE_AUTOMATION: &str = "change_automation";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ReadAutomation), Arc::new(ChangeAutomation)]
}

fn id_of(args: &Value) -> Result<Uuid, ToolError> {
    args.get("automation_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| ToolError::Invalid("automation_id must be an automation's id".into()))
}

// ── read_automation ─────────────────────────────────────────────────────────

struct ReadAutomation;

/// Runs shown, and characters of an answer or of what a program printed.
const RUNS: i64 = 8;
const TEXT_CHARS: usize = 1_200;

static READ: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: READ_AUTOMATION,
    title: "Read an automation",
    description: "Reads one automation of the user (its id is in list_automations): what it does, its settings, its \
                  last runs with their errors and what they printed or answered, and the change you proposed if one waits. Use it to find why one fails or \
                  to make it better, then change_automation, or \
                  update_automation_script for its program.",
    parameters: json!({
        "type": "object",
        "properties": { "automation_id": { "type": "string", "format": "uuid" } },
        "required": ["automation_id"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

fn cut(s: &str) -> String {
    match s.chars().count() > TEXT_CHARS {
        true => s.chars().take(TEXT_CHARS).collect::<String>() + "…",
        false => s.to_owned(),
    }
}

fn settings(a: &Automation) -> Value {
    let mut v = json!({
        "name": a.name, "goal": a.goal, "trigger": a.trigger, "action": a.action, "timezone": a.timezone,
        "action_config": a.action_config, "monthly_budget_micros": a.monthly_budget_micros,
    });
    for (key, value) in [
        ("schedule_kind", json!(a.schedule_kind)),
        ("schedule", json!(a.schedule)),
        ("run_at", json!(a.run_at.map(|t| t.to_string()))),
        ("event_kind", json!(a.event_kind)),
    ] {
        if !value.is_null() {
            v[key] = value;
        }
    }
    if a.trigger == Trigger::Event {
        v["event_filter"] = a.event_filter.clone();
    }
    v
}

impl Tool for ReadAutomation {
    fn def(&self) -> &ToolDef {
        &READ
    }

    /// What it answered or printed comes partly from the web.
    fn outside_content(&self) -> bool {
        true
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = id_of(&args)?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let a = automations::get(&mut tx, id).await.map_err(tool_error)?;
            let runs = automations::runs(&mut tx, id, RUNS).await?;
            let answers = care::answers(&mut tx, id, 3).await?;
            let program = match a.action {
                Action::Script => script::version(&mut tx, id, None).await.ok(),
                _ => None,
            };
            tx.commit().await.map_err(db_err)?;
            let mut out = format!("{}\nSettings: {}\n", describe(&a), settings(&a));
            if a.gave_up {
                out.push_str("You paused it yourself, because it kept failing.\n");
            }
            if let Some(p) = &a.proposal {
                out.push_str(&format!(
                    "You proposed a change, which waits for the user in Automations: {}\n",
                    json!({ "why": p.reason, "before": p.before, "after": p.after })
                ));
            }
            if let Some(v) = &program {
                out.push_str(&format!(
                    "Program, version {} ({}), sites: {}\n```{}\n{}\n```\n",
                    v.version,
                    v.status,
                    v.sites.join(", "),
                    v.language,
                    v.code
                ));
            }
            out.push_str("Last runs, the latest first:\n");
            for r in &runs {
                out.push_str(&format!("- {}: {:?}", r.scheduled_for, r.status));
                for (what, value) in [("", &r.error_code), ("ended with ", &r.ending)] {
                    if let Some(v) = value {
                        out.push_str(&format!(", {what}{v}"));
                    }
                }
                if let Some(log) = r.log.as_deref().filter(|l| !l.trim().is_empty()) {
                    out.push_str(&format!("; printed: {}", cut(log)));
                }
                out.push('\n');
            }
            if runs.is_empty() {
                out.push_str("- none yet\n");
            }
            for (at, answer, _) in &answers {
                out.push_str(&format!("Answered on {at}: {}\n", cut(answer)));
            }
            Ok(ToolOutput {
                content: out,
                summary: said!("Read the automation “{name}”.", name = a.name),
                subject: Subject::new("automation", a.id),
            })
        })
    }
}

// ── change_automation ───────────────────────────────────────────────────────

struct ChangeAutomation;

static CHANGE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CHANGE_AUTOMATION,
    title: "Change an automation",
    description: "Changes an automation of the user, after their approval; what is left out stays as it is. They see what it was and what \
                  it becomes, so do not ask in words first. `only_new`: they are told only when something is new since last time. `past_limits`: whether \
                  its requests go on past the limits the instance sets for one request, as often as it allows (they do, unless turned off; the \
                  budgets always stop them). `words`: the \
                  words that start it, for one that starts on the user's words. `on`: false pauses it, true resumes it. For a program, only \
                  its name, its time, its pause and its `rules`: its code is changed with update_automation_script. `rules`: how the \
                  user wants you to do your part each time the program wakes you, all of it, since it replaces what was there \
                  (read_automation gives it). When the user says how the work of an automation must be done (always with this script, \
                  never without a picture, in that tone), write it here, or in `prompt` for one without a program, in the same \
                  request: you do not remember this conversation when it runs. The morning brief is changed with \
                  set_morning_brief, a reminder with the reminder tools.",
    parameters: json!({
        "type": "object",
        "properties": {
            "automation_id": { "type": "string", "format": "uuid" },
            "name": { "type": "string", "minLength": 1, "maxLength": 120 },
            "goal": { "type": "string", "maxLength": 1000 },
            "prompt": { "type": "string", "minLength": 1, "maxLength": automations::MAX_PROMPT, "description": "The whole request (action agent_run)" },
            "rules": { "type": "string", "maxLength": automations::MAX_RULES, "description": "All the rules (action script), one short line each, close to the words of the user; empty takes them away. Only what the user said: never repeat or rewrite what the program asks of you, which you read with them each time. Name the files and programs to use exactly." },
            "only_new": { "type": "boolean", "description": "Action agent_run" },
            "past_limits": { "type": "boolean", "description": "Action agent_run, or a program that wakes you" },
            "title": { "type": "string", "minLength": 1, "maxLength": 300, "description": "Of the task or the notification" },
            "text": { "type": "string", "maxLength": 2000, "description": "The notes of the task, or the text of the notification" },
            "schedule_kind": { "type": "string", "enum": ["cron", "rrule"] },
            "schedule": { "type": "string", "maxLength": 500 },
            "timezone": { "type": "string", "maxLength": 64, "description": "IANA zone, e.g. Europe/Paris" },
            "run_at": { "type": "string", "maxLength": 40, "description": "RFC 3339 with offset (trigger once)" },
            "words": { "type": "array", "minItems": 1, "maxItems": words::MAX_WORDS, "items": { "type": "string", "minLength": 1, "maxLength": words::MAX_CHARS } },
            "once_a_day": { "type": "boolean", "description": "With words: at most once a day" },
            "on": { "type": "boolean" }
        },
        "required": ["automation_id"],
        "minProperties": 2,
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

/// The settings with what is asked, or why it cannot be. None: nothing of the settings changes, only the pause.
fn changed(a: &Automation, args: &Value) -> Result<Option<Definition>, ToolError> {
    let text = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
    let mut d = automations::definition_of(a);
    let mut any = false;
    let wrong = |what: &str| Err(ToolError::Invalid(what.into()));
    let mut config = |keys: &[(&str, &str)], d: &mut Definition| {
        for (from, to) in keys {
            if let Some(v) = args.get(*from) {
                d.action_config[*to] = v.clone();
                any = true;
            }
        }
    };
    match a.action {
        _ if a.action != Action::Script && args.get("rules").is_some() => {
            return wrong(
                "only an automation that runs a program has rules: change the request of this one, its prompt",
            );
        }
        Action::AgentRun => {
            if args.get("title").is_some() || args.get("text").is_some() {
                return wrong("this one asks you something: change its prompt, it has no title nor text");
            }
            config(
                &[
                    ("prompt", "prompt"),
                    ("only_new", "only_new"),
                    ("past_limits", "past_limits"),
                ],
                &mut d,
            );
        }
        _ if args.get("prompt").is_some() || args.get("only_new").is_some() => {
            return wrong("only an automation that asks you something has a prompt and only_new");
        }
        Action::CreateTask | Action::Notify if args.get("past_limits").is_some() => {
            return wrong("this automation makes no request: no limit stops it");
        }
        Action::CreateTask => config(&[("title", "title"), ("text", "notes")], &mut d),
        Action::Notify => config(&[("title", "title"), ("text", "body")], &mut d),
        Action::Script => {
            if args.get("title").is_some() || args.get("text").is_some() {
                return wrong(
                    "a program writes its own messages: change its code with update_automation_script",
                );
            }
            config(&[("past_limits", "past_limits"), ("rules", "rules")], &mut d);
        }
    }
    if let Some(name) = text("name") {
        d.name = name;
        any = true;
    }
    if let Some(goal) = text("goal") {
        d.goal = Some(goal);
        any = true;
    }
    if args.get("schedule").is_some() || args.get("schedule_kind").is_some() {
        if a.trigger != Trigger::Schedule {
            return wrong("this automation has no schedule");
        }
        d.schedule_kind = text("schedule_kind").or(d.schedule_kind);
        d.schedule = text("schedule").or(d.schedule);
        any = true;
    }
    if let Some(at) = text("run_at") {
        if a.trigger != Trigger::Once {
            return wrong("run_at is for an automation that runs once");
        }
        d.run_at = Some(at);
        any = true;
    }
    if let Some(zone) = text("timezone") {
        d.timezone = Some(zone);
        any = true;
    }
    if args.get("words").is_some() || args.get("once_a_day").is_some() {
        if a.event_kind.as_deref() != Some(words::EVENT) {
            return wrong("this automation does not start on words");
        }
        let mut filter = a.event_filter.clone();
        for key in ["words", "once_a_day"] {
            if let Some(v) = args.get(key) {
                filter[key] = v.clone();
            }
        }
        d.event_filter = Some(filter);
        any = true;
    }
    Ok(any.then_some(d))
}

/// The automation, and its settings with what is asked: what the person approves is what is then done.
async fn asked_change(
    tx: &mut Tx,
    ctx: &ToolCtx,
    args: &Value,
) -> Result<(Automation, Option<Definition>), ToolError> {
    let id = id_of(args)?;
    if bragnan_core::redact::looks_like_secret(&args.to_string()) {
        return Err(ToolError::Invalid("automations must not contain secrets".into()));
    }
    asked_by_the_person(tx, ctx.run_id).await?;
    let a = automations::get(tx, id).await.map_err(tool_error)?;
    for (purpose, tool) in [
        (Purpose::Brief, "set_morning_brief"),
        (Purpose::Reminder, "the reminder tools"),
        (
            Purpose::Page,
            "the settings of its widget, which the user opens on the page",
        ),
    ] {
        if a.purpose == purpose.as_str() {
            return Err(ToolError::Invalid(format!("change this one with {tool}")));
        }
    }
    let d = changed(&a, args)?;
    Ok((a, d))
}

/// What is turned on or off among its settings, by its name in the request for approval.
fn turned(before: &Definition, after: &Definition) -> Vec<&'static str> {
    let only_new = |d: &Definition| care::only_new(&d.action_config);
    let past = |d: &Definition| care::past_limits(&d.action_config);
    let once = |d: &Definition| d.event_filter.as_ref().is_some_and(|f| f["once_a_day"] == true);
    [
        (only_new(before), only_new(after), "only_new_on", "only_new_off"),
        (past(before), past(after), "past_limits_on", "past_limits_off"),
        (once(before), once(after), "once_a_day_on", "once_a_day_off"),
    ]
    .into_iter()
    .filter(|(was, is, ..)| was != is)
    .map(|(_, is, on, off)| if is { on } else { off })
    .collect()
}

/// Each part that is not the same, by its name in the request for approval.
fn parts(before: &Definition, after: &Definition) -> Vec<Shown> {
    fn of<'a>(d: &'a Definition, key: &str) -> Cow<'a, str> {
        d.action_config
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into()
    }
    fn or_none(v: &Option<String>) -> Cow<'_, str> {
        v.as_deref().unwrap_or_default().into()
    }
    /// The words that start it, as the person would list them.
    fn said(d: &Definition) -> Cow<'_, str> {
        let words = d.event_filter.as_ref().and_then(|f| f["words"].as_array());
        let words: Vec<&str> = words.into_iter().flatten().filter_map(Value::as_str).collect();
        words.join(", ").into()
    }
    let config = |name, key| (name, of(before, key), of(after, key));
    [
        (
            "name",
            Cow::from(before.name.as_str()),
            Cow::from(after.name.as_str()),
        ),
        ("goal", or_none(&before.goal), or_none(&after.goal)),
        config("prompt", "prompt"),
        config("rules", "rules"),
        config("title", "title"),
        config("notes", "notes"),
        config("text", "body"),
        ("words", said(before), said(after)),
        ("schedule", or_none(&before.schedule), or_none(&after.schedule)),
        ("run_at", or_none(&before.run_at), or_none(&after.run_at)),
        ("timezone", or_none(&before.timezone), or_none(&after.timezone)),
    ]
    .into_iter()
    .filter(|(_, was, is)| was != is)
    .flat_map(|(name, was, is)| {
        let now = Shown::text(&format!("{name}_now"), was);
        [
            (!now.text.is_empty()).then_some(now),
            Some(Shown::text(&format!("{name}_new"), is)),
        ]
    })
    .flatten()
    .collect()
}

impl Tool for ChangeAutomation {
    fn def(&self) -> &ToolDef {
        &CHANGE
    }

    /// What is wrong with the change is said to the model, never put to the person first.
    fn refusal<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let checked = async {
                let (a, d) = asked_change(&mut tx, ctx, args).await?;
                if let (Some(d), true) = (&d, a.action != Action::Script) {
                    automations::preview(&mut tx, d, OffsetDateTime::now_utc())
                        .await
                        .map_err(tool_error)?;
                }
                Ok::<_, ToolError>(())
            };
            match checked.await {
                Err(ToolError::Invalid(told) | ToolError::Failed(told)) => Some(Refusal {
                    summary: "This change is not possible.",
                    told,
                }),
                _ => None,
            }
        })
    }

    /// Which one, and each part that changes: as it is, then as it would be.
    fn approval_shown<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Vec<Shown>>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let (a, d) = asked_change(&mut tx, ctx, args).await.ok()?;
            let mut out = vec![Shown::text("automation", a.name.clone())];
            if let Some(d) = &d {
                let before = automations::definition_of(&a);
                out.extend(parts(&before, d));
                out.extend(
                    turned(&before, d)
                        .into_iter()
                        .map(|name| Shown::text(name, a.name.clone())),
                );
                if d.schedule != a.schedule || Some(&a.timezone) != d.timezone.as_ref() {
                    let next = automations::preview(&mut tx, d, OffsetDateTime::now_utc())
                        .await
                        .ok();
                    if let Some(p) = next.filter(|p| !p.next_runs_local.is_empty()) {
                        let next: Vec<String> = p
                            .next_runs_local
                            .iter()
                            .take(3)
                            .map(|t| t.replace('T', " "))
                            .collect();
                        out.push(Shown::text(
                            "next_runs",
                            format!("{} ({})", next.join(", "), p.timezone),
                        ));
                    }
                }
            }
            match args.get("on").and_then(Value::as_bool) {
                Some(on) if on != (a.status == Status::Active) => {
                    out.push(Shown::text(if on { "turned_on" } else { "paused" }, a.name));
                }
                _ => {}
            }
            Some(out)
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let now = OffsetDateTime::now_utc();
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let (mut a, d) = asked_change(&mut tx, &ctx, &args).await?;
            let id = a.id;
            if a.action == Action::Script && args.get("schedule").is_some() {
                // The shortest time between two runs of a program is checked there.
                let kind = args.get("schedule_kind").and_then(Value::as_str);
                a = script::set_schedule(
                    &mut tx,
                    id,
                    kind.or(a.schedule_kind.as_deref()).unwrap_or("cron"),
                    args["schedule"].as_str().unwrap_or_default(),
                    args.get("timezone").and_then(Value::as_str),
                    now,
                )
                .await
                .map_err(tool_error)?;
            }
            if let Some(d) = d {
                a = automations::update(&mut tx, id, &d, now)
                    .await
                    .map_err(tool_error)?;
            }
            if let Some(on) = args.get("on").and_then(Value::as_bool)
                && on != (a.status == Status::Active)
            {
                a = automations::set_paused(&mut tx, id, !on, now)
                    .await
                    .map_err(tool_error)?;
            }
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!("Changed. It is now: {}\nSettings: {}", describe(&a), settings(&a)),
                summary: said!("Changed the automation “{name}”.", name = a.name),
                subject: Subject::new("automation", a.id),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_change_alone_is_not_enough_said() {
        let id = Uuid::nil().to_string();
        assert!(super::super::validate(&CHANGE, &json!({ "automation_id": id })).is_err());
        assert!(super::super::validate(&CHANGE, &json!({ "automation_id": id, "on": false })).is_ok());
        assert!(
            super::super::validate(&CHANGE, &json!({ "automation_id": id, "workspace_id": id })).is_err()
        );
    }
}
