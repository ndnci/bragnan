#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Task tools in runs: what the user asks for is created, what the agent adds on its own is only
//! proposed, every change carries the run, and deleting asks first.

use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::runs::{self, RunJob};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

async fn run(db: &Db, job: &RunJob) -> String {
    execute(
        db,
        &env(),
        Mode::Test,
        &Registry::builtin(),
        &Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-no-models")),
        job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let scope = Scope {
        tenant_id: job.tenant_id,
        user_id: job.user_id,
    };
    let mut tx = db.scoped(scope).await.unwrap();
    runs::get(&mut tx, job.run_id).await.unwrap().status
}

async fn tasks_of(db: &Db, scope: Scope) -> Vec<(String, bool, bool, Option<Uuid>, String)> {
    let mut tx = db.scoped(scope).await.unwrap();
    sqlx::query_as(
        "SELECT title, needs_review, created_by_agent, created_run_id, status::text FROM tasks ORDER BY created_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_agent_creates_proposes_updates_and_asks_before_deleting() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;

    let asked = run_job(
        &db,
        ada,
        r#"Add a task to buy stamps. [[tool:create_task {"title":"Buy stamps","due":"2027-03-01","priority":2,"user_requested":true}]]"#,
    )
    .await;
    assert_eq!(run(&db, &asked).await, "succeeded");
    let proposed = run_job(
        &db,
        ada,
        r#"My passport expires soon. [[tool:create_task {"title":"Renew the passport","user_requested":false}]]"#,
    )
    .await;
    assert_eq!(run(&db, &proposed).await, "succeeded");
    let rows = tasks_of(&db, ada).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].1, rows[0].2, rows[0].3),
        (false, true, Some(asked.run_id))
    );
    assert!(rows[1].1, "not asked for: proposed for review");
    // The step names the task it made, so the result can open it (never sent to the model).
    let (task_id, subject): (Uuid, serde_json::Value) = {
        let mut tx = db.scoped(ada).await.unwrap();
        let id = sqlx::query_scalar("SELECT id FROM tasks WHERE created_run_id = $1")
            .bind(asked.run_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let subject = sqlx::query_scalar(
            "SELECT payload->'subject' FROM run_events WHERE run_id = $1 AND type = 'step.updated'
               AND jsonb_typeof(payload->'subject') = 'object' ORDER BY seq DESC LIMIT 1",
        )
        .bind(asked.run_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        (id, subject)
    };
    assert_eq!(
        subject,
        serde_json::json!({ "kind": "task", "id": task_id.to_string() })
    );

    // Secrets are refused.
    let secret = run_job(
        &db,
        ada,
        r#"[[tool:create_task {"title":"Card 4111 1111 1111 1111 cvv 123","user_requested":true}]]"#,
    )
    .await;
    run(&db, &secret).await;
    assert_eq!(tasks_of(&db, ada).await.len(), 2);

    // Listing and updating.
    let id: Uuid = {
        let mut tx = db.scoped(ada).await.unwrap();
        sqlx::query_scalar("SELECT id FROM tasks WHERE title = 'Buy stamps'")
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    let done = run_job(
        &db,
        ada,
        &format!(
            r#"I bought the stamps, mark the task done. [[tool:update_task {{"id":"{id}","status":"done"}}]]"#
        ),
    )
    .await;
    assert_eq!(run(&db, &done).await, "succeeded");
    assert_eq!(tasks_of(&db, ada).await[0].4, "done");
    let by_agent: (bool, Option<Uuid>) = {
        let mut tx = db.scoped(ada).await.unwrap();
        sqlx::query_as("SELECT by_agent, run_id FROM task_events WHERE kind = 'status'")
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    assert_eq!(by_agent, (true, Some(done.run_id)));

    // Deleting asks the user first: the run waits and nothing is deleted.
    let delete = run_job(
        &db,
        ada,
        &format!(r#"Delete that task. [[tool:delete_task {{"id":"{id}"}}]]"#),
    )
    .await;
    assert_eq!(run(&db, &delete).await, "waiting_user");
    assert_eq!(tasks_of(&db, ada).await.len(), 2);
}
