#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a person corrects by hand teaches (ADR-0134): files, tasks, drafts; what they always approve and
//! what they never open is proposed once. The drafts need the GreenMail container (`make up`).

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use bragnan_agent::habits::{self, CompareDraft, Draft, DraftJob, Filed, ProposalKind};
use bragnan_agent::tools::{Registry, ToolCtx, mail};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{self as files, Limits, Patch, Stores, Upload};
use bragnan_mail::{Credentials, Security, Server, Settings, accounts, imap};
use bragnan_notify as notify;
use bragnan_storage::stage::stage_bytes;
use bragnan_tasks::{self as tasks, Actor, Fields, NewTask};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

async fn turn(db: &Db, who: Scope, preference: &str, on: bool) {
    sqlx::query("UPDATE users SET preferences = preferences || jsonb_build_object($2, $3) WHERE id = $1")
        .bind(who.user_id)
        .bind(preference)
        .bind(on)
        .execute(db.system())
        .await
        .unwrap();
}

async fn learned(db: &Db, who: Scope) -> Vec<(String, Option<String>, Option<String>)> {
    let mut tx = db.scoped(who).await.unwrap();
    habits::list(&mut tx)
        .await
        .unwrap()
        .into_iter()
        .map(|h| (h.about, h.before, h.after))
        .collect()
}

#[tokio::test]
async fn files_go_where_the_person_puts_those_like_them() {
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-habits-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores: Arc<Stores> = Stores::new(common::env(), dir);
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let other = common::seed(&db, tenant, "bob@example.test", false).await;
    let run = common::run_job(&db, me, "Write the invoices").await.run_id;
    let folder = {
        let mut tx = db.scoped(me).await.unwrap();
        let f = files::create_folder(&mut tx, None, None, "Invoices")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        f.id
    };
    let made = async |name: &str| {
        let staged = stage_bytes(&stores.staging_dir(), name.as_bytes()).await.unwrap();
        let up = Upload {
            name: name.into(),
            provenance: Some(json!({ "source": "agent", "run_id": run })),
            ..Default::default()
        };
        let f = files::store_upload(&db, &stores, me, &up, &staged, LIMITS)
            .await
            .unwrap();
        staged.discard().await;
        f
    };
    let moved = async |id: Uuid, to: Option<Uuid>| {
        let mut tx = db.scoped(me).await.unwrap();
        let before = files::get(&mut tx, id).await.unwrap();
        let patch = Patch {
            folder_id: Some(to),
            ..Default::default()
        };
        let after = files::update(&mut tx, id, &patch).await.unwrap();
        habits::file_moved(&mut tx, me, &before, &after).await.unwrap();
        tx.commit().await.unwrap();
    };

    let filed = |folder: &str, learnt| {
        Some(Filed {
            folder: folder.into(),
            learnt,
        })
    };
    // The folder of what it makes, while nothing says better.
    let with_others = filed("Made by Bragnan", false);

    let mut first = made("invoice-2026-10.txt").await;
    assert_eq!(
        habits::file_made(&db, me, &mut first).await,
        with_others,
        "nothing was learned yet"
    );
    let theirs = first.folder_id;
    assert!(theirs.is_some(), "the file says where it went");
    moved(first.id, Some(folder)).await;
    let mut second = made("invoice-2026-11.txt").await;
    assert_eq!(
        habits::file_made(&db, me, &mut second).await,
        with_others,
        "one says little"
    );
    moved(second.id, Some(folder)).await;
    assert_eq!(learned(&db, me).await.len(), 2);
    assert!(learned(&db, other).await.is_empty(), "nobody else sees them");

    let mut third = made("invoice-2026-12.txt").await;
    assert_eq!(
        habits::file_made(&db, me, &mut third).await,
        filed("Invoices", true)
    );
    let mut holidays = made("holiday-plan.txt").await;
    assert_eq!(
        habits::file_made(&db, me, &mut holidays).await,
        with_others,
        "it is about something else"
    );

    // Back where it was: there was nothing to learn from it after all.
    moved(second.id, theirs).await;
    assert_eq!(learned(&db, me).await.len(), 1);
    moved(second.id, Some(folder)).await;

    // Either switch is enough, and a private request neither teaches nor uses anything.
    for off in ["corrections", "corrections_files"] {
        turn(&db, me, off, false).await;
        let mut one = made(&format!("invoice-{off}.txt")).await;
        assert_eq!(habits::file_made(&db, me, &mut one).await, with_others, "{off}");
        moved(one.id, Some(folder)).await;
        assert_eq!(learned(&db, me).await.len(), 2, "{off}");
        turn(&db, me, off, true).await;
    }
    sqlx::query("UPDATE conversations SET private = 'blank'")
        .execute(db.system())
        .await
        .unwrap();
    let mut private = made("invoice-private.txt").await;
    assert_eq!(habits::file_made(&db, me, &mut private).await, with_others);
    moved(private.id, Some(folder)).await;
    assert_eq!(learned(&db, me).await.len(), 2);

    // Forgetting one, then all of them.
    let mut tx = db.scoped(me).await.unwrap();
    let id = habits::list(&mut tx).await.unwrap()[0].id;
    assert_eq!(habits::forget(&mut tx, Some(id)).await.unwrap(), 1);
    assert_eq!(habits::forget(&mut tx, None).await.unwrap(), 1);
}

