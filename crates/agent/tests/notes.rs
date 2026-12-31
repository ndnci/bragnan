#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Linked notes and comments given to the assistant (ADR-0218): what a note names, what people wrote beside a file, and what it
//! writes there itself.

mod common;

use std::sync::Arc;

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope};
use bragnan_files::{self as files, Limits, Stores, Upload, comments};
use bragnan_storage::stage::stage_bytes;
use common::{env, seed};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn ctx(db: &Db, me: Scope) -> ToolCtx {
    let input = StartRun {
        text: "What did they say of the trip?".into(),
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

async fn file(db: &Db, stores: &Stores, who: Scope, name: &str, text: &str) -> Uuid {
    let staged = stage_bytes(&stores.staging_dir(), text.as_bytes()).await.unwrap();
    let up = Upload {
        name: name.into(),
        ..Default::default()
    };
    let limits = Limits {
        default_quota: None,
        scanning: false,
    };
    let f = files::store_upload(db, stores, who, &up, &staged, limits)
        .await
        .unwrap();
    staged.discard().await;
    f.id
}

#[tokio::test]
async fn it_follows_the_notes_reads_the_comments_and_writes_one() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let folder = std::env::temp_dir().join(format!("bragnan-notes-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&folder).unwrap();
    let stores: Arc<Stores> = Stores::new(env(), folder);
    let trip = file(&db, &stores, ada, "Trip.md", "See [[Budget]] and [[Hotel]]").await;
    let budget = file(&db, &stores, ada, "Budget.md", "300").await;
    let (hers, his) = (ctx(&db, ada).await, ctx(&db, bob).await);

    let linked = ask(&hers, "linked_files", json!({ "file_id": trip }))
        .await
        .unwrap();
    assert!(
        linked.contains(&budget.to_string()) && linked.contains("“Hotel”: no file has this name yet"),
        "{linked}"
    );
    let linked = ask(&hers, "linked_files", json!({ "file_id": budget }))
        .await
        .unwrap();
    assert!(linked.contains(&trip.to_string()), "{linked}");

    let new = json!({ "file_id": trip, "text": "Too far from the station.", "quote": "Hotel" });
    ask(&hers, "comment_file", new.clone()).await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let all = comments::list(&mut tx, trip).await.unwrap();
    drop(tx);
    assert_eq!((all.len(), all[0].by_assistant), (1, true));
    let read = ask(&hers, "read_comments", json!({ "file_id": trip }))
        .await
        .unwrap();
    assert!(
        read.contains("about: “Hotel”") && read.contains("through their assistant"),
        "{read}"
    );
    let settle = json!({ "file_id": trip, "comment_id": all[0].id, "settled": true });
    ask(&hers, "comment_file", settle).await.unwrap();
    let read = ask(&hers, "read_comments", json!({ "file_id": trip }))
        .await
        .unwrap();
    assert!(!read.contains("station"), "{read}");
    let read = ask(
        &hers,
        "read_comments",
        json!({ "file_id": trip, "settled": true }),
    )
    .await
    .unwrap();
    assert!(read.contains("station"), "{read}");

    // On another file, with nothing to say, or by somebody else: refused.
    let elsewhere = json!({ "file_id": budget, "comment_id": all[0].id, "text": "Yes" });
    assert!(ask(&hers, "comment_file", elsewhere).await.is_err());
    assert!(
        ask(&hers, "comment_file", json!({ "file_id": trip }))
            .await
            .is_err()
    );
    for tool in ["linked_files", "read_comments"] {
        assert!(ask(&his, tool, json!({ "file_id": trip })).await.is_err());
    }
    assert!(ask(&his, "comment_file", new).await.is_err());
}
