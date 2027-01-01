#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The assistant knows Bragnan (ADR-0111): it says where each feature stands for the person, gives the way
//! to a screen, and changes a setting of the instance once an administrator agreed, never otherwise.

mod common;

use std::sync::Arc;

use bragnan_agent::approvals::{self, Approval, Remember};
use bragnan_agent::executor::execute;
use bragnan_agent::feature_requests::Setup;
use bragnan_agent::runs::RunJob;
use bragnan_agent::tools::about::ABOUT;
use bragnan_agent::tools::instance_settings::CHANGE;
use bragnan_agent::tools::propose::PROPOSE;
use bragnan_agent::tools::settings::FIND_SETTINGS;
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_settings::Environment;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use common::{env, run_job, seed};

/// What whoever runs the server set: only what Bragnan needs to start, and one setting.
fn environment() -> Environment {
    Environment::new(|k| match k {
        "BRAGNAN_PUBLIC_URL" => Some("https://bragnan.example".into()),
        "DATABASE_URL" => Some("postgres://x:y@localhost/z".into()),
        "BRAGNAN_TRASH_DAYS" => Some("7".into()),
        _ => None,
    })
}

fn registry() -> Registry {
    Registry::builtin()
        .with_instance_settings(environment())
        .with_feature_requests()
        .with_setup(Setup {
            chat_apps: vec!["Telegram"],
            ..Setup::default()
        })
}

async fn people(db: &Db) -> (Scope, Scope) {
    let tenant = Uuid::now_v7();
    (
        seed(db, tenant, "admin@example.test", true).await,
        seed(db, tenant, "ada@example.test", false).await,
    )
}

/// What a tool that only reads answers to the model.
async fn said(db: &Db, who: Scope, tool: &str, args: Value) -> String {
    let job = run_job(db, who, "Hello").await;
    let ctx = ToolCtx {
        db: db.clone(),
        scope: who,
        run_id: job.run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: String::new(),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env(),
        outside: false,
        plain: Default::default(),
    };
    let tools = registry();
    let tool = Arc::clone(tools.get(tool).unwrap());
    tool.call(ctx, args).await.unwrap().content
}

async fn run(db: &Db, job: &RunJob) {
    let models = bragnan_agent::memory::Embedders::new(
        env(),
        Mode::Test,
        std::env::temp_dir().join("bragnan-no-models"),
    );
    let cancel = CancellationToken::new();
    execute(db, &env(), Mode::Test, &registry(), &models, job, &cancel)
        .await
        .unwrap();
}

async fn pending(db: &Db, who: Scope) -> Option<Approval> {
    let mut tx = db.scoped(who).await.unwrap();
    approvals::list_pending(&mut tx).await.unwrap().pop()
}

async fn saved(db: &Db, unit: &str, field: &str) -> Option<String> {
    let stored = bragnan_settings::load(db.system(), &env()).await.unwrap();
    stored.value(unit, field).map(str::to_owned)
}

fn change(id: &str, values: Value) -> String {
    format!("[[tool:{CHANGE} {}]]", json!({ "id": id, "values": values }))
}

/// A list of everything, with what was looked for at its end, made a model search again and again until its
/// request was stopped.
#[tokio::test]
async fn a_search_for_a_setting_gives_the_best_first_and_says_when_there_is_none() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;

    // The best first, and nothing that barely fits beside it.
    let found = said(
        &db,
        admin,
        FIND_SETTINGS,
        json!({ "query": "maximum upload size" }),
    )
    .await;
    let largest = found.find("- max_upload").unwrap();
    assert_eq!(found.find("\n- ").map(|at| at + 1), Some(largest), "{found}");
    // What Bragnan has no setting for is said once and for all, instead of a list of everything.
    let found = said(&db, admin, FIND_SETTINGS, json!({ "query": "open registration" })).await;
    assert!(found.contains("There is no open registration"), "{found}");
    let found = said(&db, admin, FIND_SETTINGS, json!({ "query": "giraffe" })).await;
    assert!(
        found.contains("No setting has these words")
            && found.contains("Two searches are enough")
            && found.contains("never that Bragnan has none")
            && found.contains("max_upload"),
        "{found}"
    );
    assert!(found.len() < 3_500, "{}", found.len());
    // A site refuses the server: what gives it another address is found by the problem, with what to do about it.
    for query in ["IP address", "website blocked"] {
        let found = said(&db, ada, FIND_SETTINGS, json!({ "query": query })).await;
        assert!(found.contains("(/account/ways-out)"), "{query}: {found}");
        let found = said(&db, ada, ABOUT, json!({ "query": query })).await;
        assert!(found.contains("(/account/ways-out)"), "{query}: {found}");
    }
}

