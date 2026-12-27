//! Tasks, lists, labels, reminders and the notification inbox (T-001, T-003).
//!
//! Everything runs in the caller's scope: row-level security shows the tasks of the caller's
//! workspaces and lets only owners, admins and members change them. The agent uses the same
//! functions through its tools.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::alone;
use bragnan_core::{Error, access::Capability};
use bragnan_db::{Tx, db_err};
use bragnan_notify::{self as notify, InboxFilter, Notification};
use bragnan_tasks::{
    self as tasks, Actor, Assignable, AssigneeFilter, Due, Fields, Filter, Label, LabelFields, Link,
    LinkKind, ListFields, NewLink, NewTask, Place, Reminder, Repeat, Sort, Status, TaskDetail, TaskEvent,
    TaskList, TaskRow, alone::Start, reminders,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::routes::memory::present;
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

fn parse_time(field: &str, s: &str) -> Result<time::OffsetDateTime, Error> {
    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
        .map_err(|_| Error::field(field, "invalid"))
}

// ── Tasks ──────────────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct TasksQuery {
    /// `inbox`, `list` (with `list_id`), `subtasks` (with `parent_id`) or `all` (default).
    pub place: Option<String>,
    pub list_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    /// Comma-separated: `todo`, `in_progress`, `done`, `cancelled`. Default: every status.
    pub status: Option<String>,
    pub label_id: Option<Uuid>,
    /// `me`, `agent`, `nobody` or a user id.
    pub assignee: Option<String>,
    /// RFC 3339.
    pub due_before: Option<String>,
    /// RFC 3339.
    pub due_after: Option<String>,
    /// Only tasks proposed by the agent and not yet accepted (`true`), or only accepted ones.
    pub review: Option<bool>,
    pub q: Option<String>,
    /// `position` (default), `due`, `priority` or `updated`.
    pub sort: Option<String>,
    pub limit: Option<i64>,
}

impl TasksQuery {
    fn filter(self) -> Result<Filter, Error> {
        let place = match self.place.as_deref().unwrap_or("all") {
            "inbox" => Place::Inbox,
            "list" => Place::List(self.list_id.ok_or_else(|| Error::field("list_id", "required"))?),
            "subtasks" => Place::Subtasks(
                self.parent_id
                    .ok_or_else(|| Error::field("parent_id", "required"))?,
            ),
            "all" => Place::All,
            _ => return Err(Error::field("place", "invalid")),
        };
        let statuses = match self.status.as_deref() {
            None | Some("") => vec![],
            Some(s) => s
                .split(',')
                .map(|p| Status::parse(p.trim()).ok_or_else(|| Error::field("status", "invalid")))
                .collect::<Result<_, _>>()?,
        };
        let assignee = match self.assignee.as_deref() {
            None | Some("") => None,
            Some("me") => Some(AssigneeFilter::Me),
            Some("agent") => Some(AssigneeFilter::Agent),
            Some("nobody") => Some(AssigneeFilter::Nobody),
            Some(id) => Some(AssigneeFilter::User(
                Uuid::parse_str(id).map_err(|_| Error::field("assignee", "invalid"))?,
            )),
        };
        let sort = match self.sort.as_deref().unwrap_or("position") {
            "position" => Sort::Position,
            "due" => Sort::Due,
            "priority" => Sort::Priority,
            "updated" => Sort::Updated,
            _ => return Err(Error::field("sort", "invalid")),
        };
        Ok(Filter {
            workspace_id: self.workspace_id,
            place,
            statuses,
            label_id: self.label_id,
            assignee,
            due_before: self
                .due_before
                .as_deref()
                .map(|s| parse_time("due_before", s))
                .transpose()?,
            due_after: self
                .due_after
                .as_deref()
                .map(|s| parse_time("due_after", s))
                .transpose()?,
            needs_review: self.review,
            q: self.q,
            sort,
            limit: self.limit.unwrap_or(200).clamp(1, 500),
        })
    }
}

#[utoipa::path(get, operation_id = "listTasks", path = "/api/v1/tasks", tag = "tasks", params(TasksQuery),
    responses((status = 200, body = Vec<TaskRow>), (status = 422, body = Problem)))]
pub async fn list_tasks(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<TasksQuery>,
) -> ApiResult<Json<Vec<TaskRow>>> {
    let filter = q.filter()?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = tasks::list(&mut tx, &filter).await?;
    commit(tx).await?;
    Ok(Json(rows))
}

