//! What the other agent kept beside its conversations, its memory and its files: what it ran by itself,
//! its tasks and its projects (ADR-0135). Read here into what Bragnan has for each, written by the import.
//!
//! What was run by itself arrives paused: the other agent may still be running it.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::conv::sqlite;
use super::text;

/// When something ran by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    Cron(String),
    /// An RFC 5545 rule, counted from a moment.
    Rule {
        rule: String,
        from: OffsetDateTime,
    },
    Once(OffsetDateTime),
    /// A rhythm that is not kept here: it is started by hand until the person gives it one.
    ByHand,
}

#[derive(Debug, Clone)]
pub struct Automation {
    /// How the other agent names it.
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    pub prompt: String,
    pub when: When,
    /// The rhythm in the other agent's words.
    pub rhythm: String,
    pub timezone: Option<String>,
    /// It was running there.
    pub was_on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Todo,
    InProgress,
    Done,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct Task {
    pub key: String,
    pub title: String,
    pub notes: String,
    pub state: State,
    /// From 0 (none) to 4, as here.
    pub priority: i16,
    /// What has to be done before it.
    pub after: Vec<String>,
    /// Its files, where the other agent had them.
    pub files: Vec<String>,
}

/// A project or a board, with its tasks.
#[derive(Debug, Clone, Default)]
pub struct Project {
    pub key: String,
    pub name: String,
    pub description: String,
    pub archived: bool,
    pub tasks: Vec<Task>,
}

/// A program the other agent ran by itself, without a model.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportProgram)]
pub struct Program {
    pub name: String,
    /// The file or the command it ran, in the other agent's words.
    pub command: String,
    /// The rhythm in the other agent's words.
    pub rhythm: String,
    /// It was running there.
    pub was_on: bool,
}

/// One file of them.
#[derive(Debug, Clone, Default)]
pub struct Store {
    pub automations: Vec<Automation>,
    /// Programs run without the assistant: their file goes to Files, and Bragnan writes them again as programs of its
    /// own (ADR-0233).
    pub programs: Vec<Program>,
    pub projects: Vec<Project>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `cron/jobs.json` of Hermes.
    HermesJobs,
    /// `kanban.db` and `kanban/boards/<name>/…`.
    HermesTasks,
    /// `projects.db`.
    HermesProjects,
    /// `cron/jobs.json` of OpenClaw, before its database.
    OpenclawJobs,
    /// `state/openclaw.sqlite`.
    OpenclawDb,
    /// `cron/jobs.db` of ZeroClaw.
    ZeroclawJobs,
    /// The routines in `openbot-transfer.json`.
    OpenbotRoutines,
    /// `scheduled_jobs` of AnythingLLM.
    AnythingllmJobs,
}

pub fn read(kind: Kind, path: &Path) -> Result<Store, String> {
    let json = || -> Result<Value, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&raw)
            .ok()
            .or_else(|| text::json5(&raw))
            .ok_or_else(|| "not JSON".to_owned())
    };
    match kind {
        Kind::HermesJobs => Ok(jobs(&json()?, hermes_job)),
        Kind::OpenclawJobs => Ok(jobs(&json()?, openclaw_job)),
        Kind::HermesTasks => hermes_tasks(path),
        Kind::HermesProjects => hermes_projects(path),
        Kind::OpenclawDb => openclaw_db(path),
        Kind::ZeroclawJobs => zeroclaw_jobs(path),
        Kind::AnythingllmJobs => anythingllm_jobs(path),
        Kind::OpenbotRoutines => Ok(openbot_routines(&json()?)),
    }
}

// ── What it ran by itself ───────────────────────────────────────────────────

enum Job {
    Prompt(Automation),
    Program(Program),
}