#[tokio::test]
async fn it_says_where_each_feature_stands_for_the_person() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;

    let all = said(&db, ada, ABOUT, json!({})).await;
    assert!(all.contains("- Files: ready. [Files](/files)."), "{all}");
    assert!(
        all.contains("- Calendar: the person has connected nothing yet"),
        "{all}"
    );
    assert!(all.contains("Telegram available here"), "{all}");
    // Someone else's administration is not their way.
    let search = said(&db, ada, ABOUT, json!({ "query": "web search" })).await;
    assert!(
        search.contains("request_feature `search`") && !search.contains("/admin"),
        "{search}"
    );
    let search = said(&db, admin, ABOUT, json!({ "query": "web search" })).await;
    assert!(search.contains("(/admin/services)"), "{search}");

    // The settings of the instance: their values, for those who may change them.
    let found = said(&db, ada, FIND_SETTINGS, json!({ "query": "largest file" })).await;
    // Everyone knows it exists and how to ask for it (ADR-0140), not what it is now.
    assert!(
        found.contains("max_upload: Largest file") && found.contains(PROPOSE),
        "{found}"
    );
    assert!(!found.contains("512") && !found.contains(CHANGE), "{found}");
    let found = said(&db, admin, FIND_SETTINGS, json!({ "query": "largest file" })).await;
    assert!(
        found.contains("max_upload: Largest file") && found.contains("value is 512"),
        "{found}"
    );
    assert!(
        found.contains(CHANGE) && found.contains("(/admin/retention)"),
        "{found}"
    );
    let found = said(&db, admin, FIND_SETTINGS, json!({ "query": "cloudflare proxy" })).await;
    assert!(
        found.contains("trusted_proxies") && found.contains("on its screen only"),
        "{found}"
    );
    let found = said(&db, admin, FIND_SETTINGS, json!({ "query": "trash" })).await;
    assert!(
        found.contains("value is 7") && found.contains("whoever runs the server"),
        "{found}"
    );
}

#[tokio::test]
async fn an_administrator_agrees_to_each_change_of_the_instance() {
    let db = fresh_db().await;
    let (admin, _) = people(&db).await;
    // Free everywhere: it still asks, only the person answers for everyone.
    sqlx::query("UPDATE instance_settings SET autonomy_admins = 'free', autonomy_others = 'free'")
        .execute(db.system())
        .await
        .unwrap();

    let job = run_job(&db, admin, &change("max_upload", json!({ "value": 1024 }))).await;
    run(&db, &job).await;
    let asked = pending(&db, admin).await.unwrap();
    assert_eq!(asked.tool, CHANGE);
    assert!(
        asked.summary.contains("Largest file: 512 → 1024"),
        "{}",
        asked.summary
    );
    assert_eq!(saved(&db, "max_upload", "value").await, None);
    approvals::decide(&db, admin, asked.id, true, Remember::Once, None)
        .await
        .unwrap();
    run(&db, &job).await;
    assert_eq!(saved(&db, "max_upload", "value").await.as_deref(), Some("1024"));
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'instance.settings.set'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(audited, 1);

    // One field of several: the others stay as they are.
    for (values, turns, actions) in [
        (json!({ "turns": 20 }), Some("20"), None),
        (json!({ "actions": 60 }), Some("20"), Some("60")),
        (json!({ "turns": null }), None, Some("60")),
    ] {
        let job = run_job(&db, admin, &change("request_limits", values)).await;
        run(&db, &job).await;
        let asked = pending(&db, admin).await.unwrap();
        approvals::decide(&db, admin, asked.id, true, Remember::Once, None)
            .await
            .unwrap();
        run(&db, &job).await;
        assert_eq!(saved(&db, "request_limits", "turns").await.as_deref(), turns);
        assert_eq!(saved(&db, "request_limits", "actions").await.as_deref(), actions);
    }
}

#[tokio::test]
async fn what_cannot_be_changed_is_never_put_to_anyone() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;
    for (who, id, values) in [
        // Not theirs to change.
        (ada, "max_upload", json!({ "value": 1024 })),
        // A password or a key is asked on the screen.
        (admin, "trusted_proxies", json!({ "networks": "0.0.0.0/0" })),
        (admin, "web_search", json!({ "service": "brave", "api_key": "k" })),
        // Set by whoever runs the server, out of range, unknown, or already so.
        (admin, "trash", json!({ "value": 30 })),
        (admin, "max_upload", json!({ "value": 0 })),
        (admin, "max_upload", json!({ "size": 10 })),
        (admin, "nothing", json!({ "value": 1 })),
        (admin, "max_upload", json!({ "value": 512 })),
    ] {
        let job = run_job(&db, who, &change(id, values.clone())).await;
        run(&db, &job).await;
        assert!(pending(&db, who).await.is_none(), "{id} {values}");
        let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM instance_options")
            .fetch_one(db.system())
            .await
            .unwrap();
        assert_eq!(kept, 0, "{id} {values}");
    }
}
