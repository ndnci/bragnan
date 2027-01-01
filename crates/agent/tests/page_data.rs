#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The data that the widgets of pages share, as the assistant makes and changes it (ADR-0285).

mod common;

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope};
use common::{env, seed};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn ctx(db: &Db, me: Scope) -> ToolCtx {
    let input = StartRun {
        text: "Make a page for the garden party".into(),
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

async fn ask(ctx: &ToolCtx, tool: &str, args: Value) -> Result<String, String> {
    let out = Registry::builtin()
        .get(tool)
        .unwrap()
        .call(ctx.clone(), args)
        .await;
    out.map(|o| o.content).map_err(|e| format!("{e:?}"))
}

#[tokio::test]
async fn it_makes_data_that_widgets_follow_and_changes_it_once_for_all() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = ctx(&db, seed(&db, tenant, "ada@example.test", true).await).await;
    let bob = ctx(&db, seed(&db, tenant, "bob@example.test", false).await).await;

    // What is computed comes after what it needs.
    let made = ask(
        &ada,
        "change_page_data",
        json!({ "set": [
            { "label": "Guests", "kind": "number", "value": 24, "min": 1, "max": 60 },
            { "label": "Price", "kind": "number", "value": 18, "unit": "EUR" },
            { "label": "Total", "kind": "number", "unit": "EUR", "formula": "guests * price" },
        ] }),
    )
    .await
    .unwrap();
    assert!(made.contains("guests") && made.contains("432"), "{made}");

    let page = json!({ "name": "Garden party", "add": [
        { "kind": "values", "values": ["guests", "total"] },
        { "kind": "note", "text": "Chairs for {{guests}}" },
    ] });
    ask(&ada, "change_page", page).await.unwrap();

    let now = json!({ "set": [{ "name": "guests", "value": 25 }] });
    let changed = ask(&ada, "change_page_data", now.clone()).await.unwrap();
    assert!(changed.contains("25"), "{changed}");
    let told = ask(&ada, "list_pages", json!({})).await.unwrap();
    assert!(told.contains("450"), "{told}");

    // What is wrong is said with what to do, and nothing of the rest is kept.
    let two = json!({ "set": [
        { "name": "price", "value": 20 },
        { "name": "guests", "value": 500 },
    ] });
    let refused = ask(&ada, "change_page_data", two).await.unwrap_err();
    assert!(refused.contains("value"), "{refused}");
    let told = ask(&ada, "list_pages", json!({})).await.unwrap();
    assert!(told.contains("450"), "{told}");

    // Nobody else's data, by any name.
    let refused = ask(&bob, "change_page_data", now).await.unwrap_err();
    assert!(refused.contains("there is no data"), "{refused}");
    assert!(ask(&bob, "change_page_data", json!({})).await.is_err());

    // What a formula needs stays until the formula says something else.
    let gone = json!({ "remove": ["price"] });
    assert!(ask(&ada, "change_page_data", gone.clone()).await.is_err());
    let typed = json!({ "set": [{ "name": "total", "formula": "", "value": 500 }] });
    ask(&ada, "change_page_data", typed).await.unwrap();
    let removed = ask(&ada, "change_page_data", gone).await.unwrap();
    assert!(removed.contains("Deleted: Price"), "{removed}");
}

/// What the assistant writes may come from a page it read: a person alone lets it reach other sites (ADR-0295).
#[tokio::test]
async fn a_site_or_code_it_writes_waits_for_a_person() {
    let db = fresh_db().await;
    let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let ada = ctx(&db, me).await;
    let widgets = async || -> Vec<(Uuid, Value)> {
        let mut tx = db.scoped(me).await.unwrap();
        sqlx::query_as("SELECT id, config FROM page_tiles ORDER BY kind")
            .fetch_all(&mut *tx)
            .await
            .unwrap()
    };

    let page = |site: Value| json!({ "name": "Work", "add": [site, { "kind": "html", "html": "<b>1</b>" }] });
    // It cannot say that somebody agreed.
    let sure = json!({ "kind": "site", "url": "https://status.example.org/", "outside": true });
    let _ = ask(&ada, "change_page", page(sure)).await;
    assert!(widgets().await.iter().all(|(_, c)| c.get("outside").is_none()));
    if widgets().await.is_empty() {
        let plain = json!({ "kind": "site", "url": "https://status.example.org/" });
        ask(&ada, "change_page", page(plain)).await.unwrap();
    }
    let made = widgets().await;
    assert_eq!(made.len(), 2);

    // Once somebody did, a new title changes nothing of it, and another address or other code does.
    let mut tx = db.scoped(me).await.unwrap();
    sqlx::query(r#"UPDATE page_tiles SET config = config || '{"outside": true}'"#)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let change = async |body: Value| {
        ask(&ada, "change_page", json!({ "page": "Work", "change": [body] }))
            .await
            .unwrap()
    };
    let agreed = async |id: Uuid| {
        let all = widgets().await;
        let (_, config) = all.into_iter().find(|w| w.0 == id).unwrap();
        config.get("outside") == Some(&json!(true))
    };
    for (id, config) in made {
        change(json!({ "id": id, "title": "Mine" })).await;
        assert!(agreed(id).await, "{config}");
        let other = if config.get("url").is_some() {
            json!({ "id": id, "url": "https://elsewhere.example.org/" })
        } else {
            json!({ "id": id, "html": "<img src='https://elsewhere.example.org/1.png'>" })
        };
        change(other).await;
        assert!(!agreed(id).await, "{config}");
    }
}
