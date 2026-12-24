#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Apps written by the assistant (ADR-0032, ADR-0046): a JavaScript draft builds and runs its
//! tests without the code sandbox, and a Rust draft is refused where Rust apps are not built.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use bragnan_agent::app_build::{self, Builder};
use bragnan_apps::drafts;
use bragnan_apps::runtime::Runtime;
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use common::seed;

const MANIFEST: &str = include_str!("../../../examples/apps/shopping/manifest.json");
const README: &str = include_str!("../../../examples/apps/shopping/README.md");
const CHANGELOG: &str = include_str!("../../../examples/apps/shopping/CHANGELOG.md");
const SCRIPT: &str = include_str!("../../../examples/apps/shopping/app.js");
const MIGRATION: &str = include_str!("../../../examples/apps/shopping/migrations/0001_items.sql");
const LICENSE: &str = include_str!("../../../examples/apps/shopping/LICENSE");
const ICON: &str = include_str!("../../../examples/apps/shopping/icon.svg");

const TESTS: &str = r#"[
  { "name": "adds two items", "tool": "add_items",
    "args": { "items": [{ "name": "Oat milk", "quantity": "2 L" }, { "name": "Bread" }] },
    "expect": ["Oat milk", "2 L", "Bread"] },
  { "name": "an empty name is refused", "tool": "add_items",
    "args": { "items": [{ "name": " " }] }, "fails": true, "expect": ["needs a name"] },
  { "tool": "tick_items", "args": { "names": ["Cheese"] }, "expect": ["Cheese"] }
]"#;

fn files(tests: &str) -> BTreeMap<String, Option<String>> {
    [
        ("manifest.json", MANIFEST),
        ("README.md", README),
        ("CHANGELOG.md", CHANGELOG),
        ("app.js", SCRIPT),
        ("migrations/0001_items.sql", MIGRATION),
        ("LICENSE", LICENSE),
        ("icon.svg", ICON),
        ("tests.json", tests),
    ]
    .into_iter()
    .map(|(p, c)| (p.to_owned(), Some(c.to_owned())))
    .collect()
}

fn builder() -> Builder {
    Builder {
        sandbox: None,
        runtime: Arc::new(Runtime::new().unwrap()),
    }
}

#[tokio::test]
async fn a_javascript_draft_builds_and_runs_its_tests_without_the_sandbox() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let b = builder();
    let cancel = CancellationToken::new();

    let d = drafts::write(&db, ada, None, files(TESTS)).await.unwrap();
    let report = app_build::build(&db, ada, &b, d.id, &cancel).await.unwrap();
    assert_eq!(report.status, "passed", "{report:?}");
    let tests = report.tests.clone().unwrap_or_default();
    assert!(tests.contains("3 of 3 tests passed."), "{tests}");
    assert!(drafts::get(&db, ada, d.id).await.unwrap().built());

    // A test that does not hold fails the build, saying which and why.
    let wrong = TESTS.replace("\"Bread\"] }", "\"Rye bread\"] }");
    let mut change = files(&wrong);
    change.retain(|p, _| p == "tests.json");
    let d = drafts::write(&db, ada, Some(d.id), change).await.unwrap();
    let report = app_build::build(&db, ada, &b, d.id, &cancel).await.unwrap();
    assert_eq!(report.status, "failed");
    assert_eq!(report.stage, "tests");
    let tests = report.tests.unwrap_or_default();
    assert!(tests.contains("FAIL adds two items"), "{tests}");
    assert!(tests.contains("2 of 3 tests passed."), "{tests}");
    assert!(!drafts::get(&db, ada, d.id).await.unwrap().built());
}

#[tokio::test]
async fn a_rust_draft_is_refused_where_rust_apps_are_not_built() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let manifest = MANIFEST.replace("  \"script\": \"app.js\",\n", "");
    let mut change = files(TESTS);
    change.remove("app.js");
    change.remove("tests.json");
    change.insert("manifest.json".into(), Some(manifest));
    change.insert("src/lib.rs".into(), Some("// tools\n".into()));
    let d = drafts::write(&db, ada, None, change).await.unwrap();

    let e = app_build::build(&db, ada, &builder(), d.id, &CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Unavailable);
    assert!(e.message.contains("JavaScript"), "{}", e.message);
}

#[tokio::test]
async fn a_python_draft_is_refused_while_python_apps_are_off() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let manifest = MANIFEST.replace("\"script\": \"app.js\"", "\"script\": \"app.py\"");
    let mut change = files(TESTS);
    change.remove("app.js");
    change.insert("manifest.json".into(), Some(manifest));
    change.insert("app.py".into(), Some("import bragnan\n".into()));
    let d = drafts::write(&db, ada, None, change).await.unwrap();

    let e = app_build::build(&db, ada, &builder(), d.id, &CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Unavailable);
    assert!(
        e.message.contains("Python apps are not turned on"),
        "{}",
        e.message
    );
}
