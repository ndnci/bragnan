#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Remind me Thursday at 9 to call the bank" in one sentence (ADR-0068): the assistant sets the
//! reminder without asking (it only ever sends the person their own text), lists and cancels it.

mod common;

use bragnan_agent::executor::execute;
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn say(db: &Db, scope: Scope, text: &str) -> String {
    let job = common::run_job(db, scope, text).await;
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
    sqlx::query_scalar("SELECT status::text FROM runs WHERE id = $1")
        .bind(job.run_id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_reminder_is_set_in_one_sentence_without_asking() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let at = (time::OffsetDateTime::now_utc() + time::Duration::days(3))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let ask = format!(
        r#"Remind me Thursday at 9 to call the bank [[tool:create_reminder {{"text":"Call the bank","at":"{at}"}}]]"#
    );
    assert_eq!(say(&db, me, &ask).await, "succeeded");
    let (text, purpose, by_agent): (String, String, bool) = sqlx::query_as(
        "SELECT action_config->>'title', purpose, created_by_agent FROM automations WHERE user_id = $1",
    )
    .bind(me.user_id)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(
        (text.as_str(), purpose.as_str(), by_agent),
        ("Call the bank", "reminder", true)
    );
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM approvals WHERE user_id = $1")
        .bind(me.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(approvals, 0, "a reminder does not ask");

    let id: Uuid = sqlx::query_scalar("SELECT id FROM automations WHERE user_id = $1")
        .bind(me.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let cancel = format!(r#"Forget it [[tool:cancel_reminder {{"id":"{id}"}}]]"#);
    assert_eq!(say(&db, me, &cancel).await, "succeeded");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM automations WHERE user_id = $1")
        .bind(me.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
}
