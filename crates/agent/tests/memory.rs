#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Memory in runs: routing to a context, remembering through the tool, recalling in a later run,
//! refusing secrets, and private mode.

use bragnan_agent::events;
use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::runs::{self, RunJob};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_memory::store;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

async fn run(db: &Db, job: &RunJob) {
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
}

async fn events_of(db: &Db, scope: Scope, run: Uuid) -> Vec<(String, serde_json::Value)> {
    let mut tx = db.scoped(scope).await.unwrap();
    events::list_after(&mut tx, run, 0, 200)
        .await
        .unwrap()
        .into_iter()
        .map(|e| (e.kind, e.payload))
        .collect()
}

async fn active_items(db: &Db, scope: Scope) -> Vec<(String, String)> {
    let mut tx = db.scoped(scope).await.unwrap();
    sqlx::query_as(
        "SELECT content, status::text FROM memory_items WHERE superseded_at IS NULL ORDER BY created_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

#[tokio::test]
async fn remember_then_recall_in_a_later_run() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;

    let first = run_job(
        &db,
        ada,
        r#"I live in Lyon now. [[tool:remember {"content":"The user lives in Lyon","layer":"profile","fact_key":"user.city","user_stated":true}]]"#,
    )
    .await;
    run(&db, &first).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let r = runs::get(&mut tx, first.run_id).await.unwrap();
    drop(tx);
    assert_eq!(r.status, "succeeded");
    assert!(r.context_id.is_some(), "the run works in a context");
    let evs = events_of(&db, ada, first.run_id).await;
    let routed = evs.iter().find(|(k, _)| k == "context.routed").expect("routed");
    assert_eq!(routed.1["created"], true);
    assert_eq!(
        active_items(&db, ada).await,
        vec![("The user lives in Lyon".to_string(), "confirmed".to_string())]
    );

    // A later question finds it and says so.
    let second = run_job(&db, ada, "Which city do I live in?").await;
    run(&db, &second).await;
    let evs = events_of(&db, ada, second.run_id).await;
    let used = evs.iter().find(|(k, _)| k == "memory.used").expect("memory used");
    assert!(used.1["items"][0]["snippet"].as_str().unwrap().contains("Lyon"));
    let topic = r.context_id.unwrap().to_string();
    assert!(
        used.1["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n == topic.as_str()),
        "the event names the topic the memory belongs to: {}",
        used.1
    );
    let mut tx = db.scoped(ada).await.unwrap();
    let used: bool =
        sqlx::query_scalar("SELECT last_used_at IS NOT NULL FROM memory_items WHERE fact_key = 'user.city'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(used, "using a memory is recorded");

    // The graph shows the topic the runs were filed under.
    let g = bragnan_memory::graph::graph(
        &mut tx,
        &bragnan_memory::graph::GraphQuery {
            depth: 2,
            limit: 50,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(g.nodes.iter().any(|n| n.kind == "context"));
}

#[tokio::test]
async fn secrets_are_refused_and_private_mode_remembers_nothing() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;

    let job = run_job(
        &db,
        ada,
        r#"[[tool:remember {"content":"My bank password: Tr0ub4dor&3xyz","layer":"profile","user_stated":true}]]"#,
    )
    .await;
    run(&db, &job).await;
    assert!(active_items(&db, ada).await.is_empty());

    let mut tx = db.scoped(ada).await.unwrap();
    store::set_private_mode(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    let job = run_job(
        &db,
        ada,
        r#"[[tool:remember {"content":"The user likes jazz","layer":"profile","user_stated":true}]]"#,
    )
    .await;
    run(&db, &job).await;
    assert!(active_items(&db, ada).await.is_empty());
    let evs = events_of(&db, ada, job.run_id).await;
    assert!(
        evs.iter().all(|(k, _)| k != "context.routed"),
        "private messages are not filed"
    );
    let mut tx = db.scoped(ada).await.unwrap();
    let r = runs::get(&mut tx, job.run_id).await.unwrap();
    let msgs = runs::messages(&mut tx, r.conversation_id, 10).await.unwrap();
    let private: Vec<bool> = msgs
        .iter()
        .filter(|m| m.run_id == Some(job.run_id) || Some(m.id) == r.input_message_id)
        .map(|m| m.ephemeral)
        .collect();
    assert!(!private.is_empty() && private.iter().all(|e| *e), "{private:?}");
}