#[tokio::test]
async fn tasks_are_created_as_the_person_corrects_them() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = common::run_job(&db, me, "Cat food").await.run_id;
    let mut tx = db.scoped(me).await.unwrap();
    let list = |name: &str| tasks::ListFields {
        name: Some(name.into()),
        ..Default::default()
    };
    let home = tasks::create_list(&mut tx, list("Home")).await.unwrap().id;
    let shopping = tasks::create_list(&mut tx, list("Shopping")).await.unwrap().id;
    for title in ["Buy cat food for Luna", "Buy cat food again"] {
        assert_eq!(
            habits::for_task(&mut tx, run, None, "Buy cat food")
                .await
                .unwrap(),
            habits::TaskHabit::default()
        );
        let new = NewTask {
            workspace_id: None,
            title: title.into(),
            fields: Fields {
                list_id: Some(Some(home)),
                ..Default::default()
            },
            proposed: false,
        };
        let before = tasks::create(&mut tx, Actor::agent(me.user_id, run), new)
            .await
            .unwrap();
        let change = Fields {
            list_id: Some(Some(shopping)),
            priority: Some(3),
            ..Default::default()
        };
        let after = tasks::update(&mut tx, Actor::user(me.user_id), before.id, change)
            .await
            .unwrap();
        habits::task_changed(&mut tx, me, &before, &after).await.unwrap();
    }
    let found = habits::for_task(&mut tx, run, None, "Buy cat food")
        .await
        .unwrap();
    assert_eq!(found.list_id, Some(shopping));
    assert_eq!(found.priority, Some(3));
    assert_eq!(found.label_ids, None);
    assert_eq!(found.not_list, Some((home, "Shopping".into())));
    assert_eq!(
        habits::for_task(&mut tx, run, None, "Call the dentist")
            .await
            .unwrap(),
        habits::TaskHabit::default()
    );
    // What a person wrote themselves is not a correction.
    let own = NewTask {
        workspace_id: None,
        title: "Buy cat food today".into(),
        fields: Fields::default(),
        proposed: false,
    };
    let before = tasks::create(&mut tx, Actor::user(me.user_id), own)
        .await
        .unwrap();
    let after = tasks::update(
        &mut tx,
        Actor::user(me.user_id),
        before.id,
        Fields {
            list_id: Some(Some(home)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    habits::task_changed(&mut tx, me, &before, &after).await.unwrap();
    let all = habits::list(&mut tx).await.unwrap();
    assert_eq!(all.len(), 4, "a list and a priority, twice");
    let lists: Vec<_> = all.iter().filter(|h| h.field == "list").collect();
    assert!(lists.iter().all(|h| h.after.as_deref() == Some("Shopping")));
    // The list is gone: it is not chosen any more.
    tasks::delete_list(&mut tx, shopping).await.unwrap();
    assert_eq!(
        habits::for_task(&mut tx, run, None, "Buy cat food")
            .await
            .unwrap()
            .list_id,
        None
    );
}

#[tokio::test]
async fn what_is_always_approved_or_never_opened_is_proposed_once() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let registry = Registry::builtin();
    let tools: BTreeMap<String, _> = registry.defs().map(|d| (d.name.to_owned(), d.clone())).collect();
    let approved = async |tool: &str, risk: &str, days: i32, status: &str| {
        let run = common::run_job(&db, me, "Again").await.run_id;
        let step = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO run_steps (id, tenant_id, run_id, kind, title) VALUES ($1, $2, $3, 'tool', 't')",
        )
        .bind(step)
        .bind(me.tenant_id)
        .bind(run)
        .execute(db.system())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO approvals (id, tenant_id, user_id, run_id, step_id, tool, tool_call_id, risk, summary,
                                    arguments, status, remember, expires_at, decided_at)
             VALUES ($1, $2, $3, $4, $5, $6, 'c', $7, 's', '{}', $8::approval_status, 'once', now(),
                     now() - make_interval(days => $9))",
        )
        .bind(Uuid::now_v7())
        .bind(me.tenant_id)
        .bind(me.user_id)
        .bind(run)
        .bind(step)
        .bind(tool)
        .bind(risk)
        .bind(status)
        .bind(days)
        .execute(db.system())
        .await
        .unwrap();
        // Over: only a few go on at once.
        sqlx::query("UPDATE runs SET status = 'succeeded' WHERE id = $1")
            .bind(run)
            .execute(db.system())
            .await
            .unwrap();
    };
    let proposed = async || {
        let mut tx = db.scoped(me).await.unwrap();
        habits::proposals(&mut tx, &tools).await.unwrap()
    };
    for days in [1, 1, 2, 3] {
        approved("delete_task", "sensitive", days, "approved").await;
        approved("mail_send", "critical", days, "approved").await;
    }
    assert!(proposed().await.is_empty(), "not often enough");
    approved("delete_task", "sensitive", 4, "approved").await;
    approved("mail_send", "critical", 4, "approved").await;
    let now = proposed().await;
    assert_eq!(now.len(), 1, "what is critical asks every time: {now:?}");
    assert_eq!(
        (now[0].kind, now[0].key.as_str(), now[0].times),
        (ProposalKind::Approval, "delete_task", 5)
    );
    turn(&db, me, "corrections_approvals", false).await;
    assert!(proposed().await.is_empty());
    turn(&db, me, "corrections_approvals", true).await;

    // Nothing that is not proposed can be accepted; no is for good.
    let mut tx = db.scoped(me).await.unwrap();
    let refused = habits::answer(&mut tx, me, &tools, ProposalKind::Approval, "mail_send", true).await;
    assert!(refused.is_err());
    habits::answer(&mut tx, me, &tools, ProposalKind::Approval, "delete_task", false)
        .await
        .unwrap();
    assert!(habits::proposals(&mut tx, &tools).await.unwrap().is_empty());
    let rules: i64 = sqlx::query_scalar("SELECT count(*) FROM tool_policies")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(rules, 0, "a no changes nothing");
    tx.rollback().await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    habits::answer(&mut tx, me, &tools, ProposalKind::Approval, "delete_task", true)
        .await
        .unwrap();
    let rule: String = sqlx::query_scalar(
        "SELECT decision::text FROM tool_policies WHERE tool = 'delete_task' AND revoked_at IS NULL",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(rule, "allow");
    tx.commit().await.unwrap();

    // Messages: five of a kind removed in a row, none of them opened.
    let message = async |kind: &'static str, opened: bool| {
        let mut tx = db.scoped(me).await.unwrap();
        let id = notify::notify(
            &mut tx,
            notify::New {
                user_id: me.user_id,
                kind,
                title: "Something".into(),
                body: None,
                subject: json!({}),
                priority: notify::Priority::Normal,
                group_key: None,
                dedup_key: None,
            },
        )
        .await
        .unwrap()
        .unwrap();
        habits::message_seen(&mut tx, me, id, opened).await.unwrap();
        tx.commit().await.unwrap();
    };
    for _ in 0..4 {
        message("automation.result", false).await;
        message("approval.requested", false).await;
    }
    message("automation.result", true).await;
    for _ in 0..4 {
        message("automation.result", false).await;
        message("approval.requested", false).await;
    }
    assert!(proposed().await.is_empty(), "one was opened in between");
    message("automation.result", false).await;
    let now = proposed().await;
    assert_eq!(
        now.len(),
        1,
        "what waits for an answer is never proposed: {now:?}"
    );
    assert_eq!(
        (now[0].kind, now[0].key.as_str()),
        (ProposalKind::Notification, "automation.result")
    );
    let mut tx = db.scoped(me).await.unwrap();
    habits::answer(
        &mut tx,
        me,
        &tools,
        ProposalKind::Notification,
        "automation.result",
        true,
    )
    .await
    .unwrap();
    let settings = notify::settings::get(&mut tx).await.unwrap();
    assert!(!settings.wants(notify::settings::Channel::Push, "automation.result"));
    assert!(settings.wants(notify::settings::Channel::Push, "automation.failed"));
    assert!(habits::proposals(&mut tx, &tools).await.unwrap().is_empty());
}

