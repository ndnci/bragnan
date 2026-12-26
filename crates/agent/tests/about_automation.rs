#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A change asked for from the screen of an automation (ADR-0187): the assistant knows which one it is, reads why it
//! failed, and changes nothing before the person has seen what it was and what it becomes.

mod common;

use bragnan_agent::about_automation;
use bragnan_agent::approvals;
use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::tools::automation_changes::{CHANGE_AUTOMATION, READ_AUTOMATION};
use bragnan_agent::tools::automations::CREATE_AUTOMATION;
use bragnan_agent::tools::{Registry, Shown, ToolCtx};
use bragnan_automations::{self as automations, Automation, Definition, Status};
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use common::{env, seed};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn ada(db: &Db) -> Scope {
    seed(db, Uuid::now_v7(), "ada@example.test", false).await
}

async fn create(db: &Db, me: Scope) -> Automation {
    let d: Definition = serde_json::from_value(json!({
        "name": "Price of the bike", "trigger": "schedule", "schedule_kind": "cron", "schedule": "0 * * * *",
        "timezone": "Europe/Paris", "action": "agent_run", "action_config": { "prompt": "What does the bike cost?" }
    }))
    .unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let a = automations::create(&mut tx, &d, true, OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    a
}

async fn get(db: &Db, me: Scope, id: Uuid) -> Automation {
    let mut tx = db.scoped(me).await.unwrap();
    automations::get(&mut tx, id).await.unwrap()
}

/// The request, asked from the screen of this automation.
async fn asked(db: &Db, me: Scope, about: Uuid, text: &str) -> RunJob {
    let start = StartRun {
        text: text.to_owned(),
        new_topic: true,
        about_automation: Some(about),
        ..StartRun::default()
    };
    let (run, _) = runs::start(db, me, start).await.unwrap();
    RunJob {
        run_id: run.id,
        tenant_id: me.tenant_id,
        user_id: me.user_id,
    }
}

async fn work(db: &Db, job: &RunJob) {
    let models = Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-no-models"));
    execute(
        db,
        &env(),
        Mode::Test,
        &Registry::builtin(),
        &models,
        job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
}

async fn ctx(db: &Db, me: Scope, run_id: Uuid) -> ToolCtx {
    ToolCtx {
        db: db.clone(),
        scope: me,
        run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: Uuid::now_v7().to_string(),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env(),
        outside: false,
    }
}

async fn failed(db: &Db, me: Scope, a: Uuid) {
    sqlx::query(
        "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, dedup_key, status,
            finished_at, error_code, log)
         VALUES (gen_random_uuid(), $1, $2, $3, 'schedule', now(), 'once', 'failed', now(), 'no_provider', 'no price found')",
    )
    .bind(me.tenant_id)
    .bind(a)
    .bind(me.user_id)
    .execute(db.system())
    .await
    .unwrap();
}

#[tokio::test]
async fn a_conversation_knows_which_automation_it_is_about() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let a = create(&db, me).await;
    let job = asked(&db, me, a.id, "Repair it").await;
    let mut tx = db.scoped(me).await.unwrap();
    let conversation = runs::get(&mut tx, job.run_id).await.unwrap().conversation_id;
    let about = about_automation::of_conversation(&mut tx, conversation).await;
    assert_eq!(about.unwrap(), Some(a.id));

    // What was said stays when it is deleted, and is about nothing in particular.
    automations::delete(&mut tx, a.id).await.unwrap();
    let about = about_automation::of_conversation(&mut tx, conversation).await;
    assert_eq!(about.unwrap(), None);
}