fn jobs(v: &Value, one: fn(&Value) -> Option<Job>) -> Store {
    let mut out = Store::default();
    let list = v.get("jobs").unwrap_or(v);
    let each: Vec<&Value> = match list {
        Value::Array(a) => a.iter().collect(),
        Value::Object(o) => o.values().collect(),
        _ => Vec::new(),
    };
    for j in each {
        match one(j) {
            Some(Job::Prompt(a)) => out.automations.push(a),
            Some(Job::Program(p)) => out.programs.push(p),
            None => {}
        }
    }
    out
}

fn words<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn moment(v: Option<&Value>) -> Option<OffsetDateTime> {
    match v? {
        Value::String(s) => OffsetDateTime::parse(s.trim(), &Rfc3339).ok(),
        Value::Number(n) => epoch(n.as_f64()?),
        _ => None,
    }
}

/// Seconds since 1970, or milliseconds when they are too many to be seconds.
fn epoch(n: f64) -> Option<OffsetDateTime> {
    let seconds = if n.abs() > 1e11 { n / 1000.0 } else { n };
    OffsetDateTime::from_unix_timestamp(seconds as i64).ok()
}

/// A rhythm in minutes, when one of ours says exactly the same.
fn every(minutes: i64, from: Option<OffsetDateTime>) -> When {
    let from = from.unwrap_or_else(OffsetDateTime::now_utc);
    match minutes {
        m if m > 0 && m < 60 && 60 % m == 0 => When::Cron(if m == 1 {
            "* * * * *".into()
        } else {
            format!("*/{m} * * * *")
        }),
        m if m > 0 && m % 1440 == 0 => When::Rule {
            rule: format!("FREQ=DAILY;INTERVAL={}", m / 1440),
            from,
        },
        m if m > 0 && m % 60 == 0 => When::Rule {
            rule: format!("FREQ=HOURLY;INTERVAL={}", m / 60),
            from,
        },
        _ => When::ByHand,
    }
}

/// The five fields of a cron line, without the seconds some write before them.
fn cron(expr: &str) -> When {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    match fields.len() {
        5 => When::Cron(fields.join(" ")),
        6 if fields[0] == "0" => When::Cron(fields[1..].join(" ")),
        _ => When::ByHand,
    }
}

fn name_from(prompt: &str) -> String {
    let first = prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(prompt);
    first.chars().take(80).collect()
}

/// The rhythm of a job of Hermes, as it says it.
fn said_by_hermes(j: &Value) -> String {
    let schedule = j.get("schedule").unwrap_or(&Value::Null);
    schedule
        .as_str()
        .or_else(|| words(j, "schedule_display"))
        .or_else(|| words(schedule, "display"))
        .or_else(|| words(schedule, "expr"))
        .unwrap_or_default()
        .to_owned()
}

fn hermes_is_on(j: &Value) -> bool {
    j.get("enabled").and_then(Value::as_bool).unwrap_or(true)
        && !matches!(
            words(j, "state").unwrap_or_default(),
            "paused" | "completed" | "error"
        )
        && j.get("paused_at").is_none_or(Value::is_null)
}

fn hermes_job(j: &Value) -> Option<Job> {
    let prompt = words(j, "prompt").unwrap_or_default();
    let skills: Vec<&str> = match j.get("skills").or_else(|| j.get("skill")) {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        Some(Value::String(s)) => vec![s.as_str()],
        _ => Vec::new(),
    };
    let name = words(j, "name").map(str::to_owned);
    let alone = j.get("no_agent").and_then(Value::as_bool).unwrap_or(false);
    if alone || (prompt.is_empty() && skills.is_empty()) {
        let script = words(j, "script")?;
        return Some(Job::Program(Program {
            name: name.unwrap_or_else(|| name_from(script)),
            command: script.chars().take(500).collect(),
            rhythm: said_by_hermes(j),
            was_on: hermes_is_on(j),
        }));
    }
    let mut text = prompt.to_owned();
    if !skills.is_empty() {
        // The skills are imported under the same names.
        text = format!("Use these skills: {}.\n\n{text}", skills.join(", "));
    }
    let schedule = j.get("schedule").cloned().unwrap_or(Value::Null);
    let next = moment(j.get("next_run_at")).or_else(|| moment(j.get("last_run_at")));
    let (when, said) = match &schedule {
        Value::String(s) => (cron(s), s.clone()),
        s => {
            let when = match words(s, "kind") {
                Some("cron") => words(s, "expr").map_or(When::ByHand, cron),
                Some("interval") => every(s.get("minutes").and_then(Value::as_i64).unwrap_or(0), next),
                Some("once") => moment(s.get("run_at")).map_or(When::ByHand, When::Once),
                _ => When::ByHand,
            };
            (when, said_by_hermes(j))
        }
    };
    Some(Job::Prompt(Automation {
        key: words(j, "id").map_or_else(|| name_from(&text), str::to_owned),
        name: name.unwrap_or_else(|| name_from(&text)),
        description: None,
        when,
        rhythm: said,
        timezone: words(j, "timezone").map(str::to_owned),
        was_on: hermes_is_on(j),
        prompt: text,
    }))
}

