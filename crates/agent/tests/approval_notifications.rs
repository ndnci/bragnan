#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A pending approval reaches the person as a notification (on their devices when they are not
//! watching), and is marked read once answered.

mod common;

use bragnan_agent::approvals::{self, Remember};
use bragnan_agent::executor::execute;
use bragnan_agent::grants;
use bragnan_agent::runs::RunJob;
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn run(db: &Db, scope: Scope, run_id: Uuid) {
    let job = RunJob {
        run_id,
        tenant_id: scope.tenant_id,
        user_id: scope.user_id,
    };
    let embedders = bragnan_agent::memory::Embedders::new(
        common::env(),
        Mode::Test,
        std::env::temp_dir().join("bragnan-no-models"),
    );
    execute(
        db,
        &common::env(),
        Mode::Test,
        &Registry::builtin(),
        &embedders,
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
}

async fn run_status(db: &Db, run_id: Uuid) -> String {
    sqlx::query_scalar("SELECT status::text FROM runs WHERE id = $1")
        .bind(run_id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_pending_approval_notifies_the_person_until_it_is_answered() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    // create_automation is sensitive: it asks.
    let ask = r#"Remind me [[tool:create_automation {"name":"Water the plants","trigger":"schedule","schedule_kind":"cron","schedule":"0 9 * * *","action":"notify","action_config":{"title":"Water the plants"}}]]"#;
    let job = common::run_job(&db, me, ask).await;
    run(&db, me, job.run_id).await;
    assert_eq!(run_status(&db, job.run_id).await, "waiting_user");

    let mut tx = db.scoped(me).await.unwrap();
    let pending = approvals::list_pending(&mut tx).await.unwrap();
    assert_eq!(pending.len(), 1);
    let (kind, title, body, priority, read): (
        String,
        String,
        Option<String>,
        String,
        Option<OffsetDateTime>,
    ) = sqlx::query_as(
        "SELECT kind, title, body, priority::text, read_at FROM notifications WHERE dedup_key = $1",
    )
    .bind(format!("approval:{}", pending[0].id))
    .fetch_one(&mut *tx)
    .await
    .expect("a notification for the pending approval");
    tx.commit().await.unwrap();
    assert_eq!(kind, "approval.requested");
    assert_eq!(title, "Your approval is needed");
    assert_eq!(
        body.as_deref(),
        Some("Create an automation: Bragnan waits for your answer.")
    );
    assert_eq!((priority.as_str(), read), ("high", None));

    // Answered: the notification is read.
    approvals::decide(&db, me, pending[0].id, false, Remember::Once, None)
        .await
        .unwrap();
    let read: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT read_at FROM notifications WHERE dedup_key = $1")
            .bind(format!("approval:{}", pending[0].id))
            .fetch_one(db.system())
            .await
            .unwrap();
    assert!(read.is_some());
}

/// A run of the automation, up to its end or to what it asks.
async fn automation_run(db: &Db, me: Scope, automation: Option<Uuid>, text: &str) -> Uuid {
    let job = common::run_job(db, me, text).await;
    sqlx::query("UPDATE runs SET automation_id = $2 WHERE id = $1")
        .bind(job.run_id)
        .bind(automation)
        .execute(db.system())
        .await
        .unwrap();
    run(db, me, job.run_id).await;
    job.run_id
}

/// Each run of an automation is another request: "until this request ends" asked again every morning (ADR-0268).
#[tokio::test]
async fn what_an_automation_asks_can_be_allowed_in_all_its_runs() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let ask = r#"Look [[tool:create_automation {"name":"Water the plants","trigger":"schedule","schedule_kind":"cron","schedule":"0 9 * * *","action":"notify","action_config":{"title":"Water the plants"}}]]"#;
    let def = Registry::builtin()
        .get("create_automation")
        .unwrap()
        .def()
        .clone();
    let mut automations = Vec::new();
    for name in ["Mentions", "Report"] {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO automations (id, tenant_id, workspace_id, user_id, name, trigger, action)
             SELECT $1, $2, w.id, $3, $4, 'manual', 'agent_run' FROM workspaces w WHERE w.tenant_id = $2 LIMIT 1",
        )
        .bind(id)
        .bind(me.tenant_id)
        .bind(me.user_id)
        .bind(name)
        .execute(db.system())
        .await
        .unwrap();
        automations.push(id);
    }
    let (mentions, report) = (automations[0], automations[1]);

    // The message says which automation waits, and before what.
    let first = automation_run(&db, me, Some(mentions), ask).await;
    let other = automation_run(&db, me, Some(report), ask).await;
    let mut tx = db.scoped(me).await.unwrap();
    let asked = approvals::list_pending(&mut tx).await.unwrap();
    drop(tx);
    let a = asked.iter().find(|a| a.run_id == first).unwrap();
    assert_eq!(a.automation_name.as_deref(), Some("Mentions"));
    let (title, body): (String, String) =
        sqlx::query_as("SELECT title, body FROM notifications WHERE dedup_key = $1")
            .bind(format!("approval:{}", a.id))
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(title, "“Mentions” waits for your approval");
    assert_eq!(
        body,
        "This automation stopped before this: Create an automation. It goes on once you answer."
    );

    // The runs that follow do not ask; those of another automation and a request of the person do.
    approvals::decide(&db, me, a.id, true, Remember::Automation, Some(&def))
        .await
        .unwrap();
    run(&db, me, first).await;
    assert_eq!(run_status(&db, first).await, "succeeded");
    let again = automation_run(&db, me, Some(mentions), ask).await;
    assert_eq!(run_status(&db, again).await, "succeeded");
    assert_eq!(run_status(&db, other).await, "waiting_user");
    let mine = automation_run(&db, me, None, ask).await;
    assert_eq!(run_status(&db, mine).await, "waiting_user");
    let mut tx = db.scoped(me).await.unwrap();
    let asked = approvals::list_pending(&mut tx).await.unwrap();
    drop(tx);
    let a = asked.iter().find(|a| a.run_id == mine).unwrap();
    assert_eq!(a.automation_name, None);
    assert!(
        approvals::decide(&db, me, a.id, true, Remember::Automation, Some(&def))
            .await
            .is_err(),
        "there is no automation to allow it in"
    );

    // Permissions lists it with its automation, and it asks again once it is taken back.
    let mut tx = db.scoped(me).await.unwrap();
    let given = grants::lasting(&mut tx).await.unwrap();
    assert_eq!(given.len(), 1);
    assert_eq!(given[0].automation.as_deref(), Some("Mentions"));
    grants::revoke(&mut tx, given[0].id).await.unwrap();
    tx.commit().await.unwrap();
    let last = automation_run(&db, me, Some(mentions), ask).await;
    assert_eq!(run_status(&db, last).await, "waiting_user");

    // Allowed in every automation: what the others wait for is settled too, and the person's own requests still ask.
    assert!(
        approvals::decide(&db, me, a.id, true, Remember::Automations, Some(&def))
            .await
            .is_err(),
        "no automation asks"
    );
    let mut tx = db.scoped(me).await.unwrap();
    let asked = approvals::list_pending(&mut tx).await.unwrap();
    drop(tx);
    let a = asked.iter().find(|a| a.run_id == last).unwrap();
    approvals::decide(&db, me, a.id, true, Remember::Automations, Some(&def))
        .await
        .unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let left = approvals::list_pending(&mut tx).await.unwrap();
    let given = grants::lasting(&mut tx).await.unwrap();
    drop(tx);
    assert_eq!(left.iter().map(|a| a.run_id).collect::<Vec<_>>(), [mine]);
    assert_eq!(given.len(), 1);
    assert!(given[0].automations && given[0].automation.is_none() && given[0].expires_at.is_none());
    for automation in [mentions, report] {
        let after = automation_run(&db, me, Some(automation), ask).await;
        assert_eq!(run_status(&db, after).await, "succeeded");
    }
    let own = automation_run(&db, me, None, ask).await;
    assert_eq!(run_status(&db, own).await, "waiting_user");
}
