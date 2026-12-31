//! Task tools (T-001): the agent lists, creates, updates and deletes tasks through the same
//! functions as the API, in the user's scope, and every change is recorded with the run that made
//! it. A task the user did not ask for is only *proposed*: it waits in the inbox until the user
//! accepts it. Deleting asks the user first, and so does taking a task to do it by itself (ADR-0163).

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_db::{Tx, db_err};
use bragnan_providers::BoxFuture;
use bragnan_tasks::alone::Start;
use bragnan_tasks::{
    self as tasks, Actor, AssigneeFilter, Due, Fields, Filter, NewTask, Place, Repeat, Sort, Status,
    reminders, repeat,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::habits;

use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const LIST_TASKS: &str = "list_tasks";
pub const CREATE_TASK: &str = "create_task";
pub const UPDATE_TASK: &str = "update_task";
pub const DELETE_TASK: &str = "delete_task";
pub const TAKE_TASK: &str = "take_task";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(ListTasks),
        Arc::new(CreateTask),
        Arc::new(UpdateTask),
        Arc::new(DeleteTask),
        Arc::new(TakeTask),
    ]
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn actor(ctx: &ToolCtx) -> Actor {
    Actor::agent(ctx.scope.user_id, ctx.run_id)
}

fn id_arg(args: &Value) -> Result<Uuid, ToolError> {
    str_arg(args, "id")
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| ToolError::Invalid("id must be a task id from list_tasks".into()))
}

fn due_arg(args: &Value) -> Result<Option<Option<Due>>, ToolError> {
    match args.get("due") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(Some(None)),
        Some(Value::String(s)) => Due::parse(s)
            .map(|d| Some(Some(d)))
            .ok_or_else(|| ToolError::Invalid("due must be YYYY-MM-DD or an RFC 3339 date and time".into())),
        Some(_) => Err(ToolError::Invalid("due must be a string or null".into())),
    }
}

