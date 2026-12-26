#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the assistant asks of the person's phone (ADR-0171), end to end against PostgreSQL and the real executor with
//! the offline model.

use bragnan_agent::approvals::{self, Approval, Remember};
use bragnan_agent::executor::execute;
use bragnan_agent::runs::{self, RunJob};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use serde_json::{Value, json};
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
        &bragnan_agent::memory::Embedders::new(
            env(),
            Mode::Test,
            std::env::temp_dir().join("bragnan-no-models"),
        ),
        job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
}

async fn pair(db: &Db, scope: Scope) {
    sqlx::query(
        "INSERT INTO sessions (id, tenant_id, user_id, token_hash, kind, expires_at)
         VALUES ($1, $2, $3, $4, 'mobile', now() + interval '1 day')",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(Uuid::now_v7().as_bytes().to_vec())
    .execute(db.system())
    .await
    .unwrap();
}

/// How the run ended, and how its only call of a tool did.
async fn ended(db: &Db, scope: Scope, job: &RunJob) -> (String, String, String) {
    let mut tx = db.scoped(scope).await.unwrap();
    let (step, result): (String, Value) = sqlx::query_as(
        "SELECT status::text, tool_result FROM run_steps WHERE run_id = $1 AND kind = 'tool' ORDER BY created_at DESC LIMIT 1",
    )
    .bind(job.run_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let status = runs::get(&mut tx, job.run_id).await.unwrap().status;
    let content = result["content"].as_str().unwrap_or_default().to_owned();
    (status, step, content)
}

async fn waiting(db: &Db, scope: Scope) -> Vec<Approval> {
    let mut tx = db.scoped(scope).await.unwrap();
    approvals::list_pending(&mut tx).await.unwrap()
}

const WHERE: &str = r#"Bakeries? [[tool:my_phone {"what":"where","why":"To find a bakery near you"}]]"#;

#[tokio::test]
async fn a_phone_gives_what_its_person_sends_and_no_more() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    pair(&db, ada).await;
    let job = run_job(&db, ada, WHERE).await;
    run(&db, &job).await;

    let q = waiting(&db, ada).await.remove(0);
    let asked = q.question.as_ref().unwrap().0.phone.as_ref().unwrap();
    assert_eq!(asked.why, "To find a bakery near you");
    assert!(!q.can_remember());
    let (title, body): (String, String) =
        sqlx::query_as("SELECT title, body FROM notifications ORDER BY created_at DESC, id DESC LIMIT 1")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(
        (title.as_str(), body.as_str()),
        ("Your assistant asks your phone", "To find a bakery near you")
    );

    // A yes is not a place, nor is one that is nowhere, nor somebody else's.
    assert!(
        approvals::decide(&db, ada, q.id, true, Remember::Once, None)
            .await
            .is_err()
    );
    let nowhere = json!({ "phone": { "latitude": 948.0, "longitude": 2.35 } });
    let e = approvals::reply(&db, ada, q.id, &nowhere).await.unwrap_err();
    assert_eq!(e.fields[0].field, "phone");
    let place = json!({ "phone": { "latitude": 48.85678, "longitude": 2.35123, "accuracy": 12.0 } });
    assert!(approvals::reply(&db, bob, q.id, &place).await.is_err());
    approvals::reply(&db, ada, q.id, &place).await.unwrap();
    run(&db, &job).await;

    let (status, step, content) = ended(&db, ada, &job).await;
    assert_eq!((status.as_str(), step.as_str()), ("succeeded", "succeeded"));
    // Its area was asked, not the exact place.
    assert!(
        content.contains("latitude 48.86000, longitude 2.35000, within 1000 m"),
        "{content}"
    );
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM approvals WHERE reply IS NOT NULL")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(kept, 0, "forgotten once it was used");
}

#[tokio::test]
async fn nothing_is_asked_without_a_phone_and_a_no_goes_on() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let job = run_job(&db, ada, WHERE).await;
    run(&db, &job).await;
    assert!(waiting(&db, ada).await.is_empty());
    let (status, _, content) = ended(&db, ada, &job).await;
    assert_eq!(status, "succeeded");
    assert!(content.contains("No phone is paired"), "{content}");

    pair(&db, ada).await;
    let job = run_job(&db, ada, WHERE).await;
    run(&db, &job).await;
    let q = waiting(&db, ada).await.remove(0);
    approvals::decide(&db, ada, q.id, false, Remember::Once, None)
        .await
        .unwrap();
    run(&db, &job).await;
    let (status, step, content) = ended(&db, ada, &job).await;
    assert_eq!((status.as_str(), step.as_str()), ("succeeded", "cancelled"));
    assert!(content.contains("declined to answer"), "{content}");
}
