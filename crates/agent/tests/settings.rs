#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Settings from the chat (ADR-0040), end to end with the offline model.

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

async fn run(db: &Db, scope: Scope, text: &str) -> runs::Run {
    let job: RunJob = run_job(db, scope, text).await;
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
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    runs::get(&mut tx, job.run_id).await.unwrap()
}

async fn change(db: &Db, scope: Scope, id: &str, value: Value) -> runs::Run {
    let args = json!({ "id": id, "value": value });
    run(db, scope, &format!("[[tool:change_setting {args}]]")).await
}

async fn reply(db: &Db, scope: Scope, run: &runs::Run) -> String {
    let mut tx = db.scoped(scope).await.unwrap();
    runs::messages(&mut tx, run.conversation_id, 50)
        .await
        .unwrap()
        .into_iter()
        .rfind(|m| m.role == "agent")
        .map(|m| m.content)
        .unwrap_or_default()
}

async fn steps(db: &Db, run: Uuid) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT tool, status::text FROM run_steps WHERE run_id = $1 AND kind = 'tool' ORDER BY created_at",
    )
    .bind(run)
    .fetch_all(db.system())
    .await
    .unwrap()
}

async fn theme(db: &Db, scope: Scope) -> String {
    sqlx::query_scalar("SELECT theme FROM users WHERE id = $1")
        .bind(scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn settings_are_found_and_changed_from_the_chat_but_never_permissions() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;

    // Finding says what exists, its value and where it is.
    let r = run(&db, ada, r#"[[tool:find_settings {"query":"dark"}]]"#).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    let text = reply(&db, ada, &r).await;
    assert!(text.contains("- theme:") && text.contains("Now:"), "{text}");

    // Comfort settings change through the same functions as the Settings screens.
    let r = change(&db, ada, "theme", json!("Dark")).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(theme(&db, ada).await, "dark");
    assert!(reply(&db, ada, &r).await.contains("To undo"));

    // Listening again needs answers read aloud: both are turned on.
    change(&db, ada, "voice.conversation", json!(true)).await;
    let voice: (bool, bool) =
        sqlx::query_as("SELECT speak_replies, conversation FROM voice_settings WHERE user_id = $1")
            .bind(ada.user_id)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(voice, (true, true));

    change(&db, ada, "notifications.quiet_hours", json!("22:00-07:00")).await;
    let quiet: (Option<i16>, Option<i16>) =
        sqlx::query_as("SELECT quiet_start, quiet_end FROM notification_settings WHERE user_id = $1")
            .bind(ada.user_id)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(quiet, (Some(22 * 60), Some(7 * 60)));

    // A wrong value is explained; nothing changes.
    let r = change(&db, ada, "theme", json!("purple")).await;
    assert_eq!(steps(&db, r.id).await[0].1, "failed");
    assert_eq!(theme(&db, ada).await, "dark");

    // Permissions, sign-in and the like are never changed from the chat.
    for id in ["permissions", "kill_switch", "two_step_sign_in", "api_tokens"] {
        let r = change(&db, ada, id, json!("off")).await;
        assert_eq!(steps(&db, r.id).await[0].1, "failed", "{id}");
    }
    let rules: i64 = sqlx::query_scalar("SELECT count(*) FROM tool_policies")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(rules, 0);
    let halted: Option<String> =
        sqlx::query_scalar("SELECT halted_at::text FROM agents WHERE owner_user_id = $1")
            .bind(ada.user_id)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(halted, None);
}

#[tokio::test]
async fn a_page_opens_first_by_its_name_until_it_is_gone() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let eve = seed(&db, Uuid::now_v7(), "eve@example.test", false).await;
    let made = |scope: Scope, name: &'static str| {
        let db = &db;
        async move {
            let mut tx = db.scoped(scope).await.unwrap();
            let asked = bragnan_pages::PageRequest {
                name: Some(name.into()),
                ..Default::default()
            };
            let page = bragnan_pages::create(&mut tx, &asked, &bragnan_pages::Here::assistant())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            page.id
        }
    };
    let first = || async {
        bragnan_identity::profile::me(&db, ada)
            .await
            .unwrap()
            .user
            .preferences
            .first_page
    };
    let trip = made(ada, "Trip").await;
    let hers = made(eve, "Hers").await;

    let r = change(&db, ada, "first_page", json!("trip")).await;
    assert_eq!(
        steps(&db, r.id).await[0].1,
        "succeeded",
        "{}",
        reply(&db, ada, &r).await
    );
    assert_eq!(first().await, trip.to_string());

    // The page of somebody else is not there for this person, nor is one that was never made.
    for wrong in [json!("Hers"), json!(hers), json!("Nowhere")] {
        let r = change(&db, ada, "first_page", wrong).await;
        assert_eq!(steps(&db, r.id).await[0].1, "failed");
        assert_eq!(first().await, trip.to_string());
    }

    change(&db, ada, "first_page", json!("none")).await;
    assert_eq!(first().await, "");

    // Deleted, it gives way to the home screen by itself.
    change(&db, ada, "first_page", json!(trip)).await;
    assert_eq!(first().await, trip.to_string());
    let mut tx = db.scoped(ada).await.unwrap();
    bragnan_pages::delete(&mut tx, trip).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(first().await, "");
}

#[tokio::test]
async fn a_new_time_zone_says_what_still_goes_by_the_old_one() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let planned = json!({ "text": "Take the pills", "at": "2099-07-01T08:00:00Z", "repeat": "daily" });
    let r = run(&db, ada, &format!("[[tool:create_reminder {planned}]]")).await;
    assert_eq!(
        steps(&db, r.id).await[0].1,
        "succeeded",
        "{}",
        reply(&db, ada, &r).await
    );

    let r = change(&db, ada, "timezone", json!("Europe/Paris")).await;
    let text = reply(&db, ada, &r).await;
    assert!(text.contains("still go by another zone: 1 by UTC"), "{text}");
    let args = json!({ "id": "timezone", "value": "Europe/Paris", "move_schedules_from": "UTC" });
    let r = run(&db, ada, &format!("[[tool:change_setting {args}]]")).await;
    let text = reply(&db, ada, &r).await;
    assert!(
        text.contains("1 automations and reminders") && !text.contains("still go by"),
        "{text}"
    );
    let zone: String = sqlx::query_scalar("SELECT timezone FROM automations WHERE user_id = $1")
        .bind(ada.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(zone, "Europe/Paris");
}