fn openclaw_job(j: &Value) -> Option<Job> {
    let payload = j.get("payload").unwrap_or(&Value::Null);
    let prompt = ["message", "text", "prompt"]
        .iter()
        .find_map(|k| words(payload, k).or_else(|| words(j, k)));
    let name = words(j, "name").map(str::to_owned);
    let Some(prompt) = prompt else {
        // A command: a program, whatever it is called.
        let command = words(payload, "command").or_else(|| words(j, "command"))?;
        let s = j.get("schedule").unwrap_or(&Value::Null);
        let every = s
            .get("everyMs")
            .or_else(|| s.get("every_ms"))
            .and_then(Value::as_f64)
            .map(|ms| format!("{} min", ms / 60_000.0));
        return Some(Job::Program(Program {
            name: name.unwrap_or_else(|| name_from(command)),
            command: command.chars().take(500).collect(),
            rhythm: words(s, "expr").map(str::to_owned).or(every).unwrap_or_default(),
            was_on: j.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        }));
    };
    let s = j.get("schedule").unwrap_or(&Value::Null);
    let state = j.get("state").unwrap_or(&Value::Null);
    let next = moment(state.get("nextRunAtMs")).or_else(|| moment(s.get("anchorMs")));
    let millis = s
        .get("everyMs")
        .or_else(|| s.get("every_ms"))
        .and_then(Value::as_i64);
    let (when, said) = match words(s, "kind") {
        Some("cron") => {
            let e = words(s, "expr").unwrap_or_default();
            (cron(e), e.to_owned())
        }
        Some("every") => {
            let ms = millis.unwrap_or(0);
            let when = if ms % 60_000 == 0 {
                every(ms / 60_000, next)
            } else {
                When::ByHand
            };
            (when, format!("{} min", ms as f64 / 60_000.0))
        }
        Some("at") => {
            let at = ["at", "atMs", "at_ms"].iter().find_map(|k| moment(s.get(*k)));
            let said = at.and_then(|t| t.format(&Rfc3339).ok()).unwrap_or_default();
            (at.map_or(When::ByHand, When::Once), said)
        }
        _ => (When::ByHand, String::new()),
    };
    Some(Job::Prompt(Automation {
        key: ["id", "jobId"]
            .iter()
            .find_map(|k| words(j, k))
            .map_or_else(|| name_from(prompt), str::to_owned),
        name: name.unwrap_or_else(|| name_from(prompt)),
        description: words(j, "description").map(str::to_owned),
        when,
        rhythm: said,
        timezone: words(s, "tz").map(str::to_owned),
        was_on: j.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        prompt: prompt.to_owned(),
    }))
}

