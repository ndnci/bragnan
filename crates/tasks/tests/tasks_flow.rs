#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tasks against a real database: workspace sharing and roles, subtasks, dependencies and cycles,
//! links, events, assignment notifications and reminders delivered exactly once.

use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify as notify;
use bragnan_tasks::{
    self as tasks, Actor, Due, Fields, Filter, LinkKind, NewLink, NewTask, Place, Repeat, Status, reminders,
};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

async fn user(db: &Db, tenant: Uuid, name: &str) -> (Scope, Uuid) {
    let (id, ws) = (Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone) VALUES ($1, $2, $3, $4, 'en', 'Europe/Paris')",
    )
    .bind(id)
    .bind(tenant)
    .bind(format!("{name}@example.test"))
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    (
        Scope {
            tenant_id: tenant,
            user_id: id,
        },
        ws,
    )
}

async fn shared_workspace(db: &Db, tenant: Uuid, members: &[(Uuid, &str)]) -> Uuid {
    let ws = Uuid::now_v7();
    sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'family', 'Home', $3)")
        .bind(ws)
        .bind(tenant)
        .bind(members[0].0)
        .execute(db.system())
        .await
        .unwrap();
    for (u, role) in members {
        sqlx::query(
            "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
        )
        .bind(tenant)
        .bind(ws)
        .bind(u)
        .bind(role)
        .execute(db.system())
        .await
        .unwrap();
    }
    ws
}

fn titled(title: &str) -> NewTask {
    NewTask {
        workspace_id: None,
        title: title.into(),
        fields: Fields::default(),
        proposed: false,
    }
}