#[derive(Deserialize, ToSchema)]
pub struct TaskRequest {
    /// Required when creating.
    pub title: Option<String>,
    /// When creating: the workspace (default: the personal one, or the list's).
    pub workspace_id: Option<Uuid>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub notes: Option<Option<String>>,
    pub status: Option<Status>,
    /// 0 none … 4 urgent.
    pub priority: Option<i16>,
    /// `YYYY-MM-DD` (all day, in the user's time zone) or RFC 3339; `null` removes it.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub due: Option<Option<String>>,
    /// Marked done, the task comes back this often; `null` for no more. Needs a due date, and a subtask
    /// comes back with its task.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Repeat>)]
    pub repeat: Option<Option<Repeat>>,
    pub progress: Option<i16>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Uuid>)]
    pub list_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Uuid>)]
    pub parent_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<Uuid>)]
    pub assignee_user_id: Option<Option<Uuid>>,
    pub assignee_agent: Option<bool>,
    /// With `assignee_agent`: when the assistant begins it by itself. Left out, a task that is left to it begins as
    /// soon as it can, or on its day when it repeats.
    pub start: Option<Start>,
    pub position: Option<f64>,
    pub label_ids: Option<Vec<Uuid>>,
    /// `false` accepts a task the agent proposed.
    pub needs_review: Option<bool>,
}

impl TaskRequest {
    fn fields(&self) -> Result<Fields, Error> {
        if let Some(Some(n)) = &self.notes
            && bragnan_core::redact::looks_like_secret(n)
        {
            return Err(Error::field("notes", "contains_secret"));
        }
        if self.needs_review == Some(true) {
            return Err(Error::field("needs_review", "invalid"));
        }
        let due = match &self.due {
            None => None,
            Some(None) => Some(None),
            Some(Some(s)) if s.trim().is_empty() => Some(None),
            Some(Some(s)) => Some(Some(Due::parse(s).ok_or_else(|| Error::field("due", "invalid"))?)),
        };
        Ok(Fields {
            title: self.title.clone(),
            notes: self.notes.clone(),
            status: self.status,
            priority: self.priority,
            due,
            repeat: self.repeat,
            progress: self.progress,
            list_id: self.list_id,
            parent_id: self.parent_id,
            assignee_user_id: self.assignee_user_id,
            assignee_agent: self.assignee_agent,
            position: self.position,
            label_ids: self.label_ids.clone(),
            needs_review: self.needs_review,
        })
    }
}

#[utoipa::path(post, operation_id = "createTask", path = "/api/v1/tasks", tag = "tasks", request_body = TaskRequest,
    responses((status = 201, body = TaskRow), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create_task(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<TaskRequest>,
) -> ApiResult<(StatusCode, Json<TaskRow>)> {
    let mut fields = req.fields()?;
    let title = fields.title.take().unwrap_or_default();
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let task = tasks::create(
        &mut tx,
        Actor::user(scope.user_id),
        NewTask {
            workspace_id: req.workspace_id,
            title,
            fields,
            proposed: false,
        },
    )
    .await?;
    let task = left(&state, &mut tx, scope.user_id, &task, false, req.start)
        .await?
        .unwrap_or(task);
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(task)))
}

/// What leaving a task to the assistant starts. A mark, and nothing more, where it does not do such tasks by
/// itself: unless the person said when, and is told why not.
async fn left(
    state: &AppState,
    tx: &mut Tx,
    user: Uuid,
    task: &TaskRow,
    was_left: bool,
    start: Option<Start>,
) -> Result<Option<TaskRow>, Error> {
    if !task.assignee_agent || !task.status.open() || (was_left && start.is_none()) {
        return Ok(None);
    }
    let on = state.cfg.features.has(tasks::alone::FEATURE);
    if start.is_none()
        && (!on
            || !alone::wanted(tx).await?
            || !bragnan_db::capabilities(tx).await?.has(Capability::Automations)
            || task.assignee_user_id.is_some_and(|u| u != user))
    {
        return Ok(None);
    }
    let start = start.unwrap_or(if task.repeat.is_some() {
        Start::Due
    } else {
        Start::Soon
    });
    alone::leave(tx, Actor::user(user), task.id, start, on).await?;
    tasks::get(tx, task.id).await.map(Some)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = TaskWorkRequest)]
