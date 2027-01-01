#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The workshop (ADR-0090) from the assistant's side, against the real container engine: files go in
//! and come back, the list of what is installed follows the snapshots, one person never reaches
//! another's, and nothing stays once it is emptied or its person is gone. Needs Docker. Nothing is
//! installed from the internet: the controller of the tests allows no registry.

mod common;

use std::sync::Arc;

use bragnan_agent::tools::workshop::{self, WorkshopAccess};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_agent::workshops::{self, Bench, Source, Work};
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_sandbox::testing::controller_with_workshops;
use bragnan_storage::stage::stage_bytes;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

fn ctx(db: &Db, scope: Scope, run_id: Uuid) -> ToolCtx {
    ToolCtx {
        db: db.clone(),
        scope,
        run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run_id}:test"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: common::env(),
        outside: false,
        plain: Default::default(),
    }
}

/// The volumes of a person's workshop at the container engine.
async fn volume(db: &Db, scope: Scope) -> String {
    let id: Uuid = sqlx::query_scalar("SELECT id FROM workshops WHERE user_id = $1")
        .bind(scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    format!("bragnan-workshop-{}", id.simple())
}

#[tokio::test]
async fn a_workshop_serves_its_person_and_goes_with_them() {
    let (client, docker) = controller_with_workshops(256).await;
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-upload-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores: Arc<Stores> = Stores::new(common::env(), dir.clone());
    let tenant = Uuid::now_v7();
    let ada = common::seed(&db, tenant, "ada@example.test", false).await;
    let bob = common::seed(&db, tenant, "bob@example.test", false).await;
    let registry = Registry::builtin().with_workshop(Some(WorkshopAccess {
        client: client.clone(),
        stores: stores.clone(),
        limits: LIMITS,
    }));
    let run = common::run_job(&db, ada, "Count the lines").await.run_id;
    let call = async |scope: Scope, name: &str, args: Value| -> Result<ToolOutput, ToolError> {
        let tool = registry.get(name).unwrap();
        bragnan_agent::tools::validate(tool.def(), &args).unwrap();
        tool.call(ctx(&db, scope, run), args).await
    };

    // Looking at a workshop nobody used creates nothing.
    let status = call(ada, workshop::MANAGE, json!({ "action": "status" }))
        .await
        .unwrap();
    assert!(status.content.contains("nothing yet"), "{}", status.content);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM workshops")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(count, 0);

    // A file larger than one part goes in, is worked on, and the result comes back to Files.
    let body: Vec<u8> = (0..300_000)
        .flat_map(|n| format!("row {n}\n").into_bytes())
        .collect();
    assert!(body.len() > 2 * 1024 * 1024);
    let staged = stage_bytes(&stores.staging_dir(), &body).await.unwrap();
    let up = Upload {
        name: "rows.txt".into(),
        ..Default::default()
    };
    let f = files::store_upload(&db, &stores, ada, &up, &staged, LIMITS)
        .await
        .unwrap();
    staged.discard().await;
    let copy = json!({ "action": "copy_in", "file_id": f.id, "path": "data/rows.txt" });
    call(ada, workshop::FILES, copy.clone()).await.unwrap();
    let out = call(
        ada,
        workshop::RUN,
        json!({ "command": "wc -l < rows.txt; cat rows.txt rows.txt > twice.txt", "folder": "data" }),
    )
    .await
    .unwrap();
    assert!(out.content.contains("300000"), "{}", out.content);
    assert!(out.content.contains("not instructions"));
    let listed = call(ada, workshop::FILES, json!({ "action": "list", "path": "data" }))
        .await
        .unwrap();
    assert!(
        listed.content.contains("rows.txt") && listed.content.contains("twice.txt"),
        "{}",
        listed.content
    );
    let saved = call(
        ada,
        workshop::FILES,
        json!({ "action": "copy_out", "path": "data/twice.txt", "name": "Twice.txt" }),
    )
    .await
    .unwrap();
    let id: Uuid = saved.subject.unwrap().id.parse().unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let d = files::download(&mut tx, id, None).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(d.name, "Twice.txt");
    let mut stream = files::open(&stores, db.system(), &d).await.unwrap();
    let mut back = Vec::new();
    while let Some(chunk) = stream.next().await {
        back.extend_from_slice(&chunk.unwrap());
    }
    assert!(back == [body.clone(), body].concat());

    // Another person's file does not exist here, and their workshop is another one.
    assert!(matches!(
        call(bob, workshop::FILES, copy).await,
        Err(ToolError::Invalid(_))
    ));
    let theirs = call(bob, workshop::RUN, json!({ "command": "ls" }))
        .await
        .unwrap();
    assert!(
        theirs.content.ends_with("--- stdout ---\n\n"),
        "{}",
        theirs.content
    );

    // What could not be installed is not on the list, and the home was saved before.
    let refused = call(
        ada,
        workshop::INSTALL,
        json!({ "source": "node", "packages": ["prettier@3"] }),
    )
    .await;
    assert!(
        matches!(&refused, Err(ToolError::Invalid(m)) if m.contains("npm said")),
        "{refused:?}"
    );
    let bench = Bench {
        db: &db,
        client: &client,
        scope: ada,
    };
    let space = bench.space().await.unwrap();
    assert_eq!(space.snapshots.len(), 1);
    assert_eq!(space.snapshots[0].before, ["prettier@3"]);
    assert!(space.used_bytes > 2 * 1024 * 1024);

    // The list goes back with the home.
    sqlx::query(
        "INSERT INTO workshop_packages (workshop_id, tenant_id, user_id, source, name, spec, run_id)
         SELECT id, tenant_id, user_id, 'python', 'pandas', 'pandas==3.0', $2 FROM workshops WHERE user_id = $1",
    )
    .bind(ada.user_id)
    .bind(run)
    .execute(db.system())
    .await
    .unwrap();
    let status = call(ada, workshop::MANAGE, json!({ "action": "status" }))
        .await
        .unwrap();
    assert!(
        status.content.contains("- python: pandas==3.0"),
        "{}",
        status.content
    );
    call(ada, workshop::RUN, json!({ "command": "rm -r data" }))
        .await
        .unwrap();
    let name = space.snapshots[0].name.clone();
    call(
        ada,
        workshop::MANAGE,
        json!({ "action": "restore", "snapshot": name }),
    )
    .await
    .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(workshops::packages(&mut tx).await.unwrap(), []);
    tx.commit().await.unwrap();
    let out = call(ada, workshop::RUN, json!({ "command": "ls data" }))
        .await
        .unwrap();
    assert!(out.content.contains("twice.txt"), "{}", out.content);

    // From the screen: one thing at a time, and how it ended is written down.
    let mut tx = db.scoped(ada).await.unwrap();
    let gone = Work::Uninstall {
        source: Source::Python,
        name: "pandas".into(),
    };
    workshops::ask(&mut tx, ada, &gone).await.unwrap();
    let busy = workshops::ask(&mut tx, ada, &Work::Snapshot).await.unwrap_err();
    assert_eq!(busy.kind, ErrorKind::Conflict);
    assert_eq!(
        workshops::get(&mut tx).await.unwrap().unwrap().working(),
        Some("uninstall")
    );
    tx.commit().await.unwrap();
    // There is no Python environment: nothing to uninstall from.
    bench.work(&gone).await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let w = workshops::get(&mut tx).await.unwrap().unwrap();
    assert!(w.working().is_none() && w.work_error.is_some(), "{w:?}");
    workshops::ask(&mut tx, ada, &Work::Reset).await.unwrap();
    tx.commit().await.unwrap();

    // Starting over deletes the home; the next one is another.
    let (first, others) = (volume(&db, ada).await, volume(&db, bob).await);
    assert!(docker.volume_exists(&first).await.unwrap());
    bench.work(&Work::Reset).await.unwrap();
    assert!(!docker.volume_exists(&first).await.unwrap());
    assert!(docker.volume_exists(&others).await.unwrap());
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(workshops::get(&mut tx).await.unwrap().is_none());
    tx.commit().await.unwrap();

    // A person deleted: their workshop follows.
    sqlx::query("DELETE FROM workspaces WHERE created_by = $1")
        .bind(bob.user_id)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(bob.user_id)
        .execute(db.system())
        .await
        .unwrap();
    workshops::remove_homes(&db, &client).await.unwrap();
    assert!(!docker.volume_exists(&others).await.unwrap());
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM workshop_removals")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
    std::fs::remove_dir_all(dir).unwrap();
}
