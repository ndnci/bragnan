#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Files for the browser (ADR-0052) without a browser: `find_files` lists only what the person can
//! read, and an upload refuses another person's file, a trashed one and one over 10 MB before
//! anything reaches the browser.

mod common;

use std::sync::Arc;

use bragnan_agent::tools::browser::{self, BrowserAccess, MAX_UPLOAD};
use bragnan_agent::tools::files::FIND_FILES;
use bragnan_agent::tools::{Effect, Registry, Risk, ToolCtx, ToolError};
use bragnan_core::redact::Secret;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_sandbox::client::SandboxClient;
use bragnan_storage::stage::stage_bytes;
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

async fn upload(db: &Db, stores: &Stores, scope: Scope, name: &str, bytes: &[u8]) -> files::File {
    let staged = stage_bytes(&stores.staging_dir(), bytes).await.unwrap();
    let up = Upload {
        name: name.into(),
        ..Default::default()
    };
    let f = files::store_upload(db, stores, scope, &up, &staged, LIMITS)
        .await
        .unwrap();
    staged.discard().await;
    f
}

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

#[tokio::test]
async fn files_are_found_by_name_and_uploads_take_only_the_persons_own() {
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-upload-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores: Arc<Stores> = Stores::new(common::env(), dir);
    let tenant = Uuid::now_v7();
    let ada = common::seed(&db, tenant, "ada@example.test", false).await;
    let bob = common::seed(&db, tenant, "bob@example.test", false).await;
    let cv = upload(&db, &stores, ada, "CV Ada Lovelace.pdf", b"%PDF-1.4 ada").await;
    let old = upload(&db, &stores, ada, "CV 2019.pdf", b"%PDF-1.4 old").await;
    let big = upload(&db, &stores, ada, "Scan.pdf", &vec![0u8; MAX_UPLOAD as usize + 1]).await;
    let theirs = upload(&db, &stores, bob, "CV Bob.pdf", b"%PDF-1.4 bob").await;
    let mut tx = db.scoped(ada).await.unwrap();
    files::trash(&mut tx, old.id).await.unwrap();
    tx.commit().await.unwrap();

    // No controller is needed: every refusal comes before the browser.
    let client = SandboxClient::new("http://127.0.0.1:9", Secret::new("token".to_owned()))
        .unwrap()
        .with_browser(true);
    let access = BrowserAccess {
        client,
        stores: stores.clone(),
        limits: LIMITS,
    };
    let registry = Registry::builtin().with_browser(Some(access));
    let find = registry.get(FIND_FILES).unwrap().clone();
    assert_eq!((find.def().effect, find.def().risk), (Effect::Read, Risk::Low));
    let run = common::run_job(&db, ada, "Apply with my CV").await.run_id;

    // Ada finds her live CV, with its id; neither the trashed one nor Bob's.
    let found = find
        .call(ctx(&db, ada, run), json!({ "query": "cv" }))
        .await
        .unwrap();
    assert!(found.content.contains("CV Ada Lovelace.pdf"), "{}", found.content);
    assert!(found.content.contains(&cv.id.to_string()), "{}", found.content);
    assert!(
        !found.content.contains("CV 2019") && !found.content.contains("Bob"),
        "{}",
        found.content
    );
    let none = find
        .call(ctx(&db, ada, run), json!({ "query": "passport" }))
        .await
        .unwrap();
    assert!(none.content.contains("No file"), "{}", none.content);

    // Uploads ask every time, whatever the rules for browser_act.
    let act = registry.get(browser::ACT).unwrap().clone();
    let upload_args = |id: Uuid| json!({ "action": "upload", "file_id": id.to_string() });
    assert_eq!(
        bragnan_agent::tools::for_call(act.as_ref(), &upload_args(cv.id)).risk,
        Risk::Critical
    );
    // Another person's file does not exist here; trashed and oversized files are refused.
    for (id, expected) in [
        (theirs.id, "No file with this id"),
        (old.id, "No file with this id"),
        (Uuid::now_v7(), "No file with this id"),
        (big.id, "at most 10 MB"),
    ] {
        match act.call(ctx(&db, ada, run), upload_args(id)).await {
            Err(ToolError::Invalid(m)) => assert!(m.contains(expected), "{m}"),
            other => panic!("refused: {other:?}"),
        }
    }
    // The approval names the file, even before a page is open.
    let note = act
        .approval_note(&ctx(&db, ada, run), &upload_args(cv.id))
        .await
        .unwrap();
    assert!(note.starts_with("File “CV Ada Lovelace.pdf” (12 B)"), "{note}");
    let note = act
        .approval_note(&ctx(&db, ada, run), &upload_args(theirs.id))
        .await
        .unwrap();
    assert!(note.starts_with("A file that is not in Files"), "{note}");
}