fn port(var: &str, default: u16) -> u16 {
    std::env::var(var)
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(default)
}

#[tokio::test]
async fn a_draft_is_compared_with_the_email_that_was_sent() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = common::run_job(&db, me, "Answer Luna").await.run_id;
    let (i, s) = (
        port("BRAGNAN_TEST_IMAP_PORT", 53143),
        port("BRAGNAN_TEST_SMTP_PORT", 53025),
    );
    let server = |port| Server {
        host: "127.0.0.1".into(),
        port,
        security: Security::None,
    };
    let settings = Settings {
        private_hosts: vec![format!("127.0.0.1:{i}"), format!("127.0.0.1:{s}")],
        ..Default::default()
    };
    let address = format!("ada-{}@example.test", Uuid::now_v7().simple());
    let password = format!("pw-{}", Uuid::now_v7().simple());
    reqwest::Client::new()
        .post(format!(
            "http://127.0.0.1:{}/api/user",
            port("BRAGNAN_TEST_MAIL_API_PORT", 53080)
        ))
        .json(&json!({ "email": address, "login": address, "password": password }))
        .send()
        .await
        .unwrap_or_else(|e| panic!("the test mail server is not running (make up): {e}"));
    let creds = Credentials {
        username: address.clone(),
        password: Zeroizing::new(password.clone()),
        xoauth2: false,
    };
    let mut folders = imap::test(&server(i), &creds, &settings).await.unwrap();
    // This server has no folder for what was sent: the inbox stands for it.
    folders.sent = Some("INBOX".into());
    let account = {
        let mut tx = db.scoped(me).await.unwrap();
        let a = accounts::create(
            &mut tx,
            &common::env(),
            me,
            accounts::NewAccount {
                label: "Work".into(),
                address: address.clone(),
                display_name: Some("Ada".into()),
                imap: server(i),
                smtp: server(s),
                username: address.clone(),
                secret: accounts::NewSecret::Password(Zeroizing::new(password)),
            },
            &folders,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        a.id
    };
    let to = ["Luna <luna@example.test>".to_owned()];
    let job = |habit_id, looked| DraftJob {
        tenant_id: me.tenant_id,
        user_id: me.user_id,
        habit_id,
        account_id: account,
        looked,
    };
    let write = async |subject: &str| -> Uuid {
        let body =
            "Dear Luna,\n\nThank you for your message. Tuesday at noon works for me.\n\nBest regards,\nAda";
        let draft = Draft {
            account_id: account,
            to: &to,
            subject,
            body,
        };
        habits::draft_written(&db, me, run, draft).await.unwrap();
        sqlx::query_scalar("SELECT id FROM habits WHERE about = $1")
            .bind(subject)
            .fetch_one(db.system())
            .await
            .unwrap()
    };
    let compare = CompareDraft {
        settings: settings.clone(),
        envelope: common::env(),
    };
    let queued = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = $1")
            .bind(habits::DRAFT_KIND)
            .fetch_one(db.system())
            .await
            .unwrap()
    };

    // Never sent: looked for three times, then forgotten, and nothing is queued any more.
    let never = write("Never sent").await;
    assert!(
        learned(&db, me).await.is_empty(),
        "nothing to show before it is known"
    );
    for looked in 0..3 {
        assert_eq!(queued().await, looked + 1);
        compare.compare(&db, job(never, looked as usize)).await.unwrap();
    }
    assert_eq!(queued().await, 3);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM habits")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);

    // Sent, shorter: that is how they write.
    let lunch = write("Lunch").await;
    let sent = format!(
        "From: Ada <{address}>\r\nTo: Luna <luna@example.test>\r\nSubject: Lunch\r\n\
         Date: {}\r\nMessage-ID: <{}@example.test>\r\n\r\nHi Luna,\r\n\r\nTuesday at noon works.\r\n\r\nAda\r\n\r\n\
         Luna wrote:\r\n> When?\r\n",
        time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc2822)
            .unwrap(),
        Uuid::now_v7().simple()
    );
    let mut session = imap::Session::open(&server(i), &creds, &settings).await.unwrap();
    session
        .append("INBOX", "(\\Seen)", sent.as_bytes())
        .await
        .unwrap();
    session.logout().await;
    compare.compare(&db, job(lunch, 0)).await.unwrap();
    let all = learned(&db, me).await;
    assert_eq!(all.len(), 1);
    assert_eq!(
        all[0].2.as_deref(),
        Some("Hi Luna,\n\nTuesday at noon works.\n\nAda")
    );

    // The next draft is written with it in sight: once in a request, and not in another one's turn.
    let registry = Registry::builtin().with_mail(settings);
    let draft = |step: Uuid, call: &str| {
        let ctx = ToolCtx {
            db: db.clone(),
            scope: me,
            run_id: run,
            step_id: step,
            idempotency_key: format!("{run}:{call}"),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: common::env(),
            outside: false,
            plain: Default::default(),
        };
        let args = json!({ "to": ["bob@example.test"], "subject": "Dinner", "body": "Dear Bob, …" });
        registry.get(mail::DRAFT).unwrap().call(ctx, args)
    };
    let step = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO run_steps (id, tenant_id, run_id, kind, title, tool) VALUES ($1, $2, $3, 'tool', 't', $4)",
    )
    .bind(step)
    .bind(me.tenant_id)
    .bind(run)
    .bind(mail::DRAFT)
    .execute(db.system())
    .await
    .unwrap();
    let out = draft(step, "c1").await.unwrap();
    assert!(out.content.starts_with("Not saved yet."), "{}", out.content);
    assert!(out.content.contains("Tuesday at noon works.") && !out.content.contains("When?"));
    let out = draft(Uuid::now_v7(), "c2").await.unwrap();
    assert!(out.content.starts_with("Draft saved"), "{}", out.content);
}
