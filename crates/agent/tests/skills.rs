#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Skills: the agent proposes one, it waits for the person's review, then the agent can read it.
//! Another person never sees it.

mod common;

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::skills::{self, Status};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError};
use bragnan_db::testing::fresh_db;
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[tokio::test]
async fn proposed_skills_wait_for_review_and_stay_private() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let other = common::seed(&db, tenant, "bob@example.test", false).await;
    let (run, _) = runs::start(
        &db,
        me,
        StartRun {
            text: "Remember how I do my weekly review".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let ctx = |scope| ToolCtx {
        db: db.clone(),
        scope,
        run_id: run.id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{}:c1", run.id),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: common::env(),
    };
    let registry = Registry::builtin();
    let save = registry.get("save_skill").expect("registered");
    let use_ = registry.get("use_skill").expect("registered");

    let out = save
        .call(
            ctx(me),
            json!({"name": "weekly-review", "description": "Friday review of the week",
                   "instructions": "1. List open tasks.\n2. Ask what to carry over.", "tools": ["list_tasks"]}),
        )
        .await
        .unwrap();
    assert!(out.content.contains("review"), "{}", out.content);

    // Not usable before the person approves it.
    let err = use_
        .call(ctx(me), json!({"name": "weekly-review"}))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::Invalid(_)));

    let mut tx = db.scoped(me).await.unwrap();
    let all = skills::list(&mut tx).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].status, Status::Review);
    assert_eq!(all[0].source, "agent");
    assert_eq!(all[0].origin["run_id"], run.id.to_string());
    skills::set_status(&mut tx, all[0].id, Status::Active)
        .await
        .unwrap();
    assert_eq!(skills::index(&mut tx).await.unwrap().len(), 1);
    tx.commit().await.unwrap();

    let out = use_
        .call(ctx(me), json!({"name": "weekly-review"}))
        .await
        .unwrap();
    assert!(out.content.contains("approved by the user"));
    assert!(out.content.contains("2. Ask what to carry over."));

    // Bob neither sees nor uses it.
    assert!(
        use_.call(ctx(other), json!({"name": "weekly-review"}))
            .await
            .is_err()
    );
    let mut tx = db.scoped(other).await.unwrap();
    assert!(skills::list(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();

    // Names are unique per person; secrets never go into a skill.
    let dup = save
        .call(
            ctx(me),
            json!({"name": "weekly-review", "description": "x", "instructions": "y"}),
        )
        .await
        .unwrap_err();
    assert!(matches!(dup, ToolError::Invalid(m) if m.contains("already exists")));
    let secret = save
        .call(
            ctx(me),
            json!({"name": "deploy", "description": "Deploy",
                   "instructions": "Use the token ghp_abcdefghijklmnopqrstuvwxyz0123456789AB"}),
        )
        .await
        .unwrap_err();
    assert!(matches!(secret, ToolError::Invalid(m) if m.contains("secret")));
}
