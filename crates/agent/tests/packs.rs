#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Packs through the assistant (ADR-0211), against a real database: the person agrees to what is in one, it is added as
//! they agreed, and one that came in a file is never told to the assistant.

mod common;

use bragnan_agent::packs::{self, Choice, Pack, Source, Which};
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use common::{env, seed};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn ctx(db: &Db, me: Scope) -> ToolCtx {
    let input = StartRun {
        text: "I have just become self-employed".into(),
        ..Default::default()
    };
    let run = runs::start(db, me, input).await.unwrap().0.id;
    ToolCtx {
        db: db.clone(),
        scope: me,
        run_id: run,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run}:c"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env(),
        outside: false,
        plain: Default::default(),
    }
}

async fn call(ctx: &ToolCtx, tool: &str, args: Value) -> Result<String, String> {
    let tools = Registry::builtin();
    let out = tools.get(tool).unwrap().call(ctx.clone(), args).await;
    out.map(|o| o.content).map_err(|e| format!("{e:?}"))
}

async fn automations(db: &Db) -> Vec<(String, String)> {
    sqlx::query_as("SELECT name, status::text FROM automations ORDER BY name")
        .fetch_all(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn the_person_agrees_to_what_is_in_it() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let ctx = ctx(&db, ada).await;
    let listed = call(&ctx, "list_packs", json!({})).await.unwrap();
    assert!(
        listed.contains("freelancer") && listed.contains("automations/unanswered"),
        "{listed}"
    );

    let args = json!({ "pack": "freelancer", "items": ["automations/unanswered", "instructions/amounts"] });
    let tools = Registry::builtin();
    let add = tools.get("add_pack").unwrap();
    let shown = add.approval_shown(&ctx, &args).await.unwrap();
    let names: Vec<&str> = shown.iter().map(|s| s.name.as_str()).collect();
    // Only what was chosen, and that the automation does not begin.
    assert_eq!(names, ["pack", "pack_automations", "pack_instructions"]);
    assert!(shown[1].text.contains("Clients who have not answered"));
    assert!(shown[2].text.contains("always write amounts with their currency"));

    let said = call(&ctx, "add_pack", args.clone()).await.unwrap();
    assert!(said.contains("paused"), "{said}");
    assert_eq!(
        automations(&db).await,
        [("Clients who have not answered".to_owned(), "paused".to_owned())]
    );
    // Nothing is left to add of these, and an id that is not one says so.
    call(&ctx, "add_pack", args).await.unwrap_err();
    let unknown = call(&ctx, "add_pack", json!({ "pack": "garden" }))
        .await
        .unwrap_err();
    assert!(unknown.contains("list_packs"), "{unknown}");
}

#[tokio::test]
async fn one_from_a_file_is_not_told_to_the_assistant() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, ada.tenant_id, "bob@example.test", false).await;
    let file = json!({ "bragnan_pack": 1, "id": "garden", "name": "Garden",
                       "instructions": ["Give quantities of seeds in grams."] });
    let choice = Choice {
        items: Some(&["instructions/0".to_owned()]),
        start: false,
        by_agent: false,
    };
    let which = Which::File(Box::new(Pack::from_value(file).unwrap()));
    let added = packs::add(&db, ada, which, choice).await.unwrap();
    let id = added.id.unwrap();

    let ctx = ctx(&db, ada).await;
    assert!(
        !call(&ctx, "list_packs", json!({}))
            .await
            .unwrap()
            .contains("Garden")
    );
    call(&ctx, "add_pack", json!({ "pack": id })).await.unwrap_err();

    // Nobody else sees it, nor takes it away.
    let theirs = packs::list(&db, bob).await.unwrap();
    assert!(theirs.iter().all(|p| p.source == Source::Bragnan));
    let mut tx = db.scoped(bob).await.unwrap();
    packs::remove(&mut tx, bob, added.added_id.unwrap())
        .await
        .unwrap_err();
}