fn rfc3339(t: OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

fn repeat_arg(args: &Value) -> Option<Option<Repeat>> {
    str_arg(args, "repeat").map(Repeat::parse)
}

/// Finds a list by name (case-insensitive); the error names the existing ones.
async fn list_by_name(tx: &mut Tx, name: &str) -> Result<Uuid, ToolError> {
    let lists = tasks::lists(tx, false).await?;
    if let Some(l) = lists.iter().find(|l| l.name.eq_ignore_ascii_case(name)) {
        return Ok(l.id);
    }
    let names: Vec<&str> = lists.iter().map(|l| l.name.as_str()).take(30).collect();
    Err(ToolError::Invalid(if names.is_empty() {
        format!("there is no list named “{name}”; the user has no lists yet (leave list empty for the inbox)")
    } else {
        format!(
            "there is no list named “{name}”; existing lists: {}",
            names.join(", ")
        )
    }))
}

async fn labels_by_name(tx: &mut Tx, names: &[Value]) -> Result<Vec<Uuid>, ToolError> {
    let labels = tasks::labels(tx).await?;
    let mut ids = Vec::new();
    for n in names.iter().filter_map(Value::as_str) {
        match labels.iter().find(|l| l.name.eq_ignore_ascii_case(n.trim())) {
            Some(l) => ids.push(l.id),
            None => {
                let existing: Vec<&str> = labels.iter().map(|l| l.name.as_str()).take(30).collect();
                return Err(ToolError::Invalid(format!(
                    "there is no label named “{n}”; existing labels: {}",
                    if existing.is_empty() {
                        "none".into()
                    } else {
                        existing.join(", ")
                    }
                )));
            }
        }
    }
    Ok(ids)
}

fn line(t: &tasks::TaskRow, list_names: &[(Uuid, String)]) -> String {
    let mut parts = vec![format!("[{}] {}", t.id, t.title), t.status.as_str().to_string()];
    if let Some(d) = t.due_at {
        parts.push(if t.due_has_time {
            format!("due {d}")
        } else {
            format!("due {}", d.date())
        });
    }
    if let Some(r) = t.repeat {
        parts.push(format!("repeats {}", r.as_str()));
    }
    if t.assignee_agent {
        parts.push("left to you".into());
    }
    if t.priority > 0 {
        parts.push(format!("priority {}", t.priority));
    }
    if let Some(l) = t.list_id.and_then(|id| list_names.iter().find(|(i, _)| *i == id)) {
        parts.push(format!("list {}", l.1));
    }
    if t.blocked {
        parts.push("blocked".into());
    }
    if t.needs_review {
        parts.push("proposed, not yet accepted".into());
    }
    if t.subtasks_total > 0 {
        parts.push(format!("{}/{} subtasks done", t.subtasks_done, t.subtasks_total));
    }
    format!("- {}", parts.join(" · "))
}

// ── list_tasks ──────────────────────────────────────────────────────────────

struct ListTasks;

static LIST: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: LIST_TASKS,
    title: "List tasks",
    description: "Lists the user's tasks (to-dos), including those shared in their workspaces: open ones by \
                  default, optionally filtered by words, list, due date, status or those the user left to \
                  you. Returns ids to use with update_task.",
    parameters: json!({
        "type": "object",
        "properties": {
            "status": { "type": "string", "enum": ["open", "done", "cancelled", "all"] },
            "query": { "type": "string", "maxLength": 200 },
            "list": { "type": "string", "maxLength": 120, "description": "A list or project name, or \"inbox\"." },
            "left_to_you": { "type": "boolean", "description": "Only those the user left to you, their assistant" },
            "due_within_days": { "type": "integer", "minimum": 0, "maximum": 366 },
            "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
        },
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for ListTasks {
    fn def(&self) -> &ToolDef {
        &LIST
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let statuses = match str_arg(&args, "status").unwrap_or("open") {
                "done" => vec![Status::Done],
                "cancelled" => vec![Status::Cancelled],
                "all" => vec![],
                _ => vec![Status::Todo, Status::InProgress],
            };
            let place = match str_arg(&args, "list") {
                Some(l) if l.eq_ignore_ascii_case("inbox") => Place::Inbox,
                Some(l) => Place::List(list_by_name(&mut tx, l).await?),
                None => Place::All,
            };
            let due_before = args
                .get("due_within_days")
                .and_then(Value::as_i64)
                .map(|d| OffsetDateTime::now_utc() + time::Duration::days(d + 1));
            let limit = args.get("limit").and_then(Value::as_i64).unwrap_or(30);
            let found = tasks::list(
                &mut tx,
                &Filter {
                    place,
                    statuses,
                    due_before,
                    assignee: (args.get("left_to_you") == Some(&Value::Bool(true)))
                        .then_some(AssigneeFilter::Agent),
                    q: str_arg(&args, "query").map(str::to_string),
                    sort: if due_before.is_some() {
                        Sort::Due
                    } else {
                        Sort::Priority
                    },
                    limit,
                    ..Default::default()
                },
            )
            .await?;
            let names: Vec<(Uuid, String)> = tasks::lists(&mut tx, true)
                .await?
                .into_iter()
                .map(|l| (l.id, l.name))
                .collect();
            tx.commit().await.map_err(db_err)?;
            ctx.plain.give(|| {
                let list = |t: &tasks::TaskRow| {
                    names.iter().find(|(id, _)| Some(*id) == t.list_id).map(|(_, name)| name)
                };
                let all: Vec<Value> = found
                    .iter()
                    .map(|t| {
                        json!({
                            "id": t.id, "title": t.title, "notes": t.notes, "status": t.status, "priority": t.priority,
                            "due": t.due_at.map(|d| if t.due_has_time { rfc3339(d) } else { d.date().to_string() }),
                            "list": list(t), "progress": t.progress, "left_to_you": t.assignee_agent,
                        })
                    })
                    .collect();
                json!({ "tasks": all })
            });
            if found.is_empty() {
                return Ok(ToolOutput {
                    content: "No matching tasks.".into(),
                    summary: said!("Looked at tasks: none matched."),
                    subject: None,
                });
            }
            let lines: Vec<String> = found.iter().map(|t| line(t, &names)).collect();
            Ok(ToolOutput {
                content: lines.join("\n"),
                summary: said!("Looked at {n} task(s).", n = found.len()),
                subject: None,
            })
        })
    }
}

// ── create_task ─────────────────────────────────────────────────────────────

struct CreateTask;

static CREATE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CREATE_TASK,
    title: "Create a task",
    description: "Adds a task (to-do) for the user, optionally with notes, a due date, a priority, a list or \
                  project, labels, a parent task (subtask), a reminder and how often it repeats. Set user_requested to true only \
                  when the user asked for this task; otherwise it is proposed and waits for their approval \
                  in the inbox. Dates: YYYY-MM-DD for a day, or an RFC 3339 date and time with offset.",
    parameters: json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "minLength": 1, "maxLength": 300 },
            "notes": { "type": "string", "maxLength": 5000 },
            "due": { "type": "string", "maxLength": 40 },
            "repeat": { "type": "string", "enum": ["never", "daily", "weekdays", "weekly", "biweekly", "monthly", "yearly"], "description": "The task comes back this often once done; needs a due date" },
            "left_to_you": { "type": "boolean", "description": "The user leaves this task to you, their assistant. It is a mark: take_task begins it" },
            "priority": { "type": "integer", "minimum": 0, "maximum": 4, "description": "0 none, 1 low, 2 medium, 3 high, 4 urgent" },
            "list": { "type": "string", "maxLength": 120 },
            "labels": { "type": "array", "maxItems": 10, "items": { "type": "string", "maxLength": 60 } },
            "parent_id": { "type": "string", "format": "uuid" },
            "remind_at": { "type": "string", "maxLength": 40, "description": "RFC 3339 date and time with offset" },
            "user_requested": { "type": "boolean" }
        },
        "required": ["title", "user_requested"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for CreateTask {
    fn def(&self) -> &ToolDef {
        &CREATE
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let title = str_arg(&args, "title").unwrap_or_default().to_string();
            let notes = str_arg(&args, "notes").map(str::to_string);
            if notes
                .as_deref()
                .is_some_and(bragnan_core::redact::looks_like_secret)
                || bragnan_core::redact::looks_like_secret(&title)
            {
                return Err(ToolError::Invalid("tasks must not contain secrets".into()));
            }
            let remind_at = match str_arg(&args, "remind_at") {
                Some(s) => Some(
                    OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).map_err(
                        |_| ToolError::Invalid("remind_at must be an RFC 3339 date and time".into()),
                    )?,
                ),
                None => None,
            };
            let parent_id = match str_arg(&args, "parent_id") {
                Some(p) => Some(
                    Uuid::parse_str(p)
                        .map_err(|_| ToolError::Invalid("parent_id must be a task id".into()))?,
                ),
                None => None,
            };
            let requested = args
                .get("user_requested")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let list_id = match str_arg(&args, "list") {
                Some(l) if !l.eq_ignore_ascii_case("inbox") => Some(list_by_name(&mut tx, l).await?),
                _ => None,
            };
            let label_ids = match args.get("labels").and_then(Value::as_array) {
                Some(names) if !names.is_empty() => Some(labels_by_name(&mut tx, names).await?),
                _ => None,
            };
            let given = args.get("priority").and_then(Value::as_i64).map(|p| p as i16);
            // What the user always changes in such a task, for what nobody asked for (ADR-0134).
            let habit = if parent_id.is_none() {
                habits::for_task(&mut tx, ctx.run_id, None, &title).await?
            } else {
                habits::TaskHabit::default()
            };
            let mut kept = Vec::new();
            if list_id.is_none() && habit.list_id.is_some() {
                kept.push("list");
            }
            if label_ids.is_none() && habit.label_ids.is_some() {
                kept.push("labels");
            }
            if given.is_none() && habit.priority.is_some() {
                kept.push("priority");
            }
            let elsewhere = habit
                .not_list
                .filter(|(no, _)| list_id == Some(*no))
                .map(|(_, name)| name);
            let task = tasks::create(
                &mut tx,
                actor(&ctx),
                NewTask {
                    workspace_id: None,
                    title,
                    fields: Fields {
                        notes: notes.map(Some),
                        priority: given.or(habit.priority),
                        due: due_arg(&args)?,
                        repeat: repeat_arg(&args),
                        assignee_agent: args.get("left_to_you").and_then(Value::as_bool),
                        list_id: list_id.or(habit.list_id).map(Some),
                        parent_id: parent_id.map(Some),
                        label_ids: label_ids.or(habit.label_ids),
                        ..Default::default()
                    },
                    proposed: !requested,
                },
            )
            .await
            .map_err(|e| ToolError::Invalid(field_message(&e)))?;
            if let Some(at) = remind_at {
                reminders::add(&mut tx, actor(&ctx), task.id, at)
                    .await
                    .map_err(|e| ToolError::Invalid(field_message(&e)))?;
            }
            tx.commit().await.map_err(db_err)?;
            let state = if requested {
                "Created"
            } else {
                "Proposed (waits for the user's approval in the task inbox)"
            };
            let mut content = format!("{state}: [{}] {}", task.id, task.title);
            if !kept.is_empty() {
                content.push_str(&format!(
                    "\nIts {} as the user sets for tasks like it; say so in a word.",
                    kept.join(" and ")
                ));
            }
            if let Some(name) = elsewhere {
                content.push_str(&format!(
                    "\nThe user always moves tasks like it from this list to “{name}”. Unless they asked for \
                     this list, move it there with update_task."
                ));
            }
            Ok(ToolOutput {
                content,
                summary: if requested {
                    said!("Created the task “{title}”.", title = task.title)
                } else {
                    said!("Proposed the task “{title}”.", title = task.title)
                },
                subject: Subject::new("task", task.id),
            })
        })
    }
}

