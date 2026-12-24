#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The first conversation: nothing is saved before the assistant said something, what follows is part of it
//! until something about the person is saved, and what identifies them is on their own card.

mod common;

use bragnan_agent::executor::execute;
use bragnan_agent::introduction::INTRODUCTION;
use bragnan_agent::memory::Embedders;
use bragnan_agent::private::Private;
use bragnan_agent::runs::{self, Run, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use common::{claimed, env, seed};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// The offline model calls the tools the message names; one that is not offered is not there.
fn call(tool: &str, args: serde_json::Value) -> String {
    format!("[[tool:{tool} {args}]]")
}

async fn ask(db: &Db, scope: Scope, text: &str, input: StartRun) -> Run {
    let input = StartRun {
        text: text.into(),
        ..input
    };
    let run = runs::start(db, scope, input).await.unwrap().0;
    claimed(db).await;
    let job = RunJob {
        run_id: run.id,
        tenant_id: scope.tenant_id,
        user_id: scope.user_id,
    };
    execute(
        db,
        &env(),
        Mode::Test,
        &Registry::builtin(),
        &Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-no-models")),
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    run
}

fn after(run: &Run) -> StartRun {
    StartRun {
        conversation_id: Some(run.conversation_id),
        ..Default::default()
    }
}

async fn count(db: &Db, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db.system()).await.unwrap()
}

#[tokio::test]
async fn nothing_is_saved_before_a_word_was_said_and_it_ends_once_something_is() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let saves = [
        call(
            "remember",
            json!({ "content": "Ada is a baker", "layer": "profile", "user_stated": true }),
        ),
        call("save_person", json!({ "me": true, "nickname": "Ada the baker" })),
    ]
    .join(" ");

    let first = StartRun {
        introduction: true,
        new_topic: true,
        ..Default::default()
    };
    let first = ask(&db, ada, &saves, first).await;
    assert_eq!(first.purpose.as_deref(), Some(INTRODUCTION));
    assert_eq!(count(&db, "SELECT count(*) FROM memory_items").await, 0);
    assert_eq!(count(&db, "SELECT count(*) FROM people").await, 0);

    // What follows is part of it, without saying it again.
    let second = ask(&db, ada, "I bake bread", after(&first)).await;
    assert_eq!(second.purpose.as_deref(), Some(INTRODUCTION));
    let agreed = ask(&db, ada, &saves, after(&second)).await;
    assert_eq!(agreed.purpose.as_deref(), Some(INTRODUCTION));
    assert_eq!(count(&db, "SELECT count(*) FROM memory_items").await, 1);
    let cards: Vec<(String, bool, Option<String>)> = sqlx::query_as(
        "SELECT e.name, p.is_self, p.nickname FROM people p JOIN entities e ON e.id = p.entity_id",
    )
    .fetch_all(db.system())
    .await
    .unwrap();
    let name: String = sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1")
        .bind(ada.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(cards, [(name, true, Some("Ada the baker".into()))]);

    // It did what it was for: the conversation goes on as any other.
    let next = ask(&db, ada, "What is on today?", after(&agreed)).await;
    assert_eq!(next.purpose, None);
}

#[tokio::test]
async fn an_ordinary_or_private_request_is_not_a_first_conversation() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let usual = ask(&db, ada, "Hello", StartRun::default()).await;
    assert_eq!(usual.purpose, None);
    let private = StartRun {
        introduction: true,
        private: Some(Private::WithMemory),
        ..Default::default()
    };
    assert_eq!(ask(&db, ada, "Hello", private).await.purpose, None);
}