fn openclaw_db(path: &Path) -> Result<Store, String> {
    let conn = sqlite::open(path)?;
    let have = sqlite::columns(&conn, "cron_jobs")?;
    if have.is_empty() {
        return Ok(Store::default());
    }
    let cols = sqlite::select(
        &have,
        &[
            "job_json",
            "state_json",
            "name",
            "description",
            "job_id",
            "enabled",
        ],
    );
    let mut q = conn
        .prepare(&format!("SELECT {cols} FROM cron_jobs ORDER BY rowid"))
        .map_err(|e| e.to_string())?;
    let mut rows = q.query([]).map_err(|e| e.to_string())?;
    let mut list = Vec::new();
    while let Some(r) = rows.next().map_err(|e| e.to_string())? {
        let parsed = |i: usize| sqlite::text(r, i).and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let Some(Value::Object(mut j)) = parsed(0) else {
            continue;
        };
        // The columns are what the program reads; the record may be older.
        for (i, key) in [(2, "name"), (3, "description"), (4, "id")] {
            if let Some(t) = sqlite::text(r, i) {
                j.insert(key.into(), Value::String(t));
            }
        }
        if have.contains("enabled") {
            j.insert("enabled".into(), Value::Bool(sqlite::flag(r, 5)));
        }
        if let Some(s) = parsed(1) {
            j.insert("state".into(), s);
        }
        list.push(Value::Object(j));
    }
    Ok(jobs(&Value::Array(list), openclaw_job))
}

/// The rows of a table, each as an object of its columns.
fn objects(path: &Path, table: &str, want: &[&str]) -> Result<Vec<Value>, String> {
    let conn = sqlite::open(path)?;
    let mut out = Vec::new();
    each(&conn, table, want, |r| {
        let row = want
            .iter()
            .enumerate()
            .filter_map(|(i, k)| Some(((*k).to_owned(), Value::String(sqlite::text(r, i)?))));
        out.push(Value::Object(row.collect()));
    })?;
    Ok(out)
}

fn is_on(v: &Value, key: &str) -> bool {
    !matches!(words(v, key), Some("0" | "false"))
}

/// The fields of ZeroClaw's table are those of OpenClaw's jobs, kept apart.
fn zeroclaw_jobs(path: &Path) -> Result<Store, String> {
    let want = [
        "id",
        "expression",
        "command",
        "schedule",
        "job_type",
        "prompt",
        "name",
        "enabled",
        "next_run",
    ];
    let list = objects(path, "cron_jobs", &want)?
        .into_iter()
        .map(|r| {
            let schedule = words(&r, "schedule").and_then(|s| serde_json::from_str::<Value>(s).ok());
            let schedule = schedule
                .filter(Value::is_object)
                .unwrap_or_else(|| serde_json::json!({"kind": "cron", "expr": words(&r, "expression")}));
            let program = words(&r, "job_type").is_some_and(|k| k == "shell");
            serde_json::json!({
                "id": r["id"],
                "name": r.get("name"),
                "enabled": is_on(&r, "enabled"),
                "schedule": schedule,
                "state": {"nextRunAtMs": r.get("next_run")},
                "payload": if program {
                    serde_json::json!({"command": r.get("command")})
                } else {
                    serde_json::json!({"message": r.get("prompt")})
                },
            })
        })
        .collect();
    Ok(jobs(&Value::Array(list), openclaw_job))
}

fn anythingllm_jobs(path: &Path) -> Result<Store, String> {
    let mut out = Store::default();
    for r in objects(
        path,
        "scheduled_jobs",
        &["id", "name", "prompt", "schedule", "enabled"],
    )? {
        let Some(prompt) = words(&r, "prompt") else {
            continue;
        };
        let rhythm = words(&r, "schedule").unwrap_or_default();
        out.automations.push(Automation {
            key: words(&r, "id").unwrap_or_default().to_owned(),
            name: words(&r, "name").map_or_else(|| name_from(prompt), str::to_owned),
            description: None,
            prompt: prompt.to_owned(),
            when: cron(rhythm),
            rhythm: rhythm.to_owned(),
            timezone: None,
            was_on: is_on(&r, "enabled"),
        });
    }
    Ok(out)
}

/// The minute and the hour of `HH:MM`.
fn clock(v: &Value) -> Option<(u32, u32)> {
    let (h, m) = words(v, "time")?.split_once(':')?;
    Some((m.parse().ok()?, h.parse().ok()?))
}