#[tokio::test]
async fn it_reads_why_it_failed_and_shows_each_change_before_it_is_made() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let a = create(&db, me).await;
    failed(&db, me, a.id).await;
    let job = asked(&db, me, a.id, "Every morning at 8 is enough").await;
    let c = ctx(&db, me, job.run_id).await;
    let tools = Registry::builtin();
    let read = tools.get(READ_AUTOMATION).unwrap();
    let change = tools.get(CHANGE_AUTOMATION).unwrap();

    assert!(read.outside_content(), "what it answered may come from a page");
    let out = read
        .call(c.clone(), json!({ "automation_id": a.id }))
        .await
        .unwrap()
        .content;
    for said in ["0 * * * *", "no_provider", "no price found"] {
        assert!(out.contains(said), "{said}: {out}");
    }

    let args = json!({ "automation_id": a.id, "schedule": "0 8 * * *", "on": false });
    assert!(change.refusal(&c, &args).await.is_none());
    let shown = change.approval_shown(&c, &args).await.unwrap();
    assert_eq!(
        shown[..3],
        [
            Shown::text("automation", "Price of the bike"),
            Shown::text("schedule_now", "0 * * * *"),
            Shown::text("schedule_new", "0 8 * * *"),
        ]
    );
    assert_eq!(shown[3].name, "next_runs");
    assert!(
        shown[3].text.contains("08:00") && shown[3].text.contains("Europe/Paris"),
        "{shown:?}"
    );
    assert_eq!(shown[4..], [Shown::text("paused", "Price of the bike")]);

    change.call(c.clone(), args).await.unwrap();
    let now_is = get(&db, me, a.id).await;
    assert_eq!(
        (now_is.schedule.as_deref(), now_is.status),
        (Some("0 8 * * *"), Status::Paused)
    );
    assert_eq!(now_is.action_config["prompt"], json!("What does the bike cost?"));
}

#[tokio::test]
async fn what_cannot_be_is_never_put_to_the_person() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let a = create(&db, me).await;
    let job = asked(&db, me, a.id, "Repair it").await;
    let c = ctx(&db, me, job.run_id).await;
    let tools = Registry::builtin();
    let change = tools.get(CHANGE_AUTOMATION).unwrap();
    for wrong in [
        json!({ "automation_id": a.id, "schedule": "every morning" }),
        json!({ "automation_id": a.id, "title": "Price" }),
        json!({ "automation_id": a.id, "run_at": "2030-01-01T08:00:00Z" }),
        json!({ "automation_id": Uuid::now_v7(), "on": false }),
    ] {
        assert!(change.refusal(&c, &wrong).await.is_some(), "{wrong}");
        assert!(change.call(c.clone(), wrong.clone()).await.is_err(), "{wrong}");
    }
    let new = tools.get(CREATE_AUTOMATION).unwrap();
    let table = json!({
        "name": "Accepted", "trigger": "event", "event_kind": "table.value_set", "event_filter": {},
        "action": "create_task", "action_config": { "title": "Answer" }
    });
    let refused = new.refusal(&c, &table).await.unwrap();
    assert!(refused.told.contains("event_filter"), "{}", refused.told);

    // Another person's automation is not there for them.
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    let theirs = ctx(&db, bob, asked(&db, bob, a.id, "Repair it").await.run_id).await;
    let args = json!({ "automation_id": a.id, "on": false });
    assert!(change.refusal(&theirs, &args).await.is_some());
    assert!(change.approval_shown(&theirs, &args).await.is_none());
}

#[tokio::test]
async fn the_request_waits_for_the_person_and_nothing_is_changed_without_them() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let a = create(&db, me).await;
    let args: Value = json!({ "automation_id": a.id, "prompt": "What does the bike cost, in one line?" });
    let job = asked(&db, me, a.id, &format!("[[tool:{CHANGE_AUTOMATION} {args}]]")).await;
    work(&db, &job).await;
    let mut tx = db.scoped(me).await.unwrap();
    let waiting = approvals::list_pending(&mut tx).await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].tool, CHANGE_AUTOMATION);
    drop(tx);
    assert_eq!(
        get(&db, me, a.id).await.action_config["prompt"],
        json!("What does the bike cost?")
    );
}
