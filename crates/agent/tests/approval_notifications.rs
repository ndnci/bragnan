#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A pending approval reaches the person as a notification (on their devices when they are not
//! watching), and is marked read once answered.

mod common;

use bragnan_agent::approvals::{self, Remember};
use bragnan_agent::executor::execute;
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
