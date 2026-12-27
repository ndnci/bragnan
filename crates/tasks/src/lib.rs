//! Tasks (T-001).
//!
//! Tasks belong to a workspace: every member sees them, owners, admins and members change them,
//! viewers only read (row-level security). A task without a list is in the inbox. Subtasks are
//! tasks with a parent; a task cannot become its own ancestor. Dependencies form a graph without
//! cycles, and a task waiting for an unfinished one is *blocked* (computed, never stored) and
//! cannot be marked done. Every change is recorded in `task_events` with its actor: a person, or
//! a person's agent and the run that acted. A task the agent created without being asked waits in
//! the inbox (`needs_review`) until someone accepts it.
//!
//! A task with a due date can come back ([`repeat`]). One left to the assistant can be done by it alone
//! ([`alone`]).
//!
//! All functions run in the caller's scoped transaction.

pub mod alone;
pub mod due;
pub mod reminders;
pub mod repeat;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Tx, audit, db_err, sqlx};
use bragnan_notify as notify;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

pub use due::Due;
pub use repeat::Repeat;

pub const COLORS: [&str; 6] = ["violet", "blue", "green", "amber", "red", "grey"];
const MAX_LABELS: usize = 20;

/// Who acts: a person, or their agent in a run.
#[derive(Debug, Clone, Copy)]
pub struct Actor {
    pub user_id: Uuid,
    pub run_id: Option<Uuid>,
}

impl Actor {
    pub fn user(user_id: Uuid) -> Self {
        Self {
            user_id,
            run_id: None,
        }
    }
    pub fn agent(user_id: Uuid, run_id: Uuid) -> Self {
        Self {
            user_id,
            run_id: Some(run_id),
        }
    }
    pub fn by_agent(&self) -> bool {
        self.run_id.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "task_status", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Todo,
    InProgress,
    Done,
    Cancelled,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Todo => "todo",
            Status::InProgress => "in_progress",
            Status::Done => "done",
            Status::Cancelled => "cancelled",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "todo" => Status::Todo,
            "in_progress" => Status::InProgress,
            "done" => Status::Done,
            "cancelled" => Status::Cancelled,
            _ => return None,
        })
    }
    pub fn open(self) -> bool {
        matches!(self, Status::Todo | Status::InProgress)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "task_list_kind", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    List,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "task_link_kind", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Run,
    Memory,
    Source,
    Person,
    Context,
    Url,
}

fn clean(field: &str, s: &str, max: usize) -> Result<String, Error> {
    let t = s.trim();
    if t.is_empty() {
        return Err(Error::field(field, "required"));
    }
    if t.chars().count() > max {
        return Err(Error::field(field, "too_long"));
    }
    Ok(t.to_string())
}

fn optional(field: &str, s: Option<&str>, max: usize) -> Result<Option<String>, Error> {
    match s.map(str::trim) {
        None | Some("") => Ok(None),
        Some(t) if t.chars().count() > max => Err(Error::field(field, "too_long")),
        Some(t) => Ok(Some(t.to_string())),
    }
}

fn color(field: &str, c: Option<&str>, default: &str) -> Result<String, Error> {
    let c = c.unwrap_or(default);
    if COLORS.contains(&c) {
        Ok(c.to_string())
    } else {
        Err(Error::field(field, "invalid"))
    }
}

async fn can_write(tx: &mut Tx, ws: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT app_can_write($1)")
        .bind(ws)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

async fn require_write(tx: &mut Tx, ws: Uuid) -> Result<(), Error> {
    if can_write(tx, ws).await? {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

/// The caller's personal workspace.
/// The person's own space, or the only one the transaction is about ([`bragnan_db::Db::within`]).
pub async fn personal_workspace(tx: &mut Tx) -> Result<Uuid, Error> {
    sqlx::query_scalar(
        "SELECT w.id FROM workspaces w WHERE w.id = ANY (app_workspaces())
           AND (w.id = app_space() OR (w.kind = 'personal' AND w.created_by = app_user()))",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(|| Error::new(ErrorKind::Internal, "The personal workspace is missing."))
}

pub async fn workspace_or_personal(tx: &mut Tx, ws: Option<Uuid>) -> Result<Uuid, Error> {
    match ws {
        Some(w) => {
            let member: bool = sqlx::query_scalar("SELECT $1 = ANY (app_workspaces())")
                .bind(w)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_err)?;
            if member { Ok(w) } else { Err(Error::not_found()) }
        }
        None => personal_workspace(tx).await,
    }
}

async fn event(tx: &mut Tx, task: &TaskRow, actor: Actor, kind: &str, data: Value) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO task_events (id, task_id, tenant_id, workspace_id, actor_user_id, by_agent, run_id, kind, data)
         SELECT $1, $2, tenant_id, workspace_id, $3, $4, $5, $6, $7 FROM tasks WHERE id = $2",
    )
    .bind(Uuid::now_v7())
    .bind(task.id)
    .bind(actor.user_id)
    .bind(actor.by_agent())
    .bind(actor.run_id)
    .bind(kind)
    .bind(data)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

// ── Lists and projects ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct TaskList {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub kind: ListKind,
    pub name: String,
    pub description: Option<String>,
    pub color: String,
    pub position: f64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub archived_at: Option<OffsetDateTime>,
    pub open_tasks: i64,
    pub done_tasks: i64,
    pub can_edit: bool,
}

const LIST_COLUMNS: &str = "l.id, l.workspace_id, l.kind, l.name, l.description, l.color, l.position, l.archived_at,
    (SELECT count(*) FROM tasks t WHERE t.list_id = l.id AND t.parent_id IS NULL AND t.status IN ('todo', 'in_progress')) AS open_tasks,
    (SELECT count(*) FROM tasks t WHERE t.list_id = l.id AND t.parent_id IS NULL AND t.status = 'done') AS done_tasks,
    app_can_write(l.workspace_id) AS can_edit
    FROM task_lists l";

pub async fn lists(tx: &mut Tx, include_archived: bool) -> Result<Vec<TaskList>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LIST_COLUMNS} WHERE ($1 OR l.archived_at IS NULL) ORDER BY l.archived_at NULLS FIRST, l.position, l.name"
    )))
    .bind(include_archived)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get_list(tx: &mut Tx, id: Uuid) -> Result<TaskList, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LIST_COLUMNS} WHERE l.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct ListFields {
    pub workspace_id: Option<Uuid>,
    pub kind: Option<ListKind>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub position: Option<f64>,
    pub archived: Option<bool>,
}

