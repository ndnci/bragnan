//! Writes what [`stores`](super::stores) read: automations, paused; projects, with their tasks. What each
//! import made is written down, so that the same archive adds nothing twice and an import can be undone.

use std::collections::HashMap;

use bragnan_automations::{Action, Definition, Trigger};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_tasks::{Actor, Fields, ListFields, ListKind, NewTask, Status};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::job::Job;
use super::stores::{Automation, Project, State, Store, When};
use super::{Copied, Imports, Noted, Platform, Report};

/// The longest notes a task takes.
const NOTES_CHARS: usize = 20_000;

/// What an import made, by its kind: `conversation`, `file`, `folder`, `document`, `skill`, `secret`,
/// `provider`, `automation`, `list` or `task`.
pub(super) async fn made(
    tx: &mut Tx,
    scope: Scope,
    import: Uuid,
    kind: &str,
    object: Uuid,
    key: Option<&str>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO agent_import_items (import_id, tenant_id, user_id, kind, object_id, source_key)
         VALUES ($1, $2, $3, $4, $5, left($6, 300)) ON CONFLICT DO NOTHING",
    )
    .bind(import)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(kind)
    .bind(object)
    .bind(key)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// What an earlier import made of the same thing, while it is still there.
async fn earlier(
    tx: &mut Tx,
    platform: Platform,
    kind: &'static str,
    key: &str,
) -> Result<Option<Uuid>, Error> {
    let there = match kind {
        "automation" => "SELECT 1 FROM automations o WHERE o.id = i.object_id",
        "list" => "SELECT 1 FROM task_lists o WHERE o.id = i.object_id",
        _ => "SELECT 1 FROM tasks o WHERE o.id = i.object_id",
    };
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT i.object_id FROM agent_import_items i JOIN agent_imports a ON a.id = i.import_id
         WHERE i.kind = $1 AND i.source_key = left($2, 300) AND a.platform = $3 AND EXISTS ({there})
         LIMIT 1"
    )))
    .bind(kind)
    .bind(key)
    .bind(platform.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

fn definition(a: &Automation, by_hand: bool) -> Definition {
    let text = |t: OffsetDateTime| t.format(&Rfc3339).ok();
    let (mut trigger, mut kind, mut schedule, mut from, mut at) = (Trigger::Manual, None, None, None, None);
    match &a.when {
        _ if by_hand => {}
        When::Cron(e) => {
            (trigger, kind, schedule) = (Trigger::Schedule, Some("cron".into()), Some(e.clone()))
        }
        When::Rule { rule, from: start } => {
            (trigger, kind, schedule) = (Trigger::Schedule, Some("rrule".into()), Some(rule.clone()));
            from = text(*start);
        }
        When::Once(t) => (trigger, at) = (Trigger::Once, text(*t)),
        When::ByHand => {}
    }
    let about: Vec<&str> = [a.description.as_deref(), Some(a.rhythm.as_str())]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    Definition {
        name: a.name.chars().take(120).collect(),
        description: Some(about.join("\n\n").chars().take(2000).collect()),
        goal: None,
        workspace_id: None,
        trigger,
        schedule_kind: kind,
        schedule,
        timezone: a.timezone.clone().filter(|_| !by_hand),
        starts_at: from,
        ends_at: None,
        run_at: at,
        event_kind: None,
        event_filter: None,
        action: Action::AgentRun,
        action_config: json!({ "prompt": a.prompt }),
        concurrency: Default::default(),
        catch_up: Default::default(),
        max_attempts: None,
        monthly_budget_micros: None,
    }
}

/// One automation, paused. A rhythm refused here leaves it to be started by hand, with its rhythm in its
/// description.
async fn automation(x: &Imports, scope: Scope, a: &Automation) -> Result<(Uuid, bool), Error> {
    let now = OffsetDateTime::now_utc();
    let mut by_hand = a.when == When::ByHand;
    loop {
        let mut tx = x.db.scoped(scope).await?;
        match bragnan_automations::create(&mut tx, &definition(a, by_hand), false, now).await {
            Ok(made) => {
                bragnan_automations::set_paused(&mut tx, made.id, true, now).await?;
                tx.commit().await.map_err(db_err)?;
                return Ok((made.id, by_hand));
            }
            Err(e) if e.kind == ErrorKind::Validation && !by_hand => by_hand = true,
            Err(e) => return Err(e),
        }
    }
}

async fn project(j: &Job<'_>, p: &Project, copied: &Copied, report: &mut Report) -> Result<(), Error> {
    let (x, scope, import, platform) = (j.x, j.scope, j.id, j.platform);
    let actor = Actor::user(scope.user_id);
    let mut tx = x.db.scoped(scope).await?;
    let key = if p.key.is_empty() {
        p.name.clone()
    } else {
        p.key.clone()
    };
    let list = match earlier(&mut tx, platform, "list", &key).await? {
        Some(id) => id,
        None => {
            let list = bragnan_tasks::create_list(
                &mut tx,
                ListFields {
                    workspace_id: None,
                    kind: Some(ListKind::Project),
                    name: Some(p.name.chars().take(100).collect()),
                    description: Some(p.description.chars().take(1000).collect()),
                    color: None,
                    position: None,
                    archived: None,
                },
            )
            .await?;
            made(&mut tx, scope, import, "list", list.id, Some(&key)).await?;
            report.projects += 1;
            list.id
        }
    };
    let mut ids: HashMap<&str, Uuid> = HashMap::new();
    for t in &p.tasks {
        if let Some(id) = earlier(&mut tx, platform, "task", &t.key).await? {
            ids.insert(&t.key, id);
            report.tasks_known += 1;
            continue;
        }
        let mut notes = t.notes.clone();
        let files: Vec<String> = t.files.iter().map(|f| copied.place(f, platform)).collect();
        if !files.is_empty() {
            notes = format!("{notes}\n\n---\n\n{}", files.join("\n"));
        }
        if notes.chars().count() > NOTES_CHARS {
            // The other agent's own file has the rest.
            report.not_imported.push(Noted {
                path: t.title.clone(),
                reason: "notes_cut".into(),
            });
            notes = notes.chars().take(NOTES_CHARS).collect();
        }
        let task = bragnan_tasks::create(
            &mut tx,
            actor,
            NewTask {
                workspace_id: None,
                title: t.title.chars().take(300).collect(),
                fields: Fields {
                    notes: Some(Some(notes).filter(|n| !n.trim().is_empty())),
                    status: Some(match t.state {
                        State::Todo => Status::Todo,
                        State::InProgress => Status::InProgress,
                        State::Done => Status::Done,
                        State::Cancelled => Status::Cancelled,
                    }),
                    priority: Some(t.priority),
                    list_id: Some(Some(list)),
                    ..Fields::default()
                },
                proposed: false,
            },
        )
        .await?;
        made(&mut tx, scope, import, "task", task.id, Some(&t.key)).await?;
        ids.insert(&t.key, task.id);
        report.tasks += 1;
    }
    for t in &p.tasks {
        for before in &t.after {
            if let (Some(id), Some(on)) = (ids.get(t.key.as_str()), ids.get(before.as_str())) {
                bragnan_tasks::add_dependency(&mut tx, actor, *id, *on).await?;
            }
        }
    }
    if p.archived {
        bragnan_tasks::update_list(
            &mut tx,
            list,
            ListFields {
                workspace_id: None,
                kind: None,
                name: None,
                description: None,
                color: None,
                position: None,
                archived: Some(true),
            },
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)
}

/// Automations and projects. One that cannot be written is named in the report, and stops nothing else.
pub(super) async fn import(
    j: &Job<'_>,
    kept: &Store,
    copied: &Copied,
    report: &mut Report,
) -> Result<(), Error> {
    let (x, scope, import, platform) = (j.x, j.scope, j.id, j.platform);
    for a in &kept.automations {
        j.one_more("projects").await?;
        {
            let mut tx = x.db.scoped(scope).await?;
            if earlier(&mut tx, platform, "automation", &a.key).await?.is_some() {
                report.automations_known += 1;
                continue;
            }
        }
        match automation(x, scope, a).await {
            Ok((id, by_hand)) => {
                let mut tx = x.db.scoped(scope).await?;
                made(&mut tx, scope, import, "automation", id, Some(&a.key)).await?;
                tx.commit().await.map_err(db_err)?;
                report.automations += 1;
                report.automations_by_hand += usize::from(by_hand);
            }
            Err(e) => {
                tracing::warn!(import = %import, error = %e.message, "an automation was not imported");
                report.not_imported.push(Noted {
                    path: a.name.clone(),
                    reason: "automation_refused".into(),
                });
            }
        }
    }
    for p in &kept.projects {
        if let Err(e) = project(j, p, copied, report).await {
            tracing::warn!(import = %import, error = %e.message, "a project was not imported");
            report.not_imported.push(Noted {
                path: p.name.clone(),
                reason: "project_refused".into(),
            });
        }
    }
    Ok(())
}