fn openbot_when(s: &Value) -> When {
    let n = |k: &str| s.get(k).and_then(Value::as_i64);
    let line = |days: &str| clock(s).map(|(m, h)| cron(&format!("{m} {h} {days}")));
    let when = match words(s, "kind") {
        Some("hourly") => n("minute").map(|m| cron(&format!("{m} * * * *"))),
        Some("daily") => line("* * *"),
        Some("weekdays") => line("* * 1-5"),
        Some("weekly") => n("weekday").and_then(|d| line(&format!("* * {d}"))),
        Some("monthly") => n("day").and_then(|d| line(&format!("{d} * *"))),
        Some("custom") => words(s, "expression").map(cron),
        Some("interval") => {
            let each = match words(s, "unit") {
                Some("minutes") => Some(1),
                Some("hours") => Some(60),
                Some("days") => Some(1440),
                _ => None,
            };
            n("amount")
                .zip(each)
                .and_then(|(n, each)| n.checked_mul(each))
                .map(|m| every(m, moment(s.get("anchorAt"))))
        }
        // A day and an hour without their zone, or months chosen one by one.
        _ => None,
    };
    when.unwrap_or(When::ByHand)
}

fn openbot_routines(v: &Value) -> Store {
    let mut out = Store::default();
    let listed = |v: &Value, key: &str| -> Vec<Value> {
        v.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
    };
    for a in listed(v, "agents").into_iter().chain(listed(v, "channels")) {
        for (n, r) in listed(&a, "routines").iter().enumerate() {
            let Some(prompt) = words(r, "instruction") else {
                continue;
            };
            let s = r.get("schedule").unwrap_or(&Value::Null);
            let name = words(r, "name").map_or_else(|| name_from(prompt), str::to_owned);
            let key = words(r, "key").map_or_else(|| n.to_string(), str::to_owned);
            out.automations.push(Automation {
                key: format!("{}:{key}", words(&a, "key").unwrap_or_default()),
                name,
                description: words(&a, "name").map(str::to_owned),
                prompt: prompt.to_owned(),
                when: openbot_when(s),
                rhythm: ["kind", "time", "expression", "date", "amount", "unit"]
                    .iter()
                    .filter_map(|k| match s.get(*k) {
                        Some(Value::String(t)) => Some(t.clone()),
                        Some(Value::Number(n)) => Some(n.to_string()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
                timezone: words(r, "timezone").map(str::to_owned),
                was_on: r.get("active").and_then(Value::as_bool).unwrap_or(true),
            });
        }
    }
    out
}

// ── Tasks and projects ──────────────────────────────────────────────────────

/// A number of any size, brought to our scale: more is more urgent, on both sides.
fn priority(n: f64) -> i16 {
    if n <= 0.0 { 0 } else { n.min(4.0).ceil() as i16 }
}

fn day(t: Option<OffsetDateTime>) -> String {
    t.map(|t| t.date().to_string()).unwrap_or_default()
}

fn hermes_tasks(path: &Path) -> Result<Store, String> {
    let conn = sqlite::open(path)?;
    let have = sqlite::columns(&conn, "tasks")?;
    if have.is_empty() {
        return Ok(Store::default());
    }
    let mut comments: BTreeMap<String, Vec<String>> = BTreeMap::new();
    each(
        &conn,
        "task_comments",
        &["task_id", "author", "body", "created_at"],
        |r| {
            if let (Some(id), Some(body)) = (sqlite::text(r, 0), sqlite::text(r, 2)) {
                let who = sqlite::text(r, 1).unwrap_or_default();
                let on = day(sqlite::number(r, 3).and_then(epoch));
                comments
                    .entry(id)
                    .or_default()
                    .push(format!("**{who}**, {on}\n\n{body}"));
            }
        },
    )?;
    let mut after: BTreeMap<String, Vec<String>> = BTreeMap::new();
    each(&conn, "task_links", &["parent_id", "child_id"], |r| {
        if let (Some(p), Some(c)) = (sqlite::text(r, 0), sqlite::text(r, 1)) {
            after.entry(c).or_default().push(p);
        }
    })?;
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    each(&conn, "task_attachments", &["task_id", "stored_path"], |r| {
        if let (Some(t), Some(p)) = (sqlite::text(r, 0), sqlite::text(r, 1)) {
            files.entry(t).or_default().push(p);
        }
    })?;

    // Those of a project go with it; the others with their board.
    let mut boards: BTreeMap<String, Project> = BTreeMap::new();
    let board = path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .filter(|_| path.components().any(|c| c.as_os_str() == "boards"))
        .unwrap_or("Kanban")
        .to_owned();
    each(
        &conn,
        "tasks",
        &[
            "id",
            "title",
            "body",
            "status",
            "priority",
            "project_id",
            "result",
            "completed_at",
        ],
        |r| {
            let (Some(id), Some(title)) = (sqlite::text(r, 0), sqlite::text(r, 1)) else {
                return;
            };
            let status = sqlite::text(r, 3).unwrap_or_default();
            let finished = sqlite::number(r, 7).is_some_and(|n| n > 0.0);
            let mut notes = Vec::new();
            notes.extend(sqlite::text(r, 2).filter(|t| !t.trim().is_empty()));
            notes.extend(sqlite::text(r, 6).filter(|t| !t.trim().is_empty()));
            notes.extend(comments.remove(&id).unwrap_or_default());
            let project = sqlite::text(r, 5).filter(|p| !p.is_empty());
            let into = boards
                .entry(project.clone().unwrap_or_default())
                .or_insert_with(|| Project {
                    key: project.unwrap_or_default(),
                    name: board.clone(),
                    ..Project::default()
                });
            into.tasks.push(Task {
                title,
                notes: notes.join("\n\n---\n\n"),
                state: match status.as_str() {
                    "done" => State::Done,
                    "archived" if finished => State::Done,
                    "archived" => State::Cancelled,
                    "running" | "blocked" | "review" => State::InProgress,
                    _ => State::Todo,
                },
                priority: priority(sqlite::number(r, 4).unwrap_or(0.0)),
                after: after.remove(&id).unwrap_or_default(),
                files: files.remove(&id).unwrap_or_default(),
                key: id,
            });
        },
    )?;
    Ok(Store {
        projects: boards.into_values().collect(),
        ..Store::default()
    })
}

fn hermes_projects(path: &Path) -> Result<Store, String> {
    let conn = sqlite::open(path)?;
    let mut folders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    each(&conn, "project_folders", &["project_id", "path"], |r| {
        if let (Some(p), Some(f)) = (sqlite::text(r, 0), sqlite::text(r, 1)) {
            folders.entry(p).or_default().push(f);
        }
    })?;
    let mut out = Store::default();
    each(
        &conn,
        "projects",
        &["id", "name", "description", "archived"],
        |r| {
            let (Some(key), Some(name)) = (sqlite::text(r, 0), sqlite::text(r, 1)) else {
                return;
            };
            let mut about = Vec::new();
            about.extend(sqlite::text(r, 2).filter(|t| !t.trim().is_empty()));
            about.extend(folders.remove(&key).unwrap_or_default());
            out.projects.push(Project {
                key,
                name,
                description: about.join("\n"),
                archived: sqlite::flag(r, 3),
                tasks: Vec::new(),
            });
        },
    )?;
    Ok(out)
}

/// Every row of a table, in the order it was written; none when the table is not there.
fn each(
    conn: &rusqlite::Connection,
    table: &str,
    want: &[&str],
    mut one: impl FnMut(&rusqlite::Row<'_>),
) -> Result<(), String> {
    let have = sqlite::columns(conn, table)?;
    if have.is_empty() {
        return Ok(());
    }
    let mut q = conn
        .prepare(&format!(
            "SELECT {} FROM {table} ORDER BY rowid",
            sqlite::select(&have, want)
        ))
        .map_err(|e| e.to_string())?;
    let mut rows = q.query([]).map_err(|e| e.to_string())?;
    while let Some(r) = rows.next().map_err(|e| e.to_string())? {
        one(r);
    }
    Ok(())
}

/// The projects of every file as one list: tasks found in one file go to the project another describes.
pub fn together(stores: Vec<Store>) -> Store {
    let mut out = Store::default();
    let mut tasks: Vec<Project> = Vec::new();
    for s in stores {
        out.automations.extend(s.automations);
        out.programs.extend(s.programs);
        for p in s.projects {
            if p.tasks.is_empty() && !p.key.is_empty() {
                out.projects.push(p);
            } else {
                tasks.push(p);
            }
        }
    }
    for board in tasks {
        let known = out
            .projects
            .iter_mut()
            .find(|p| !board.key.is_empty() && p.key == board.key);
        match known {
            Some(p) => p.tasks.extend(board.tasks),
            None => out.projects.push(board),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use serde_json::json;

    fn made(sql: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("bragnan-stores-{}", uuid::Uuid::now_v7()));
        rusqlite::Connection::open(&p)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
        p
    }

    #[test]
    fn a_rhythm_is_kept_exactly_or_left_to_the_person() {
        let from = OffsetDateTime::from_unix_timestamp(1_790_000_000).unwrap();
        assert_eq!(every(15, None), When::Cron("*/15 * * * *".into()));
        assert_eq!(
            every(120, Some(from)),
            When::Rule {
                rule: "FREQ=HOURLY;INTERVAL=2".into(),
                from
            }
        );
        assert_eq!(
            every(2880, Some(from)),
            When::Rule {
                rule: "FREQ=DAILY;INTERVAL=2".into(),
                from
            }
        );
        // Every 45 minutes is not "at :00 and :45".
        assert_eq!(every(45, None), When::ByHand);
        assert_eq!(cron("0 0 9 * * 1"), When::Cron("0 9 * * 1".into()));
        assert_eq!(cron("30 0 9 * * 1"), When::ByHand);
    }

    #[test]
    fn hermes_jobs_keep_their_words_their_time_and_their_state() {
        let v = json!({"jobs": [
            {"id": "a", "name": "Morning news", "prompt": "Sum up the news.", "skills": ["news"], "enabled": true,
             "state": "scheduled", "timezone": "Europe/Paris", "schedule_display": "every weekday 8am",
             "schedule": {"kind": "cron", "expr": "0 8 * * 1-5"}},
            {"id": "b", "prompt": "Look at the garden.\nThen tell me.", "enabled": false, "state": "paused",
             "schedule": {"kind": "interval", "minutes": 45, "display": "every 45m"}},
            {"id": "c", "name": "Disk", "no_agent": true, "script": "disk.sh",
             "schedule": {"kind": "interval", "minutes": 5, "display": "every 5m"}},
            {"id": "d", "prompt": "Wish Nora a happy birthday.",
             "schedule": {"kind": "once", "run_at": "2027-03-01T09:00:00+01:00"}}
        ]});
        let s = jobs(&v, hermes_job);
        let [disk] = s.programs.as_slice() else {
            panic!("{s:?}")
        };
        assert_eq!(
            (
                disk.name.as_str(),
                disk.command.as_str(),
                disk.rhythm.as_str(),
                disk.was_on
            ),
            ("Disk", "disk.sh", "every 5m", true)
        );
        let [news, garden, birthday] = s.automations.as_slice() else {
            panic!("{s:?}")
        };
        assert_eq!(news.when, When::Cron("0 8 * * 1-5".into()));
        assert_eq!(news.prompt, "Use these skills: news.\n\nSum up the news.");
        assert_eq!(news.timezone.as_deref(), Some("Europe/Paris"));
        assert!(news.was_on);
        assert_eq!(
            (garden.name.as_str(), garden.was_on),
            ("Look at the garden.", false)
        );
        assert_eq!(
            (&garden.when, garden.rhythm.as_str()),
            (&When::ByHand, "every 45m")
        );
        assert!(matches!(birthday.when, When::Once(t) if t.year() == 2027));
    }

    #[test]
    fn openclaw_jobs_are_read_from_their_file_and_their_database() {
        let job = json!({"name": "Old name", "enabled": true,
            "schedule": {"kind": "every", "everyMs": 3_600_000}, "payload": {"kind": "agentTurn", "message": "Check the mail."}});
        let s = jobs(&json!({ "jobs": [job.clone()] }), openclaw_job);
        assert!(
            matches!(&s.automations[0].when, When::Rule { rule, .. } if rule == "FREQ=HOURLY;INTERVAL=1")
        );
        let p = made(&format!(
            "CREATE TABLE cron_jobs(job_id TEXT, name TEXT, enabled INTEGER, job_json TEXT, state_json TEXT);
             INSERT INTO cron_jobs VALUES ('1', 'Mail', 0, '{job}', '{{}}');"
        ));
        let s = read(Kind::OpenclawDb, &p).unwrap();
        assert_eq!(
            (s.automations[0].name.as_str(), s.automations[0].was_on),
            ("Mail", false)
        );
        assert_eq!(s.automations[0].prompt, "Check the mail.");
    }

    #[test]
    fn tasks_go_to_their_project_with_their_comments_and_files() {
        let tasks = made(
            "CREATE TABLE tasks(id TEXT, title TEXT, body TEXT, status TEXT, priority INTEGER, project_id TEXT, result TEXT, completed_at INTEGER);
             INSERT INTO tasks VALUES ('t1', 'Paint', 'In blue', 'done', 0, 'p1', 'Painted.', 1790000000),
                                      ('t2', 'Hang the picture', NULL, 'blocked', 9, 'p1', NULL, NULL),
                                      ('t3', 'Call the bank', NULL, 'triage', 1, NULL, NULL, NULL);
             CREATE TABLE task_links(parent_id TEXT, child_id TEXT);
             INSERT INTO task_links VALUES ('t1', 't2');
             CREATE TABLE task_comments(task_id TEXT, author TEXT, body TEXT, created_at INTEGER);
             INSERT INTO task_comments VALUES ('t1', 'Ada', 'Two coats', 1790000000);
             CREATE TABLE task_attachments(task_id TEXT, stored_path TEXT);
             INSERT INTO task_attachments VALUES ('t1', '/home/ada/.hermes/kanban/attachments/t1/blue.png');",
        );
        let projects = made(
            "CREATE TABLE projects(id TEXT, name TEXT, description TEXT, archived INTEGER);
             INSERT INTO projects VALUES ('p1', 'Living room', 'Before winter', 0);",
        );
        let s = together(vec![
            read(Kind::HermesTasks, &tasks).unwrap(),
            read(Kind::HermesProjects, &projects).unwrap(),
        ]);
        assert_eq!(s.projects.len(), 2);
        let room = s.projects.iter().find(|p| p.key == "p1").unwrap();
        assert_eq!(
            (room.name.as_str(), room.description.as_str()),
            ("Living room", "Before winter")
        );
        let [paint, hang] = room.tasks.as_slice() else {
            panic!("{room:?}")
        };
        assert_eq!(paint.state, State::Done);
        for part in ["In blue", "Painted.", "**Ada**, 2026-09-21", "Two coats"] {
            assert!(paint.notes.contains(part), "{}", paint.notes);
        }
        assert_eq!(paint.files.len(), 1);
        assert_eq!((hang.state, hang.priority), (State::InProgress, 4));
        assert_eq!(hang.after, vec!["t1"]);
        let board = s.projects.iter().find(|p| p.key.is_empty()).unwrap();
        assert_eq!(
            (board.name.as_str(), board.tasks[0].state),
            ("Kanban", State::Todo)
        );
    }
}