pub async fn create_list(tx: &mut Tx, f: ListFields) -> Result<TaskList, Error> {
    let ws = workspace_or_personal(tx, f.workspace_id).await?;
    require_write(tx, ws).await?;
    let name = clean("name", f.name.as_deref().unwrap_or(""), 120)?;
    let description = optional("description", f.description.as_deref(), 4000)?;
    let color = color("color", f.color.as_deref(), "violet")?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO task_lists (id, tenant_id, workspace_id, kind, name, description, color, position, created_by)
         VALUES ($1, app_tenant(), $2, $3, $4, $5, $6,
                 coalesce($7, (SELECT coalesce(max(position), 0) + 1 FROM task_lists WHERE workspace_id = $2)), app_user())",
    )
    .bind(id)
    .bind(ws)
    .bind(f.kind.unwrap_or(ListKind::List))
    .bind(name)
    .bind(description)
    .bind(color)
    .bind(f.position)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_list(tx, id).await
}

pub async fn update_list(tx: &mut Tx, id: Uuid, f: ListFields) -> Result<TaskList, Error> {
    let current = get_list(tx, id).await?;
    if !current.can_edit {
        return Err(Error::forbidden());
    }
    let name = match &f.name {
        Some(n) => Some(clean("name", n, 120)?),
        None => None,
    };
    let description = match &f.description {
        Some(d) => Some(optional("description", Some(d), 4000)?),
        None => None,
    };
    let color = match &f.color {
        Some(c) => Some(color("color", Some(c), "violet")?),
        None => None,
    };
    sqlx::query(
        "UPDATE task_lists SET name = coalesce($2, name), kind = coalesce($3, kind),
             description = CASE WHEN $4 THEN $5 ELSE description END, color = coalesce($6, color),
             position = coalesce($7, position),
             archived_at = CASE WHEN $8 IS NULL THEN archived_at WHEN $8 THEN coalesce(archived_at, now()) ELSE NULL END,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(name)
    .bind(f.kind)
    .bind(description.is_some())
    .bind(description.flatten())
    .bind(color)
    .bind(f.position)
    .bind(f.archived)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_list(tx, id).await
}

/// Deletes a list; its tasks go back to the inbox.
pub async fn delete_list(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let current = get_list(tx, id).await?;
    if !current.can_edit {
        return Err(Error::forbidden());
    }
    sqlx::query("DELETE FROM task_lists WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ── Labels ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Label {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub color: String,
    pub tasks: i64,
}

pub async fn labels(tx: &mut Tx) -> Result<Vec<Label>, Error> {
    sqlx::query_as(
        "SELECT b.id, b.workspace_id, b.name, b.color,
                (SELECT count(*) FROM task_label_links k WHERE k.label_id = b.id) AS tasks
         FROM task_labels b ORDER BY lower(b.name)",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct LabelFields {
    pub workspace_id: Option<Uuid>,
    pub name: Option<String>,
    pub color: Option<String>,
}

async fn get_label(tx: &mut Tx, id: Uuid) -> Result<Label, Error> {
    sqlx::query_as(
        "SELECT b.id, b.workspace_id, b.name, b.color,
                (SELECT count(*) FROM task_label_links k WHERE k.label_id = b.id) AS tasks
         FROM task_labels b WHERE b.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn create_label(tx: &mut Tx, f: LabelFields) -> Result<Label, Error> {
    let ws = workspace_or_personal(tx, f.workspace_id).await?;
    require_write(tx, ws).await?;
    let name = clean("name", f.name.as_deref().unwrap_or(""), 60)?;
    let color = color("color", f.color.as_deref(), "grey")?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO task_labels (id, tenant_id, workspace_id, name, color) VALUES ($1, app_tenant(), $2, $3, $4)",
    )
    .bind(id)
    .bind(ws)
    .bind(name)
    .bind(color)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        let e = db_err(e);
        if e.kind == ErrorKind::Conflict { Error::field("name", "taken") } else { e }
    })?;
    get_label(tx, id).await
}

pub async fn update_label(tx: &mut Tx, id: Uuid, f: LabelFields) -> Result<Label, Error> {
    let l = get_label(tx, id).await?;
    require_write(tx, l.workspace_id).await?;
    let name = match &f.name {
        Some(n) => Some(clean("name", n, 60)?),
        None => None,
    };
    let color = match &f.color {
        Some(c) => Some(color("color", Some(c), "grey")?),
        None => None,
    };
    sqlx::query(
        "UPDATE task_labels SET name = coalesce($2, name), color = coalesce($3, color) WHERE id = $1",
    )
    .bind(id)
    .bind(name)
    .bind(color)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        let e = db_err(e);
        if e.kind == ErrorKind::Conflict {
            Error::field("name", "taken")
        } else {
            e
        }
    })?;
    get_label(tx, id).await
}