/// A validation error as a sentence the model can act on.
fn field_message(e: &bragnan_core::Error) -> String {
    if e.fields.is_empty() {
        return e.message.clone();
    }
    e.fields
        .iter()
        .map(|f| format!("{}: {}", f.field, f.code.replace('_', " ")))
        .collect::<Vec<_>>()
        .join("; ")
}

// ── update_task ─────────────────────────────────────────────────────────────

struct UpdateTask;

static UPDATE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: UPDATE_TASK,
    title: "Update a task",
    description: "Changes a task found with list_tasks: title, notes, status (todo, in_progress, done, \
                  cancelled), priority, due date (null removes it), how often it repeats, progress or list. A \
                  task waiting for unfinished tasks cannot be marked done. Marking a repeating task done makes \
                  the next one.",
    parameters: json!({
        "type": "object",
        "properties": {
            "id": { "type": "string", "format": "uuid" },
            "title": { "type": "string", "minLength": 1, "maxLength": 300 },
            "notes": { "type": "string", "maxLength": 5000 },
            "status": { "type": "string", "enum": ["todo", "in_progress", "done", "cancelled"] },
            "priority": { "type": "integer", "minimum": 0, "maximum": 4 },
            "due": { "type": ["string", "null"], "maxLength": 40 },
            "repeat": { "type": "string", "enum": ["never", "daily", "weekdays", "weekly", "biweekly", "monthly", "yearly"], "description": "The task comes back this often once done; needs a due date" },
            "left_to_you": { "type": "boolean", "description": "The user leaves this task to you, their assistant. It is a mark: take_task begins it" },
            "progress": { "type": "integer", "minimum": 0, "maximum": 100 },
            "list": { "type": "string", "maxLength": 120, "description": "A list name, or \"inbox\"." }
        },
        "required": ["id"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for UpdateTask {
    fn def(&self) -> &ToolDef {
        &UPDATE
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = id_arg(&args)?;
            let notes = str_arg(&args, "notes").map(str::to_string);
            if notes
                .as_deref()
                .is_some_and(bragnan_core::redact::looks_like_secret)
            {
                return Err(ToolError::Invalid("tasks must not contain secrets".into()));
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let list_id = match str_arg(&args, "list") {
                Some(l) if l.eq_ignore_ascii_case("inbox") => Some(None),
                Some(l) => Some(Some(list_by_name(&mut tx, l).await?)),
                None => None,
            };
            let task = tasks::update(
                &mut tx,
                actor(&ctx),
                id,
                Fields {
                    title: str_arg(&args, "title").map(str::to_string),
                    notes: notes.map(Some),
                    status: str_arg(&args, "status").and_then(Status::parse),
                    priority: args.get("priority").and_then(Value::as_i64).map(|p| p as i16),
                    due: due_arg(&args)?,
                    repeat: repeat_arg(&args),
                    assignee_agent: args.get("left_to_you").and_then(Value::as_bool),
                    progress: args.get("progress").and_then(Value::as_i64).map(|p| p as i16),
                    list_id,
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| ToolError::Invalid(field_message(&e)))?;
            let next = match task.status {
                Status::Done => repeat::next_of(&mut tx, task.id).await?,
                _ => None,
            };
            tx.commit().await.map_err(db_err)?;
            let next = next.map_or_else(String::new, |n| {
                format!("\nIt repeats. The next one: {}", line(&n, &[]))
            });
            Ok(ToolOutput {
                content: format!(
                    "Updated: [{}] {} · {}{next}",
                    task.id,
                    task.title,
                    task.status.as_str()
                ),
                summary: said!("Updated the task “{title}”.", title = task.title),
                subject: Subject::new("task", task.id),
            })
        })
    }
}

// ── take_task ───────────────────────────────────────────────────────────────

struct TakeTask;

static TAKE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: TAKE_TASK,
    title: "Take a task to do it alone",
    description: "Begins one of the user's tasks on your own, later and without them, in a request of its own: soon, \
                  or on the day it is due. Use it when the user wants a task done while they do something else, or \
                  each time it comes back; to do it now, in this conversation, just do it. Write in its notes \
                  (create_task, update_task) all that is needed to do it well: only the task is read then. They are \
                  told when it is finished, read it, and mark it done. It waits for the tasks it depends on, and \
                  one task is done at a time.",
    parameters: json!({
        "type": "object",
        "properties": {
            "id": { "type": "string", "format": "uuid" },
            "start": { "type": "string", "enum": ["soon", "due"], "description": "due: on its due date, at its time or in the morning" }
        },
        "required": ["id", "start"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for TakeTask {
    fn def(&self) -> &ToolDef {
        &TAKE
    }

    fn approval_about<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let task = tasks::get(&mut tx, id_arg(args).ok()?).await.ok()?;
            tx.commit().await.ok()?;
            Some(task.title)
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = id_arg(&args)?;
            let start = str_arg(&args, "start")
                .and_then(Start::parse)
                .ok_or_else(|| ToolError::Invalid("start must be soon or due".into()))?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            // Work begun by itself never gives itself more of it: only what the person asks for here.
            super::automations::asked_by_the_person(&mut tx, ctx.run_id).await?;
            let task = tasks::get(&mut tx, id)
                .await
                .map_err(|_| ToolError::Invalid("no such task".into()))?;
            if task.needs_review {
                return Err(ToolError::Invalid(
                    "you proposed this task: the user accepts it first".into(),
                ));
            }
            // The tool is not offered where the instance turned this off.
            crate::alone::leave(&mut tx, actor(&ctx), id, start, true)
                .await
                .map_err(|e| ToolError::Invalid(field_message(&e)))?;
            let wanted = crate::alone::wanted(&mut tx).await?;
            tx.commit().await.map_err(db_err)?;
            let when = match (start, wanted) {
                (_, false) => {
                    "It begins once the user lets you begin tasks by yourself, in \
                     [My Bragnan, Assistant](/account/agent): propose it with change_settings."
                }
                (Start::Soon, _) => {
                    "You begin it within a few minutes, once the tasks it waits for are done."
                }
                (Start::Due, _) => "You begin it on the day it is due.",
            };
            Ok(ToolOutput {
                content: format!(
                    "Taken: [{}] {}. {when} The user is told when it is finished, and marks it done.",
                    task.id, task.title
                ),
                summary: said!("Took the task “{title}” to do it alone.", title = task.title),
                subject: Subject::new("task", task.id),
            })
        })
    }
}

// ── delete_task ─────────────────────────────────────────────────────────────

struct DeleteTask;

static DELETE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: DELETE_TASK,
    title: "Delete a task",
    description: "Deletes a task and its subtasks for good. Prefer update_task with status cancelled unless \
                  the user asked to delete it.",
    parameters: json!({
        "type": "object",
        "properties": { "id": { "type": "string", "format": "uuid" } },
        "required": ["id"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for DeleteTask {
    fn def(&self) -> &ToolDef {
        &DELETE
    }

    fn approval_about<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let task = tasks::get(&mut tx, id_arg(args).ok()?).await.ok()?;
            tx.commit().await.ok()?;
            Some(task.title)
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = id_arg(&args)?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let task = tasks::get(&mut tx, id)
                .await
                .map_err(|_| ToolError::Invalid("no such task".into()))?;
            tasks::delete(&mut tx, actor(&ctx), id).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!("Deleted: {}", task.title),
                summary: said!("Deleted the task “{title}”.", title = task.title),
                subject: None,
            })
        })
    }
}
