#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Showing the way in the app (ADR-0059), end to end with the offline model.

use bragnan_agent::executor::execute;
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

/// Runs `show_in_app` with `steps`; returns the status of its step and the guide sent to the app.
async fn show(db: &Db, scope: Scope, shows_guides: bool, steps: Value) -> (String, Option<Value>) {
    let args = json!({ "steps": steps });
    let (run, _) = runs::start(
        db,
        scope,
        StartRun {
            text: format!("[[tool:show_in_app {args}]]"),
            shows_guides,
            ..StartRun::default()
        },
    )
    .await
    .unwrap();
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
    let status = sqlx::query_scalar("SELECT status::text FROM run_steps WHERE run_id = $1 AND kind = 'tool'")
        .bind(run.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let guide =
        sqlx::query_scalar("SELECT payload FROM run_events WHERE run_id = $1 AND type = 'guide.shown'")
            .bind(run.id)
            .fetch_optional(db.system())
            .await
            .unwrap();
    (status, guide)
}

#[tokio::test]
async fn the_agent_shows_known_places_only_to_those_who_can_see_them() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let models = json!([
        { "place": "menu.account", "text": "Open My Bragnan." },
        { "place": "section.models", "text": "Your models are here." }
    ]);

    let (status, guide) = show(&db, bob, true, models.clone()).await;
    assert_eq!(status, "succeeded");
    assert_eq!(guide.unwrap()["steps"], models);

    // A request from a chat or another client gets words, not a guide.
    let (status, guide) = show(&db, bob, false, models).await;
    assert_eq!((status.as_str(), guide), ("failed", None));

    // Places outside the list do not exist, whatever the model writes.
    let invented = json!([{ "place": "#password", "text": "Type your password here." }]);
    let (status, guide) = show(&db, bob, true, invented).await;
    assert_eq!((status.as_str(), guide), ("failed", None));

    // Administration is only shown to administrators.
    let updates = json!([{ "place": "section.updates", "text": "New versions." }]);
    let (status, guide) = show(&db, bob, true, updates.clone()).await;
    assert_eq!((status.as_str(), guide), ("failed", None));
    let (status, guide) = show(&db, ada, true, updates).await;
    assert_eq!(status, "succeeded");
    assert!(guide.is_some());
}