pub async fn delete_label(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let l = get_label(tx, id).await?;
    require_write(tx, l.workspace_id).await?;
    sqlx::query("DELETE FROM task_labels WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ── Tasks ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct TaskRow {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub list_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub title: String,
    pub notes: Option<String>,
    pub status: Status,
    /// 0 none, 1 low, 2 medium, 3 high, 4 urgent.
    pub priority: i16,
    #[serde(with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
    pub due_has_time: bool,
    /// Marked done, it comes back this often.
    pub repeat: Option<Repeat>,
    pub progress: i16,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_agent: bool,
    pub position: f64,
    pub needs_review: bool,
    pub created_by: Option<Uuid>,
    pub created_by_agent: bool,
    pub created_run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub completed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    pub label_ids: Vec<Uuid>,
    pub subtasks_total: i64,
    pub subtasks_done: i64,
    /// Waits for at least one unfinished task.
    pub blocked: bool,
    pub links: i64,
    /// The caller has a pending reminder on it.
    pub has_reminder: bool,
    /// Where the assistant stands with it, when it does it by itself.
    pub work: Option<alone::State>,
    pub can_edit: bool,
}

const TASK_COLUMNS: &str = "t.id, t.workspace_id, t.list_id, t.parent_id, t.title, t.notes, t.status, t.priority,
    t.due_at, t.due_has_time, t.repeat, t.progress, t.assignee_user_id, t.assignee_agent, t.position, t.needs_review,
    t.created_by, t.created_by_agent, t.created_run_id, t.completed_at, t.created_at, t.updated_at,
    coalesce((SELECT array_agg(k.label_id ORDER BY k.label_id) FROM task_label_links k WHERE k.task_id = t.id), '{}') AS label_ids,
    (SELECT count(*) FROM tasks s WHERE s.parent_id = t.id) AS subtasks_total,
    (SELECT count(*) FROM tasks s WHERE s.parent_id = t.id AND s.status = 'done') AS subtasks_done,
    EXISTS (SELECT 1 FROM task_dependencies d JOIN tasks o ON o.id = d.depends_on
            WHERE d.task_id = t.id AND o.status IN ('todo', 'in_progress')) AS blocked,
    (SELECT count(*) FROM task_links l WHERE l.task_id = t.id) AS links,
    EXISTS (SELECT 1 FROM task_reminders r WHERE r.task_id = t.id AND r.user_id = app_user() AND r.sent_at IS NULL) AS has_reminder,
    (SELECT w.state FROM task_works w WHERE w.task_id = t.id) AS work,
    app_can_write(t.workspace_id) AS can_edit
    FROM tasks t";

/// Where to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    /// Tasks without a list (and not subtasks).
    Inbox,
    List(Uuid),
    /// Children of a task.
    Subtasks(Uuid),
    /// Every top-level task.
    #[default]
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssigneeFilter {
    Me,
    User(Uuid),
    /// Assigned to an agent.
    Agent,
    Nobody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Position,
    Due,
    Priority,
    Updated,
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub workspace_id: Option<Uuid>,
    pub place: Place,
    /// Empty: every status.
    pub statuses: Vec<Status>,
    pub label_id: Option<Uuid>,
    pub assignee: Option<AssigneeFilter>,
    pub due_before: Option<OffsetDateTime>,
    pub due_after: Option<OffsetDateTime>,
    pub needs_review: Option<bool>,
    pub q: Option<String>,
    pub sort: Sort,
    pub limit: i64,
}

pub async fn list(tx: &mut Tx, f: &Filter) -> Result<Vec<TaskRow>, Error> {
    let (place, place_id) = match f.place {
        Place::Inbox => ("inbox", None),
        Place::List(id) => ("list", Some(id)),
        Place::Subtasks(id) => ("subtasks", Some(id)),
        Place::All => ("all", None),
    };
    let (assignee, assignee_id) = match f.assignee {
        None => ("any", None),
        Some(AssigneeFilter::Me) => ("me", None),
        Some(AssigneeFilter::User(u)) => ("user", Some(u)),
        Some(AssigneeFilter::Agent) => ("agent", None),
        Some(AssigneeFilter::Nobody) => ("nobody", None),
    };
    let statuses: Vec<&str> = f.statuses.iter().map(|s| s.as_str()).collect();
    let order = match f.sort {
        Sort::Position => "t.position, t.created_at",
        Sort::Due => "t.due_at NULLS LAST, t.priority DESC, t.position",
        Sort::Priority => "t.priority DESC, t.due_at NULLS LAST, t.position",
        Sort::Updated => "t.updated_at DESC",
    };
    let q = f.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TASK_COLUMNS}
         WHERE ($1::uuid IS NULL OR t.workspace_id = $1)
           AND CASE $2 WHEN 'inbox' THEN t.list_id IS NULL AND t.parent_id IS NULL
                       WHEN 'list' THEN t.list_id = $3 AND t.parent_id IS NULL
                       WHEN 'subtasks' THEN t.parent_id = $3
                       ELSE t.parent_id IS NULL END
           AND (cardinality($4::text[]) = 0 OR t.status::text = ANY ($4))
           AND ($5::uuid IS NULL OR EXISTS (SELECT 1 FROM task_label_links k WHERE k.task_id = t.id AND k.label_id = $5))
           AND CASE $6 WHEN 'me' THEN t.assignee_user_id = app_user() AND NOT t.assignee_agent
                       WHEN 'user' THEN t.assignee_user_id = $7
                       WHEN 'agent' THEN t.assignee_agent
                       WHEN 'nobody' THEN t.assignee_user_id IS NULL AND NOT t.assignee_agent
                       ELSE true END
           AND ($8::timestamptz IS NULL OR t.due_at < $8)
           AND ($9::timestamptz IS NULL OR t.due_at >= $9)
           AND ($10::boolean IS NULL OR t.needs_review = $10)
           AND ($11::text IS NULL OR t.tsv @@ plainto_tsquery('simple', $11) OR t.title ILIKE '%' || $12 || '%')
         ORDER BY {order} LIMIT $13"
    )))
    .bind(f.workspace_id)
    .bind(place)
    .bind(place_id)
    .bind(&statuses)
    .bind(f.label_id)
    .bind(assignee)
    .bind(assignee_id)
    .bind(f.due_before)
    .bind(f.due_after)
    .bind(f.needs_review)
    .bind(q)
    .bind(q.map(|q| q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")))
    .bind(if f.limit <= 0 { 200 } else { f.limit.min(500) })
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<TaskRow, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TASK_COLUMNS} WHERE t.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct TaskRef {
    pub id: Uuid,
    pub title: String,
    pub status: Status,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Link {
    pub id: Uuid,
    pub kind: LinkKind,
    pub target_id: Option<Uuid>,
    pub url: Option<String>,
    pub title: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Reminder {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub remind_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub sent_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct TaskDetail {
    #[serde(flatten)]
    pub task: TaskRow,
    pub subtasks: Vec<TaskRow>,
    /// Tasks this one waits for.
    pub depends_on: Vec<TaskRef>,
    /// Tasks waiting for this one.
    pub blocking: Vec<TaskRef>,
    pub link_list: Vec<Link>,
    /// The caller's reminders.
    pub reminders: Vec<Reminder>,
    pub parent: Option<TaskRef>,
    /// The assistant does it by itself, or did.
    pub alone: Option<alone::Work>,
}

pub async fn detail(tx: &mut Tx, id: Uuid) -> Result<TaskDetail, Error> {
    let task = get(tx, id).await?;
    let subtasks = list(
        tx,
        &Filter {
            place: Place::Subtasks(id),
            ..Default::default()
        },
    )
    .await?;
    let depends_on = sqlx::query_as(
        "SELECT o.id, o.title, o.status FROM task_dependencies d JOIN tasks o ON o.id = d.depends_on
         WHERE d.task_id = $1 ORDER BY o.title",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let blocking = sqlx::query_as(
        "SELECT o.id, o.title, o.status FROM task_dependencies d JOIN tasks o ON o.id = d.task_id
         WHERE d.depends_on = $1 ORDER BY o.title",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let link_list = sqlx::query_as(
        "SELECT id, kind, target_id, url, title, created_at FROM task_links WHERE task_id = $1 ORDER BY created_at",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let reminders = sqlx::query_as(
        "SELECT id, remind_at, sent_at FROM task_reminders WHERE task_id = $1 AND user_id = app_user() ORDER BY remind_at",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let parent = match task.parent_id {
        Some(p) => sqlx::query_as("SELECT id, title, status FROM tasks WHERE id = $1")
            .bind(p)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?,
        None => None,
    };
    let alone = alone::of(tx, id).await?;
    Ok(TaskDetail {
        task,
        subtasks,
        depends_on,
        blocking,
        link_list,
        reminders,
        parent,
        alone,
    })
}

/// Fields of a new task or of a change. `None` leaves a field as it is; `Some(None)` clears it.
#[derive(Debug, Clone, Default)]
pub struct Fields {
    pub title: Option<String>,
    pub notes: Option<Option<String>>,
    pub status: Option<Status>,
    pub priority: Option<i16>,
    pub due: Option<Option<Due>>,
    /// Needs a due date; a subtask comes back with its task.
    pub repeat: Option<Option<Repeat>>,
    pub progress: Option<i16>,
    pub list_id: Option<Option<Uuid>>,
    pub parent_id: Option<Option<Uuid>>,
    pub assignee_user_id: Option<Option<Uuid>>,
    pub assignee_agent: Option<bool>,
    pub position: Option<f64>,
    /// Replaces the labels.
    pub label_ids: Option<Vec<Uuid>>,
    /// `Some(false)` accepts a task the agent proposed.
    pub needs_review: Option<bool>,
}

fn check_fields(f: &Fields) -> Result<(), Error> {
    if let Some(p) = f.priority
        && !(0..=4).contains(&p)
    {
        return Err(Error::field("priority", "out_of_range"));
    }
    if let Some(p) = f.progress
        && !(0..=100).contains(&p)
    {
        return Err(Error::field("progress", "out_of_range"));
    }
    if let Some(p) = f.position
        && !p.is_finite()
    {
        return Err(Error::field("position", "invalid"));
    }
    if f.label_ids.as_ref().is_some_and(|l| l.len() > MAX_LABELS) {
        return Err(Error::field("label_ids", "too_many"));
    }
    Ok(())
}

/// Whether making `parent` the parent of `task` would create a loop.
async fn parent_loops(tx: &mut Tx, task: Uuid, parent: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar(
        "WITH RECURSIVE up(id, depth) AS (
             SELECT $2::uuid, 0
             UNION ALL SELECT t.parent_id, up.depth + 1 FROM tasks t JOIN up ON t.id = up.id
             WHERE t.parent_id IS NOT NULL AND up.depth < 100)
         SELECT EXISTS (SELECT 1 FROM up WHERE id = $1)",
    )
    .bind(task)
    .bind(parent)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

async fn unfinished_dependencies(tx: &mut Tx, id: Uuid) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT o.title FROM task_dependencies d JOIN tasks o ON o.id = d.depends_on
         WHERE d.task_id = $1 AND o.status IN ('todo', 'in_progress') ORDER BY o.title LIMIT 5",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

async fn set_labels(tx: &mut Tx, task: &TaskRow, labels: &[Uuid]) -> Result<(), Error> {
    sqlx::query("DELETE FROM task_label_links WHERE task_id = $1")
        .bind(task.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    // Labels of another workspace (or invisible ones) are refused by the composite foreign key.
    sqlx::query(
        "INSERT INTO task_label_links (task_id, label_id, tenant_id, workspace_id)
         SELECT $1, l, app_tenant(), $2 FROM unnest($3::uuid[]) AS l ON CONFLICT DO NOTHING",
    )
    .bind(task.id)
    .bind(task.workspace_id)
    .bind(labels)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        let e = db_err(e);
        if e.kind == ErrorKind::BadRequest {
            Error::field("label_ids", "unknown")
        } else {
            e
        }
    })?;
    Ok(())
}

async fn notify_assignee(tx: &mut Tx, task: &TaskRow, actor: Actor, event_key: Uuid) -> Result<(), Error> {
    let Some(assignee) = task.assignee_user_id else {
        return Ok(());
    };
    if assignee == actor.user_id || !task.status.open() {
        return Ok(());
    }
    notify::notify(
        tx,
        notify::New {
            user_id: assignee,
            kind: "task.assigned",
            title: task.title.clone(),
            body: None,
            subject: json!({ "kind": "task", "id": task.id }),
            priority: if task.priority >= 3 {
                notify::Priority::High
            } else {
                notify::Priority::Normal
            },
            group_key: Some("task.assigned".into()),
            dedup_key: Some(format!("task.assigned:{}:{event_key}", task.id)),
        },
    )
    .await?;
    Ok(())
}

/// The day of the month a repeating task keeps; an error when it cannot repeat.
async fn repeat_day(
    tx: &mut Tx,
    repeat: Option<Repeat>,
    due: Option<OffsetDateTime>,
    subtask: bool,
) -> Result<Option<i16>, Error> {
    if repeat.is_none() {
        return Ok(None);
    }
    if subtask {
        return Err(Error::field("repeat", "invalid"));
    }
    let due = due.ok_or_else(|| Error::field("due", "required"))?;
    let (_, day) = repeat::local(tx, due).await?;
    Ok(Some(day.day().into()))
}

pub struct NewTask {
    pub workspace_id: Option<Uuid>,
    pub title: String,
    pub fields: Fields,
    /// Proposed by the agent without being asked: waits in the inbox for review.
    pub proposed: bool,
}

pub async fn create(tx: &mut Tx, actor: Actor, n: NewTask) -> Result<TaskRow, Error> {
    let f = n.fields;
    check_fields(&f)?;
    let title = clean("title", &n.title, 300)?;
    let notes = optional("notes", f.notes.clone().flatten().as_deref(), 20000)?;
    // A subtask lives in its parent's workspace and list.
    let parent = match f.parent_id.flatten() {
        Some(p) => Some(
            get(tx, p)
                .await
                .map_err(|_| Error::field("parent_id", "unknown"))?,
        ),
        None => None,
    };
    let list = match f.list_id.flatten() {
        Some(l) => Some(
            get_list(tx, l)
                .await
                .map_err(|_| Error::field("list_id", "unknown"))?,
        ),
        None => None,
    };
    let ws = match (&parent, &list) {
        (Some(p), _) => p.workspace_id,
        (None, Some(l)) => l.workspace_id,
        (None, None) => workspace_or_personal(tx, n.workspace_id).await?,
    };
    if n.workspace_id.is_some_and(|w| w != ws) || list.as_ref().is_some_and(|l| l.workspace_id != ws) {
        return Err(Error::field("list_id", "other_workspace"));
    }
    require_write(tx, ws).await?;
    let list_id = parent.as_ref().map_or(list.as_ref().map(|l| l.id), |p| p.list_id);
    let due = match f.due.flatten() {
        Some(d) => Some(d.resolve(tx).await?),
        None => None,
    };
    let status = f.status.unwrap_or(Status::Todo);
    let repeat = f.repeat.flatten();
    let repeat_day = repeat_day(tx, repeat, due.map(|d| d.0), parent.is_some()).await?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO tasks (id, tenant_id, workspace_id, list_id, parent_id, title, notes, status, priority, due_at,
                            due_has_time, progress, assignee_user_id, assignee_agent, position, needs_review,
                            created_by, created_by_agent, created_run_id, repeat, repeat_day, completed_at)
         VALUES ($1, app_tenant(), $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                 coalesce($14, (SELECT coalesce(max(position), 0) + 1 FROM tasks
                                WHERE workspace_id = $2 AND list_id IS NOT DISTINCT FROM $3
                                  AND parent_id IS NOT DISTINCT FROM $4)),
                 $15, app_user(), $16, $17, $18, $19, CASE WHEN $7 = 'done'::task_status THEN now() END)",
    )
    .bind(id)
    .bind(ws)
    .bind(list_id)
    .bind(parent.as_ref().map(|p| p.id))
    .bind(&title)
    .bind(notes)
    .bind(status)
    .bind(f.priority.unwrap_or(0))
    .bind(due.map(|d| d.0))
    .bind(due.is_some_and(|d| d.1))
    .bind(f.progress.unwrap_or(0))
    .bind(f.assignee_user_id.flatten())
    .bind(f.assignee_agent.unwrap_or(false))
    .bind(f.position)
    .bind(n.proposed)
    .bind(actor.by_agent())
    .bind(actor.run_id)
    .bind(repeat)
    .bind(repeat_day)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        let e = db_err(e);
        if e.kind == ErrorKind::BadRequest { Error::field("assignee_user_id", "not_member") } else { e }
    })?;
    let mut task = get(tx, id).await?;
    if let Some(labels) = &f.label_ids {
        set_labels(tx, &task, labels).await?;
        task = get(tx, id).await?;
    }
    event(
        tx,
        &task,
        actor,
        "created",
        json!({ "title": task.title, "proposed": n.proposed }),
    )
    .await?;
    notify_assignee(tx, &task, actor, id).await?;
    Ok(task)
}

fn change(changes: &mut Map<String, Value>, field: &str, from: Value, to: Value) {
    if from != to {
        changes.insert(field.into(), json!({ "from": from, "to": to }));
    }
}

/// Whoever changes a task has seen it: what they were told about it is read. What their agent changes by
/// itself, they have not seen.
async fn seen(tx: &mut Tx, actor: Actor, id: Uuid) -> Result<(), Error> {
    if actor.by_agent() {
        return Ok(());
    }
    notify::follow::opened(tx, "task", Some(&id.to_string()))
        .await
        .map(|_| ())
}

pub async fn update(tx: &mut Tx, actor: Actor, id: Uuid, f: Fields) -> Result<TaskRow, Error> {
    seen(tx, actor, id).await?;
    check_fields(&f)?;
    let before = get(tx, id).await?;
    if !before.can_edit {
        return Err(Error::forbidden());
    }
    let title = match &f.title {
        Some(t) => clean("title", t, 300)?,
        None => before.title.clone(),
    };
    let notes = match &f.notes {
        Some(n) => optional("notes", n.as_deref(), 20000)?,
        None => before.notes.clone(),
    };
    let status = f.status.unwrap_or(before.status);
    if status == Status::Done && before.status != Status::Done {
        if alone::is_its_own(tx, actor, id).await? {
            return Err(Error::new(
                ErrorKind::Conflict,
                "You do this task by yourself: the user reads what you did and marks it done.",
            ));
        }
        let waiting = unfinished_dependencies(tx, id).await?;
        if !waiting.is_empty() {
            return Err(Error::new(
                ErrorKind::Conflict,
                format!("This task waits for: {}.", waiting.join(", ")),
            ));
        }
    }
    let parent_id = match f.parent_id {
        Some(Some(p)) => {
            let parent = get(tx, p)
                .await
                .map_err(|_| Error::field("parent_id", "unknown"))?;
            if parent.workspace_id != before.workspace_id {
                return Err(Error::field("parent_id", "other_workspace"));
            }
            if parent_loops(tx, id, p).await? {
                return Err(Error::field("parent_id", "loop"));
            }
            Some(p)
        }
        Some(None) => None,
        None => before.parent_id,
    };
    let list_id = match f.list_id {
        Some(Some(l)) => {
            let list = get_list(tx, l)
                .await
                .map_err(|_| Error::field("list_id", "unknown"))?;
            if list.workspace_id != before.workspace_id {
                return Err(Error::field("list_id", "other_workspace"));
            }
            Some(l)
        }
        Some(None) => None,
        None => before.list_id,
    };
    let (due_at, due_has_time) = match f.due {
        Some(Some(d)) => {
            let (at, has_time) = d.resolve(tx).await?;
            (Some(at), has_time)
        }
        Some(None) => (None, false),
        None => (before.due_at, before.due_has_time),
    };
    // Without its date, a task no longer comes back.
    let repeat = match f.repeat {
        Some(r) => r,
        None => before.repeat.filter(|_| due_at.is_some() && parent_id.is_none()),
    };
    let day = repeat_day(tx, repeat, due_at, parent_id.is_some()).await?;
    // The day that was chosen stays until another date is.
    let new_day = day.filter(|_| due_at != before.due_at || before.repeat.is_none());
    let assignee = f.assignee_user_id.unwrap_or(before.assignee_user_id);
    let assignee_agent = f.assignee_agent.unwrap_or(before.assignee_agent);
    let priority = f.priority.unwrap_or(before.priority);
    let progress = match (f.progress, f.status) {
        (Some(p), _) => p,
        (None, Some(Status::Done)) => 100,
        _ => before.progress,
    };
    let needs_review = f.needs_review.unwrap_or(before.needs_review);
    sqlx::query(
        "UPDATE tasks SET title = $2, notes = $3, status = $4, priority = $5, due_at = $6, due_has_time = $7,
             progress = $8, list_id = $9, parent_id = $10, assignee_user_id = $11, assignee_agent = $12,
             position = coalesce($13, position), needs_review = $14,
             repeat = $15, repeat_day = CASE WHEN $15 IS NOT NULL THEN coalesce($16, repeat_day) END,
             completed_at = CASE WHEN $4 = 'done'::task_status THEN coalesce(completed_at, now()) END,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(&notes)
    .bind(status)
    .bind(priority)
    .bind(due_at)
    .bind(due_has_time)
    .bind(progress)
    .bind(list_id)
    .bind(parent_id)
    .bind(assignee)
    .bind(assignee_agent)
    .bind(f.position)
    .bind(needs_review)
    .bind(repeat)
    .bind(new_day)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        let e = db_err(e);
        if e.kind == ErrorKind::BadRequest {
            Error::field("assignee_user_id", "not_member")
        } else {
            e
        }
    })?;
    // Subtasks follow their parent into another list.
    if list_id != before.list_id {
        sqlx::query(
            "WITH RECURSIVE sub(id) AS (SELECT id FROM tasks WHERE parent_id = $1
                 UNION ALL SELECT t.id FROM tasks t JOIN sub ON t.parent_id = sub.id)
             UPDATE tasks SET list_id = $2, updated_at = now() WHERE id IN (SELECT id FROM sub)",
        )
        .bind(id)
        .bind(list_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    let mut task = get(tx, id).await?;
    if let Some(labels) = &f.label_ids {
        set_labels(tx, &task, labels).await?;
        task = get(tx, id).await?;
    }
    let mut changes = Map::new();
    change(&mut changes, "title", json!(before.title), json!(task.title));
    // Notes can be long and personal: the event says they changed, not what they say.
    if before.notes != task.notes {
        changes.insert("notes".into(), json!({ "edited": true }));
    }
    change(&mut changes, "status", json!(before.status), json!(task.status));
    change(
        &mut changes,
        "priority",
        json!(before.priority),
        json!(task.priority),
    );
    change(
        &mut changes,
        "due_at",
        json!(before.due_at.map(|d| d.unix_timestamp())),
        json!(task.due_at.map(|d| d.unix_timestamp())),
    );
    change(&mut changes, "repeat", json!(before.repeat), json!(task.repeat));
    change(
        &mut changes,
        "progress",
        json!(before.progress),
        json!(task.progress),
    );
    change(
        &mut changes,
        "list_id",
        json!(before.list_id),
        json!(task.list_id),
    );
    change(
        &mut changes,
        "parent_id",
        json!(before.parent_id),
        json!(task.parent_id),
    );
    change(
        &mut changes,
        "assignee_user_id",
        json!(before.assignee_user_id),
        json!(task.assignee_user_id),
    );
    change(
        &mut changes,
        "assignee_agent",
        json!(before.assignee_agent),
        json!(task.assignee_agent),
    );
    change(
        &mut changes,
        "label_ids",
        json!(before.label_ids),
        json!(task.label_ids),
    );
    if before.needs_review && !task.needs_review {
        changes.insert("accepted".into(), json!(true));
    }
    if !changes.is_empty() {
        let kind =
            if changes.contains_key("status") && changes.keys().all(|k| k == "status" || k == "progress") {
                "status"
            } else {
                "updated"
            };
        event(tx, &task, actor, kind, Value::Object(changes)).await?;
    }
    alone::changed(tx, actor, &before, &task).await?;
    if task.assignee_user_id != before.assignee_user_id {
        notify_assignee(tx, &task, actor, Uuid::now_v7()).await?;
    }
    if task.status == Status::Done && before.status != Status::Done {
        repeat::follow(tx, actor, &task).await?;
        task = get(tx, id).await?;
    } else if before.status == Status::Done && task.status.open() {
        repeat::take_back(tx, actor, id).await?;
        task = get(tx, id).await?;
    }
    // Its work may have been stopped since it was read.
    if task.work.is_some() {
        task = get(tx, id).await?;
    }
    Ok(task)
}

/// Deletes a task and its subtasks. The deletion is kept in the audit log (titles are not).
pub async fn delete(tx: &mut Tx, actor: Actor, id: Uuid) -> Result<(), Error> {
    seen(tx, actor, id).await?;
    let task = get(tx, id).await?;
    if !task.can_edit {
        return Err(Error::forbidden());
    }
    let removed: i64 = sqlx::query_scalar(
        "WITH RECURSIVE sub(id) AS (SELECT $1::uuid UNION ALL SELECT t.id FROM tasks t JOIN sub ON t.parent_id = sub.id)
         SELECT count(*) FROM sub",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("DELETE FROM tasks WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let tenant: Uuid = sqlx::query_scalar("SELECT app_tenant()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(tenant),
            actor_type: if actor.by_agent() { "agent" } else { "user" },
            actor_id: Some(actor.user_id),
            target_type: Some("task"),
            target_id: Some(id.to_string()),
            metadata: json!({ "workspace_id": task.workspace_id, "tasks_removed": removed, "run_id": actor.run_id }),
            ..AuditEntry::new("task.delete", "success")
        },
    )
    .await
}

// ── Dependencies ───────────────────────────────────────────────────────────

/// `id` waits for `depends_on`. Refuses cycles and links across workspaces.
pub async fn add_dependency(tx: &mut Tx, actor: Actor, id: Uuid, depends_on: Uuid) -> Result<(), Error> {
    if id == depends_on {
        return Err(Error::field("depends_on", "self"));
    }
    let task = get(tx, id).await?;
    if !task.can_edit {
        return Err(Error::forbidden());
    }
    let other = get(tx, depends_on)
        .await
        .map_err(|_| Error::field("depends_on", "unknown"))?;
    if other.workspace_id != task.workspace_id {
        return Err(Error::field("depends_on", "other_workspace"));
    }
    // A cycle exists if `depends_on` already (transitively) waits for `id`.
    let cycle: bool = sqlx::query_scalar(
        "WITH RECURSIVE w(id, depth) AS (
             SELECT $1::uuid, 0
             UNION ALL SELECT d.depends_on, w.depth + 1 FROM task_dependencies d JOIN w ON d.task_id = w.id
             WHERE w.depth < 200)
         SELECT EXISTS (SELECT 1 FROM w WHERE id = $2)",
    )
    .bind(depends_on)
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if cycle {
        return Err(Error::field("depends_on", "cycle"));
    }
    let inserted = sqlx::query(
        "INSERT INTO task_dependencies (task_id, depends_on, tenant_id, workspace_id)
         VALUES ($1, $2, app_tenant(), $3) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(depends_on)
    .bind(task.workspace_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if inserted.rows_affected() > 0 {
        event(
            tx,
            &task,
            actor,
            "dependency_added",
            json!({ "depends_on": depends_on, "title": other.title }),
        )
        .await?;
    }
    Ok(())
}

pub async fn remove_dependency(tx: &mut Tx, actor: Actor, id: Uuid, depends_on: Uuid) -> Result<(), Error> {
    let task = get(tx, id).await?;
    if !task.can_edit {
        return Err(Error::forbidden());
    }
    let r = sqlx::query("DELETE FROM task_dependencies WHERE task_id = $1 AND depends_on = $2")
        .bind(id)
        .bind(depends_on)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if r.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    event(
        tx,
        &task,
        actor,
        "dependency_removed",
        json!({ "depends_on": depends_on }),
    )
    .await
}

// ── Links ──────────────────────────────────────────────────────────────────

/// The title of a link target the caller can see; `None` when it does not exist for them.
async fn target_title(tx: &mut Tx, kind: LinkKind, target: Uuid) -> Result<Option<String>, Error> {
    let sql = match kind {
        LinkKind::Run => {
            "SELECT coalesce(left(m.content, 120), 'Run') FROM runs r LEFT JOIN messages m ON m.id = r.input_message_id WHERE r.id = $1"
        }
        LinkKind::Memory => "SELECT left(content, 120) FROM memory_items WHERE id = $1",
        LinkKind::Source => "SELECT title FROM sources WHERE id = $1",
        LinkKind::Person => {
            "SELECT e.name FROM people p JOIN entities e ON e.id = p.entity_id WHERE p.entity_id = $1"
        }
        LinkKind::Context => "SELECT title FROM contexts WHERE id = $1",
        LinkKind::Url => return Ok(None),
    };
    sqlx::query_scalar(sql)
        .bind(target)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

pub struct NewLink {
    pub kind: LinkKind,
    pub target_id: Option<Uuid>,
    pub url: Option<String>,
    pub title: Option<String>,
}

pub async fn add_link(tx: &mut Tx, actor: Actor, id: Uuid, l: NewLink) -> Result<Link, Error> {
    let task = get(tx, id).await?;
    if !task.can_edit {
        return Err(Error::forbidden());
    }
    let given = optional("title", l.title.as_deref(), 300)?;
    let (target, url, title) = match l.kind {
        LinkKind::Url => {
            let url = l.url.as_deref().map(str::trim).unwrap_or("");
            if url.len() > 2000
                || !(url.starts_with("https://") || url.starts_with("http://"))
                || url.contains(char::is_whitespace)
            {
                return Err(Error::field("url", "invalid"));
            }
            (
                None,
                Some(url.to_string()),
                given.unwrap_or_else(|| url.chars().take(300).collect()),
            )
        }
        kind => {
            let Some(target) = l.target_id else {
                return Err(Error::field("target_id", "required"));
            };
            // The caller must see the target; a link never grants access to it.
            let Some(found) = target_title(tx, kind, target).await? else {
                return Err(Error::field("target_id", "unknown"));
            };
            let title = given.unwrap_or_else(|| found.chars().take(300).collect());
            (
                Some(target),
                None,
                if title.trim().is_empty() {
                    "Link".into()
                } else {
                    title
                },
            )
        }
    };
    let link_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO task_links (id, task_id, tenant_id, workspace_id, kind, target_id, url, title, created_by)
         VALUES ($1, $2, app_tenant(), $3, $4, $5, $6, $7, app_user())",
    )
    .bind(link_id)
    .bind(id)
    .bind(task.workspace_id)
    .bind(l.kind)
    .bind(target)
    .bind(&url)
    .bind(&title)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    event(
        tx,
        &task,
        actor,
        "link_added",
        json!({ "kind": l.kind, "title": title }),
    )
    .await?;
    sqlx::query_as("SELECT id, kind, target_id, url, title, created_at FROM task_links WHERE id = $1")
        .bind(link_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn remove_link(tx: &mut Tx, actor: Actor, id: Uuid, link_id: Uuid) -> Result<(), Error> {
    let task = get(tx, id).await?;
    if !task.can_edit {
        return Err(Error::forbidden());
    }
    let r = sqlx::query("DELETE FROM task_links WHERE id = $1 AND task_id = $2")
        .bind(link_id)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if r.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    event(tx, &task, actor, "link_removed", json!({ "link_id": link_id })).await
}

// ── Events ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct TaskEvent {
    pub id: Uuid,
    pub actor_user_id: Option<Uuid>,
    pub actor_name: Option<String>,
    pub by_agent: bool,
    pub run_id: Option<Uuid>,
    pub kind: String,
    #[schema(value_type = Object)]
    pub data: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn events(tx: &mut Tx, id: Uuid) -> Result<Vec<TaskEvent>, Error> {
    get(tx, id).await?;
    sqlx::query_as(
        "SELECT e.id, e.actor_user_id, u.display_name AS actor_name, e.by_agent, e.run_id, e.kind, e.data, e.created_at
         FROM task_events e LEFT JOIN users u ON u.id = e.actor_user_id
         WHERE e.task_id = $1 ORDER BY e.created_at, e.id LIMIT 500",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Members of a workspace who can be assigned a task.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Assignable {
    pub user_id: Uuid,
    pub display_name: String,
    pub workspace_id: Uuid,
}

pub async fn assignables(tx: &mut Tx) -> Result<Vec<Assignable>, Error> {
    sqlx::query_as(
        "SELECT m.user_id, u.display_name, m.workspace_id FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.workspace_id = ANY (app_workspaces()) AND m.role <> 'viewer' ORDER BY u.display_name",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_round_trip() {
        for s in [Status::Todo, Status::InProgress, Status::Done, Status::Cancelled] {
            assert_eq!(Status::parse(s.as_str()), Some(s));
        }
        assert!(Status::Todo.open() && !Status::Done.open());
    }

    #[test]
    fn field_checks() {
        assert!(
            check_fields(&Fields {
                priority: Some(5),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            check_fields(&Fields {
                progress: Some(101),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            check_fields(&Fields {
                position: Some(f64::NAN),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            check_fields(&Fields {
                priority: Some(4),
                progress: Some(100),
                ..Default::default()
            })
            .is_ok()
        );
        assert!(clean("title", "   ", 10).is_err());
        assert_eq!(
            optional("notes", Some("  "), 10).unwrap_or(Some("x".into())),
            None
        );
    }
}