pub struct WorkRequest {
    pub start: Start,
}

#[utoipa::path(post, operation_id = "startTaskWork", path = "/api/v1/tasks/{id}/work", tag = "tasks",
    params(("id" = Uuid, Path)), request_body = WorkRequest,
    responses((status = 200, body = TaskRow), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn start_work(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<WorkRequest>,
) -> ApiResult<Json<TaskRow>> {
    let scope = ctx.scope();
    let on = state.cfg.features.has(tasks::alone::FEATURE);
    let mut tx = state.db.scoped(scope).await?;
    alone::leave(&mut tx, Actor::user(scope.user_id), id, req.start, on).await?;
    let task = tasks::get(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(task))
}

#[utoipa::path(delete, operation_id = "stopTaskWork", path = "/api/v1/tasks/{id}/work", tag = "tasks",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = TaskRow), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn stop_work(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<TaskRow>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let task = tasks::alone::stop(&mut tx, Actor::user(scope.user_id), id).await?;
    commit(tx).await?;
    Ok(Json(task))
}

#[utoipa::path(get, operation_id = "getTask", path = "/api/v1/tasks/{id}", tag = "tasks",
    params(("id" = Uuid, Path)), responses((status = 200, body = TaskDetail), (status = 404, body = Problem)))]
pub async fn get_task(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<TaskDetail>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let d = tasks::detail(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(d))
}

#[utoipa::path(patch, operation_id = "updateTask", path = "/api/v1/tasks/{id}", tag = "tasks",
    params(("id" = Uuid, Path)), request_body = TaskRequest,
    responses((status = 200, body = TaskRow), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn update_task(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<TaskRequest>,
) -> ApiResult<Json<TaskRow>> {
    if req.workspace_id.is_some() {
        return Err(Error::field("workspace_id", "read_only").into());
    }
    let fields = req.fields()?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let before = tasks::get(&mut tx, id).await?;
    let task = tasks::update(&mut tx, Actor::user(scope.user_id), id, fields).await?;
    bragnan_agent::habits::task_changed(&mut tx, scope, &before, &task).await?;
    let task = left(
        &state,
        &mut tx,
        scope.user_id,
        &task,
        before.assignee_agent,
        req.start,
    )
    .await?
    .unwrap_or(task);
    commit(tx).await?;
    Ok(Json(task))
}

#[utoipa::path(delete, operation_id = "deleteTask", path = "/api/v1/tasks/{id}", tag = "tasks",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_task(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    tasks::delete(&mut tx, Actor::user(scope.user_id), id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, operation_id = "listTaskEvents", path = "/api/v1/tasks/{id}/events", tag = "tasks",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<TaskEvent>), (status = 404, body = Problem)))]
pub async fn task_events(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<TaskEvent>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let e = tasks::events(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(e))
}

#[derive(Deserialize, ToSchema)]
pub struct DependencyRequest {
    /// The task this one waits for.
    pub depends_on: Uuid,
}

#[utoipa::path(post, operation_id = "addTaskDependency", path = "/api/v1/tasks/{id}/dependencies", tag = "tasks",
    params(("id" = Uuid, Path)), request_body = DependencyRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn add_dependency(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<DependencyRequest>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    tasks::add_dependency(&mut tx, Actor::user(scope.user_id), id, req.depends_on).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, operation_id = "removeTaskDependency", path = "/api/v1/tasks/{id}/dependencies/{depends_on}",
    tag = "tasks", params(("id" = Uuid, Path), ("depends_on" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn remove_dependency(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, depends_on)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    tasks::remove_dependency(&mut tx, Actor::user(scope.user_id), id, depends_on).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct LinkRequest {
    pub kind: LinkKind,
    /// For every kind but `url`.
    pub target_id: Option<Uuid>,
    /// For `url`: http(s) only.
    pub url: Option<String>,
    /// Default: the target's title.
    pub title: Option<String>,
}

#[utoipa::path(post, operation_id = "addTaskLink", path = "/api/v1/tasks/{id}/links", tag = "tasks",
    params(("id" = Uuid, Path)), request_body = LinkRequest,
    responses((status = 201, body = Link), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn add_link(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<LinkRequest>,
) -> ApiResult<(StatusCode, Json<Link>)> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let link = tasks::add_link(
        &mut tx,
        Actor::user(scope.user_id),
        id,
        NewLink {
            kind: req.kind,
            target_id: req.target_id,
            url: req.url,
            title: req.title,
        },
    )
    .await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(link)))
}

#[utoipa::path(delete, operation_id = "removeTaskLink", path = "/api/v1/tasks/{id}/links/{link_id}", tag = "tasks",
    params(("id" = Uuid, Path), ("link_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn remove_link(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, link_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    tasks::remove_link(&mut tx, Actor::user(scope.user_id), id, link_id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct ReminderRequest {
    /// RFC 3339.
    pub remind_at: String,
}

#[utoipa::path(post, operation_id = "addTaskReminder", path = "/api/v1/tasks/{id}/reminders", tag = "tasks",
    params(("id" = Uuid, Path)), request_body = ReminderRequest,
    responses((status = 201, body = Reminder), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn add_reminder(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ReminderRequest>,
) -> ApiResult<(StatusCode, Json<Reminder>)> {
    let at = parse_time("remind_at", &req.remind_at)?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let r = reminders::add(&mut tx, Actor::user(scope.user_id), id, at).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(r)))
}

#[utoipa::path(delete, operation_id = "removeTaskReminder", path = "/api/v1/tasks/{id}/reminders/{reminder_id}",
    tag = "tasks", params(("id" = Uuid, Path), ("reminder_id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove_reminder(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, reminder_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    reminders::remove(&mut tx, id, reminder_id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, operation_id = "listTaskAssignables", path = "/api/v1/tasks/assignables", tag = "tasks",
    responses((status = 200, body = Vec<Assignable>)))]
pub async fn assignables(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<Assignable>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = tasks::assignables(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(a))
}

// ── Lists and labels ───────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct ListsQuery {
    pub archived: Option<bool>,
}

#[utoipa::path(get, operation_id = "listTaskLists", path = "/api/v1/task-lists", tag = "tasks", params(ListsQuery),
    responses((status = 200, body = Vec<TaskList>)))]