#[tokio::test]
async fn tasks_lists_subtasks_dependencies_and_events() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "Ada").await;
    let me = Actor::user(ada.user_id);

    let mut tx = db.scoped(ada).await.unwrap();
    let list = tasks::create_list(
        &mut tx,
        tasks::ListFields {
            name: Some("Trip".into()),
            kind: Some(tasks::ListKind::Project),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let label = tasks::create_label(
        &mut tx,
        tasks::LabelFields {
            name: Some("Urgent".into()),
            color: Some("red".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // Label names are unique per workspace, case-insensitively.
    let mut tx = db.scoped(ada).await.unwrap();
    let dup = tasks::create_label(
        &mut tx,
        tasks::LabelFields {
            name: Some("urgent".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(dup.fields[0].code, "taken");
    tx.rollback().await.unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let inbox = tasks::create(&mut tx, me, titled("Buy stamps")).await.unwrap();
    let book = tasks::create(
        &mut tx,
        me,
        NewTask {
            fields: Fields {
                list_id: Some(Some(list.id)),
                priority: Some(3),
                due: Some(Due::parse("2027-07-01")),
                label_ids: Some(vec![label.id]),
                ..Default::default()
            },
            ..titled("Book the train")
        },
    )
    .await
    .unwrap();
    assert!(!book.due_has_time);
    assert_eq!(book.label_ids, vec![label.id]);
    let pack = tasks::create(
        &mut tx,
        me,
        NewTask {
            fields: Fields {
                list_id: Some(Some(list.id)),
                ..Default::default()
            },
            ..titled("Pack")
        },
    )
    .await
    .unwrap();
    assert!(pack.position > book.position);
    let sub = tasks::create(
        &mut tx,
        me,
        NewTask {
            fields: Fields {
                parent_id: Some(Some(book.id)),
                ..Default::default()
            },
            ..titled("Compare prices")
        },
    )
    .await
    .unwrap();
    // A subtask follows its parent's list.
    assert_eq!(sub.list_id, Some(list.id));
    tx.commit().await.unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let in_inbox = tasks::list(
        &mut tx,
        &Filter {
            place: Place::Inbox,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(in_inbox.iter().map(|t| t.id).collect::<Vec<_>>(), vec![inbox.id]);
    let in_list = tasks::list(
        &mut tx,
        &Filter {
            place: Place::List(list.id),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(in_list.len(), 2, "subtasks are not listed at the top level");
    let found = tasks::list(
        &mut tx,
        &Filter {
            q: Some("train".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(found.len(), 1);
    let urgent = tasks::list(
        &mut tx,
        &Filter {
            label_id: Some(label.id),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(urgent[0].id, book.id);
    let book_row = tasks::get(&mut tx, book.id).await.unwrap();
    assert_eq!((book_row.subtasks_total, book_row.subtasks_done), (1, 0));

    // Pack waits for Book; Book cannot then wait for Pack.
    tasks::add_dependency(&mut tx, me, pack.id, book.id)
        .await
        .unwrap();
    let cycle = tasks::add_dependency(&mut tx, me, book.id, pack.id)
        .await
        .unwrap_err();
    assert_eq!(cycle.fields[0].code, "cycle");
    assert!(tasks::get(&mut tx, pack.id).await.unwrap().blocked);
    let refused = tasks::update(
        &mut tx,
        me,
        pack.id,
        Fields {
            status: Some(Status::Done),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict);
    // A task cannot become its own ancestor.
    let looped = tasks::update(
        &mut tx,
        me,
        book.id,
        Fields {
            parent_id: Some(Some(sub.id)),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(looped.fields[0].code, "loop");
    tx.commit().await.unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let done = tasks::update(
        &mut tx,
        me,
        book.id,
        Fields {
            status: Some(Status::Done),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(done.completed_at.is_some());
    assert_eq!(done.progress, 100);
    assert!(!tasks::get(&mut tx, pack.id).await.unwrap().blocked);
    // Back to the inbox: subtasks follow.
    tasks::update(
        &mut tx,
        me,
        book.id,
        Fields {
            list_id: Some(None),
            status: Some(Status::Todo),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let again = tasks::get(&mut tx, book.id).await.unwrap();
    assert!(again.completed_at.is_none());
    assert_eq!(tasks::get(&mut tx, sub.id).await.unwrap().list_id, None);

    // Links: a URL, and a person the caller can see; unknown targets are refused.
    let link = tasks::add_link(
        &mut tx,
        me,
        book.id,
        NewLink {
            kind: LinkKind::Url,
            target_id: None,
            url: Some("https://example.org/trains".into()),
            title: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(link.title, "https://example.org/trains");
    let bad = tasks::add_link(
        &mut tx,
        me,
        book.id,
        NewLink {
            kind: LinkKind::Url,
            target_id: None,
            url: Some("javascript:alert(1)".into()),
            title: None,
        },
    )
    .await;
    assert!(bad.is_err());
    let unknown = tasks::add_link(
        &mut tx,
        me,
        book.id,
        NewLink {
            kind: LinkKind::Memory,
            target_id: Some(Uuid::now_v7()),
            url: None,
            title: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(unknown.fields[0].code, "unknown");

    let detail = tasks::detail(&mut tx, pack.id).await.unwrap();
    assert_eq!(detail.depends_on.len(), 1);
    let events = tasks::events(&mut tx, book.id).await.unwrap();
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, vec!["created", "status", "updated", "link_added"]);
    assert_eq!(events[0].actor_name.as_deref(), Some("Ada"));

    // Deleting a task removes its subtasks and leaves an audit entry.
    tasks::delete(&mut tx, me, book.id).await.unwrap();
    assert!(tasks::get(&mut tx, sub.id).await.is_err());
    tx.commit().await.unwrap();
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'task.delete'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(audited, 1);

    // Deleting the list puts its tasks back in the inbox.
    let mut tx = db.scoped(ada).await.unwrap();
    tasks::delete_list(&mut tx, list.id).await.unwrap();
    assert_eq!(tasks::get(&mut tx, pack.id).await.unwrap().list_id, None);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn sharing_roles_assignment_and_reminders() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "Ada").await;
    let (bob, _) = user(&db, tenant, "Bob").await;
    let (eve, _) = user(&db, tenant, "Eve").await;
    let (vic, _) = user(&db, tenant, "Vic").await;
    let home = shared_workspace(
        &db,
        tenant,
        &[
            (ada.user_id, "owner"),
            (bob.user_id, "member"),
            (vic.user_id, "viewer"),
        ],
    )
    .await;

    // Ada's personal task is hers alone; a shared task is seen by every member.
    let mut tx = db.scoped(ada).await.unwrap();
    let private = tasks::create(&mut tx, Actor::user(ada.user_id), titled("Private"))
        .await
        .unwrap();
    let shared = tasks::create(
        &mut tx,
        Actor::user(ada.user_id),
        NewTask {
            workspace_id: Some(home),
            fields: Fields {
                assignee_user_id: Some(Some(bob.user_id)),
                ..Default::default()
            },
            ..titled("Fix the tap")
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // Eve is not a member: she cannot be assigned.
    let mut tx = db.scoped(ada).await.unwrap();
    let refused = tasks::create(
        &mut tx,
        Actor::user(ada.user_id),
        NewTask {
            workspace_id: Some(home),
            fields: Fields {
                assignee_user_id: Some(Some(eve.user_id)),
                ..Default::default()
            },
            ..titled("Nope")
        },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.fields[0].code, "not_member");
    tx.rollback().await.unwrap();

    // Bob was notified of the assignment, once.
    let mut tx = db.scoped(bob).await.unwrap();
    let inbox = notify::list(
        &mut tx,
        &notify::InboxFilter {
            limit: 50,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].kind, "task.assigned");
    assert!(tasks::get(&mut tx, private.id).await.is_err());
    let seen = tasks::get(&mut tx, shared.id).await.unwrap();
    assert!(seen.can_edit);
    // What his agent does with it, he has not seen; what he changes himself, he has.
    let by_agent = Actor::agent(bob.user_id, Uuid::now_v7());
    tasks::update(&mut tx, by_agent, shared.id, Fields::default())
        .await
        .unwrap();
    assert_eq!(notify::unread_count(&mut tx).await.unwrap(), 1);
    let started = Fields {
        status: Some(Status::InProgress),
        ..Default::default()
    };
    tasks::update(&mut tx, Actor::user(bob.user_id), shared.id, started)
        .await
        .unwrap();
    assert_eq!(notify::unread_count(&mut tx).await.unwrap(), 0);
    tx.commit().await.unwrap();

    // Vic (viewer) reads but cannot change; Eve sees nothing.
    let mut tx = db.scoped(vic).await.unwrap();
    let v = tasks::get(&mut tx, shared.id).await.unwrap();
    assert!(!v.can_edit);
    let denied = tasks::update(
        &mut tx,
        Actor::user(vic.user_id),
        shared.id,
        Fields {
            title: Some("Hacked".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(denied.kind, ErrorKind::Forbidden);
    let created = tasks::create(
        &mut tx,
        Actor::user(vic.user_id),
        NewTask {
            workspace_id: Some(home),
            ..titled("Viewer task")
        },
    )
    .await
    .unwrap_err();
    assert_eq!(created.kind, ErrorKind::Forbidden);
    // A viewer may still set a personal reminder.
    reminders::add(
        &mut tx,
        Actor::user(vic.user_id),
        shared.id,
        OffsetDateTime::now_utc() + Duration::hours(1),
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let mut tx = db.scoped(eve).await.unwrap();
    assert!(tasks::get(&mut tx, shared.id).await.is_err());
    assert!(tasks::list(&mut tx, &Filter::default()).await.unwrap().is_empty());
    // Eve cannot notify people she shares nothing with.
    let spam = notify::notify(
        &mut tx,
        notify::New {
            user_id: ada.user_id,
            kind: "task.assigned",
            title: "Spam".into(),
            body: None,
            subject: serde_json::json!({}),
            priority: notify::Priority::Normal,
            group_key: None,
            dedup_key: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(spam.kind, ErrorKind::Forbidden);
    tx.rollback().await.unwrap();

    // Reminders: due ones are delivered once; those of finished tasks are closed silently.
    let mut tx = db.scoped(ada).await.unwrap();
    let r1 = reminders::add(
        &mut tx,
        Actor::user(ada.user_id),
        shared.id,
        OffsetDateTime::now_utc(),
    )
    .await
    .unwrap();
    reminders::add(
        &mut tx,
        Actor::user(ada.user_id),
        private.id,
        OffsetDateTime::now_utc(),
    )
    .await
    .unwrap();
    let past = reminders::add(
        &mut tx,
        Actor::user(ada.user_id),
        private.id,
        OffsetDateTime::now_utc() - Duration::hours(2),
    )
    .await;
    assert!(past.is_err());
    tasks::update(
        &mut tx,
        Actor::user(ada.user_id),
        private.id,
        Fields {
            status: Some(Status::Cancelled),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let first = reminders::deliver_due(db.system(), 100).await.unwrap();
    assert_eq!((first.processed, first.notified), (2, 1));
    assert_eq!(
        reminders::deliver_due(db.system(), 100).await.unwrap().processed,
        0
    );
    let mut tx = db.scoped(ada).await.unwrap();
    let inbox = notify::list(
        &mut tx,
        &notify::InboxFilter {
            limit: 50,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(inbox.iter().filter(|n| n.kind == "task.reminder").count(), 1);
    let d = tasks::detail(&mut tx, shared.id).await.unwrap();
    assert_eq!(d.reminders[0].id, r1.id);
    assert!(d.reminders[0].sent_at.is_some());
    tx.commit().await.unwrap();

    // Proposals (what the agent adds without being asked) wait for review.
    let mut tx = db.scoped(ada).await.unwrap();
    let proposed = tasks::create(
        &mut tx,
        Actor::user(ada.user_id),
        NewTask {
            proposed: true,
            ..titled("Renew passport")
        },
    )
    .await
    .unwrap();
    let to_review = tasks::list(
        &mut tx,
        &Filter {
            needs_review: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(to_review.len(), 1);
    tasks::update(
        &mut tx,
        Actor::user(ada.user_id),
        proposed.id,
        Fields {
            needs_review: Some(false),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let events = tasks::events(&mut tx, proposed.id).await.unwrap();
    assert_eq!(events.last().unwrap().data["accepted"], true);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_repeating_task_comes_back_with_all_it_has() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = user(&db, tenant, "Ada").await;
    let (bob, _) = user(&db, tenant, "Bob").await;
    let home = shared_workspace(&db, tenant, &[(ada.user_id, "owner"), (bob.user_id, "member")]).await;
    let me = Actor::user(ada.user_id);
    let today = OffsetDateTime::now_utc();
    let done = |status| Fields {
        status: Some(status),
        ..Default::default()
    };

    let mut tx = db.scoped(ada).await.unwrap();
    // It needs a date, and a subtask comes back with its task.
    let dateless = Fields {
        repeat: Some(Some(Repeat::Weekly)),
        ..Default::default()
    };
    let refused = tasks::create(
        &mut tx,
        me,
        NewTask {
            fields: dateless,
            ..titled("Bins")
        },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.fields[0].field, "due");
    tx.rollback().await.unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let due = today + Duration::days(2);
    let task = tasks::create(
        &mut tx,
        me,
        NewTask {
            workspace_id: Some(home),
            fields: Fields {
                due: Some(Some(Due::At(due))),
                repeat: Some(Some(Repeat::Weekly)),
                assignee_user_id: Some(Some(bob.user_id)),
                ..Default::default()
            },
            ..titled("Take out the bins")
        },
    )
    .await
    .unwrap();
    let sub = tasks::create(
        &mut tx,
        me,
        NewTask {
            fields: Fields {
                parent_id: Some(Some(task.id)),
                ..Default::default()
            },
            ..titled("Glass")
        },
    )
    .await
    .unwrap();
    tasks::update(&mut tx, me, sub.id, done(Status::Done))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Someone else's reminder comes back too.
    let mut tx = db.scoped(bob).await.unwrap();
    reminders::add(
        &mut tx,
        Actor::user(bob.user_id),
        task.id,
        due - Duration::hours(3),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let finished = tasks::update(&mut tx, me, task.id, done(Status::Done))
        .await
        .unwrap();
    assert_eq!((finished.status, finished.repeat), (Status::Done, None));
    let next = tasks::repeat::next_of(&mut tx, task.id).await.unwrap().unwrap();
    tx.commit().await.unwrap();
    assert_eq!((next.status, next.repeat), (Status::Todo, Some(Repeat::Weekly)));
    assert_eq!(next.assignee_user_id, Some(bob.user_id));
    let zone = jiff::tz::TimeZone::get("Europe/Paris").unwrap();
    let clock =
        |at: OffsetDateTime| zone.to_datetime(jiff::Timestamp::from_second(at.unix_timestamp()).unwrap());
    let (then, first) = (clock(next.due_at.unwrap()), clock(due));
    assert_eq!(then.date().since(first.date()).unwrap().get_days(), 7);
    assert_eq!(
        then.time().hour(),
        first.time().hour(),
        "the hour stays, by the clock"
    );
    assert_eq!((next.subtasks_total, next.subtasks_done), (1, 0), "to do again");
    let mut tx = db.scoped(bob).await.unwrap();
    assert_eq!(tasks::detail(&mut tx, next.id).await.unwrap().reminders.len(), 1);
    tx.commit().await.unwrap();

    // Done by mistake: the next one goes, and it repeats again.
    let mut tx = db.scoped(ada).await.unwrap();
    let again = tasks::update(&mut tx, me, task.id, done(Status::Todo))
        .await
        .unwrap();
    assert_eq!(again.repeat, Some(Repeat::Weekly));
    assert!(tasks::get(&mut tx, next.id).await.is_err());
    // A next one that was changed since stays.
    tasks::update(&mut tx, me, task.id, done(Status::Done))
        .await
        .unwrap();
    let next = tasks::repeat::next_of(&mut tx, task.id).await.unwrap().unwrap();
    tasks::update(&mut tx, me, next.id, done(Status::InProgress))
        .await
        .unwrap();
    let kept = tasks::update(&mut tx, me, task.id, done(Status::Todo))
        .await
        .unwrap();
    assert_eq!(kept.repeat, None);
    assert!(tasks::get(&mut tx, next.id).await.is_ok());
    // Without its date, it no longer comes back; cancelled, it does not either.
    let dateless = Fields {
        due: Some(None),
        ..Default::default()
    };
    let one = tasks::update(&mut tx, me, next.id, dateless).await.unwrap();
    assert_eq!(one.repeat, None);
    tx.commit().await.unwrap();
}