pub async fn list_lists(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListsQuery>,
) -> ApiResult<Json<Vec<TaskList>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let l = tasks::lists(&mut tx, q.archived.unwrap_or(false)).await?;
    commit(tx).await?;
    Ok(Json(l))
}

#[utoipa::path(post, operation_id = "createTaskList", path = "/api/v1/task-lists", tag = "tasks", request_body = ListFields,
    responses((status = 201, body = TaskList), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create_list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ListFields>,
) -> ApiResult<(StatusCode, Json<TaskList>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let l = tasks::create_list(&mut tx, req).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(l)))
}

#[utoipa::path(patch, operation_id = "updateTaskList", path = "/api/v1/task-lists/{id}", tag = "tasks",
    params(("id" = Uuid, Path)), request_body = ListFields,
    responses((status = 200, body = TaskList), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn update_list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ListFields>,
) -> ApiResult<Json<TaskList>> {
    if req.workspace_id.is_some() {
        return Err(Error::field("workspace_id", "read_only").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let l = tasks::update_list(&mut tx, id, req).await?;
    commit(tx).await?;
    Ok(Json(l))
}

#[utoipa::path(delete, operation_id = "deleteTaskList", path = "/api/v1/task-lists/{id}", tag = "tasks",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    tasks::delete_list(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, operation_id = "listTaskLabels", path = "/api/v1/task-labels", tag = "tasks",
    responses((status = 200, body = Vec<Label>)))]
pub async fn list_labels(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Label>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let l = tasks::labels(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(l))
}

#[utoipa::path(post, operation_id = "createTaskLabel", path = "/api/v1/task-labels", tag = "tasks", request_body = LabelFields,
    responses((status = 201, body = Label), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create_label(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<LabelFields>,
) -> ApiResult<(StatusCode, Json<Label>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let l = tasks::create_label(&mut tx, req).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(l)))
}

#[utoipa::path(patch, operation_id = "updateTaskLabel", path = "/api/v1/task-labels/{id}", tag = "tasks",
    params(("id" = Uuid, Path)), request_body = LabelFields,
    responses((status = 200, body = Label), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update_label(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<LabelFields>,
) -> ApiResult<Json<Label>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let l = tasks::update_label(&mut tx, id, req).await?;
    commit(tx).await?;
    Ok(Json(l))
}

#[utoipa::path(delete, operation_id = "deleteTaskLabel", path = "/api/v1/task-labels/{id}", tag = "tasks",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_label(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    tasks::delete_label(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Notifications ──────────────────────────────────────────────────────────

#[derive(Deserialize, IntoParams)]
pub struct InboxQuery {
    pub unread: Option<bool>,
    /// RFC 3339: older than this (paging).
    pub before: Option<String>,
    /// Only this subject's messages (ADR-0068).
    pub subject: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct Inbox {
    pub items: Vec<Notification>,
    pub unread: i64,
    /// Approvals waiting for the user (shown with notifications).
    pub pending_approvals: i64,
    /// What people asked for and the role of the user covers (ADR-0140).
    pub pending_proposals: i64,
}

async fn pending_approvals(tx: &mut Tx) -> Result<i64, Error> {
    bragnan_db::sqlx::query_scalar(
        "SELECT count(*) FROM approvals WHERE user_id = app_user() AND status = 'pending' AND expires_at > now()",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

#[utoipa::path(get, operation_id = "listNotifications", path = "/api/v1/notifications", tag = "notifications",
    params(InboxQuery), responses((status = 200, body = Inbox)))]
pub async fn list_notifications(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<InboxQuery>,
) -> ApiResult<Json<Inbox>> {
    let before = q.before.as_deref().map(|s| parse_time("before", s)).transpose()?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let items = notify::list(
        &mut tx,
        &InboxFilter {
            unread_only: q.unread.unwrap_or(false),
            before,
            subject_id: q.subject,
            limit: q.limit.unwrap_or(50),
        },
    )
    .await?;
    let unread = notify::unread_count(&mut tx).await?;
    let pending_approvals = pending_approvals(&mut tx).await?;
    let pending_proposals = bragnan_agent::proposals::count(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(Inbox {
        items,
        unread,
        pending_approvals,
        pending_proposals,
    }))
}

#[derive(Serialize, ToSchema)]
pub struct InboxCount {
    pub unread: i64,
    pub pending_approvals: i64,
    /// What people asked for and the role of the user covers (ADR-0140).
    pub pending_proposals: i64,
}

#[utoipa::path(get, operation_id = "countNotifications", path = "/api/v1/notifications/count", tag = "notifications",
    responses((status = 200, body = InboxCount)))]
pub async fn count_notifications(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<InboxCount>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let unread = notify::unread_count(&mut tx).await?;
    let pending_approvals = pending_approvals(&mut tx).await?;
    let pending_proposals = bragnan_agent::proposals::count(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(InboxCount {
        unread,
        pending_approvals,
        pending_proposals,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct MarkReadRequest {
    /// Omit to mark everything read.
    pub ids: Option<Vec<Uuid>>,
}

#[derive(Serialize, ToSchema)]
pub struct MarkedRead {
    pub updated: u64,
}

#[utoipa::path(post, operation_id = "markNotificationsRead", path = "/api/v1/notifications/read", tag = "notifications",
    request_body = MarkReadRequest, responses((status = 200, body = MarkedRead), (status = 422, body = Problem)))]
pub async fn mark_read(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<MarkReadRequest>,
) -> ApiResult<Json<MarkedRead>> {
    if req.ids.as_ref().is_some_and(|i| i.len() > 500) {
        return Err(Error::field("ids", "too_many").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    // One at a time is opening it; several at once is putting the list in order.
    if let Some([one]) = req.ids.as_deref() {
        bragnan_agent::habits::message_seen(&mut tx, ctx.scope(), *one, true).await?;
    }
    let updated = notify::mark_read(&mut tx, req.ids.as_deref()).await?;
    commit(tx).await?;
    Ok(Json(MarkedRead { updated }))
}

#[derive(Deserialize, ToSchema)]
pub struct RemindRequest {
    /// False: nothing more is said about it, though it still waits. True: the reminders start again.
    pub on: bool,
}

/// Whether one thing that waits for a decision is said again (ADR-0224).
#[utoipa::path(post, operation_id = "remindNotification", path = "/api/v1/notifications/{id}/reminders", tag = "notifications",
    params(("id" = Uuid, Path)), request_body = RemindRequest,
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn remind_notification(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<RemindRequest>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    notify::reminders::set(&mut tx, id, req.on).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, operation_id = "deleteNotification", path = "/api/v1/notifications/{id}", tag = "notifications",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete_notification(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    bragnan_agent::habits::message_seen(&mut tx, ctx.scope(), id, false).await?;
    notify::delete(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}
