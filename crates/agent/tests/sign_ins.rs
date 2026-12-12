#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sign-ins an automation may use (ADR-0043): given on screen for one saved login on its own
//! site, they let that automation's runs find and fill that login without waiting for an
//! approval, and nothing else.

mod common;

use bragnan_agent::executor::execute;
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::sign_ins;
use bragnan_agent::tools::Registry;
use bragnan_automations::{self as automations, Action, CatchUp, Concurrency, Definition, Trigger};
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, Tx, sqlx};
use bragnan_vault::broker::{self, Grant};
use bragnan_vault::store::{self, NewSecret, SecretKind};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

const FIND: &str = r#"[[tool:find_credentials {"site":"forge.test","for":"browser"}]]"#;

async fn login(db: &Db, scope: Scope, name: &str, url: &str) -> Uuid {
    let ws: Uuid = sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1")
        .bind(scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    let new = NewSecret {
        workspace_id: ws,
        kind: SecretKind::Login,
        name: name.into(),
        metadata: json!({ "url": url }),
        tags: vec![],
        fields: Zeroizing::new(r#"{"username":"ada","password":"a-long-password"}"#.into()),
        expires_at: None,
        rotate_after: None,
    };
    let meta = store::create(&mut tx, &common::env(), scope, new)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    meta.id
}

async fn automation(db: &Db, scope: Scope, name: &str) -> Uuid {
    let d = Definition {
        name: name.into(),
        description: None,
        goal: None,
        workspace_id: None,
        trigger: Trigger::Manual,
        schedule_kind: None,
        schedule: None,
        timezone: None,
        starts_at: None,
        ends_at: None,
        run_at: None,
        event_kind: None,
        event_filter: None,
        action: Action::AgentRun,
        action_config: json!({ "prompt": FIND }),
        concurrency: Concurrency::Skip,
        catch_up: CatchUp::Latest,
        max_attempts: None,
        monthly_budget_micros: None,
    };
    let mut tx = db.scoped(scope).await.unwrap();
    let a = automations::create(&mut tx, &d, false, OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    a.id
}

/// Runs the automation once, as the worker would, and gives the agent run's id.
async fn run_automation(db: &Db, scope: Scope, automation_id: Uuid) -> Uuid {
    let mut tx = db.scoped(scope).await.unwrap();
    let now = OffsetDateTime::now_utc();
    let ar = automations::run_now(&mut tx, automation_id, "manual", now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let start = StartRun {
        text: FIND.into(),
        new_topic: true,
        automation: Some((automation_id, ar.id)),
        ..Default::default()
    };
    let (run, _) = runs::start(db, scope, start).await.unwrap();
    let job = RunJob {
        run_id: run.id,
        tenant_id: scope.tenant_id,
        user_id: scope.user_id,
    };
    let embedders = bragnan_agent::memory::Embedders::new(
        common::env(),
        Mode::Test,
        std::env::temp_dir().join("bragnan-no-models"),
    );
    let cancel = CancellationToken::new();
    let registry = Registry::builtin();
    let env = common::env();
    execute(db, &env, Mode::Test, &registry, &embedders, &job, &cancel)
        .await
        .unwrap();
    run.id
}

async fn find_status(db: &Db, run: Uuid) -> String {
    sqlx::query_scalar(
        "SELECT status::text FROM run_steps WHERE run_id = $1 AND tool = 'find_credentials'",
    )
    .bind(run)
    .fetch_one(db.system())
    .await
    .unwrap()
}

async fn approvals_of(db: &Db, run: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM approvals WHERE run_id = $1")
        .bind(run)
        .fetch_one(db.system())
        .await
        .unwrap()
}

async fn covered(tx: &mut Tx, run: Uuid, tool: &str, args: Value) -> bool {
    sign_ins::covers(tx, run, tool, &args).await.unwrap()
}

#[tokio::test]
async fn an_automation_signs_in_without_asking_only_where_it_was_allowed() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let other = common::seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    let forge = login(&db, me, "Forge", "https://forge.test/login").await;
    let bank = login(&db, me, "Bank", "https://bank.test/").await;
    let nightly = automation(&db, me, "Nightly invoices").await;
    let plain = automation(&db, me, "Without sign-in").await;

    // Only the login's own site can be given, by the automation's owner.
    let mut tx = db.scoped(me).await.unwrap();
    let refused = sign_ins::add(&mut tx, me, nightly, forge, "evil.test").await;
    assert!(refused.is_err());
    let given = sign_ins::add(&mut tx, me, nightly, forge, "https://forge.test/")
        .await
        .unwrap();
    assert_eq!(given.name, "Forge");
    assert_eq!(given.site, "forge.test");
    tx.commit().await.unwrap();
    let mut tx = db.scoped(other).await.unwrap();
    let refused = sign_ins::add(&mut tx, other, nightly, forge, "forge.test").await;
    assert!(refused.is_err());
    assert!(sign_ins::list(&mut tx, nightly).await.is_err());
    tx.rollback().await.unwrap();

    // The allowed automation finds the login without waiting; another one still asks.
    let run = run_automation(&db, me, nightly).await;
    assert_eq!(find_status(&db, run).await, "succeeded");
    assert_eq!(approvals_of(&db, run).await, 0);
    let waiting = run_automation(&db, me, plain).await;
    assert_ne!(find_status(&db, waiting).await, "succeeded");
    assert_eq!(approvals_of(&db, waiting).await, 1);

    // Filling covers the allowed login on its site, not another login, not another run.
    let mut tx = db.scoped(me).await.unwrap();
    let g = |secret_id, run_id| Grant {
        secret_id,
        run_id,
        tool: "browser_act",
        site: "forge.test",
        ttl: broker::DEFAULT_TTL,
    };
    let ok = broker::issue(&mut tx, me, g(forge, run)).await.unwrap();
    let wrong = broker::issue(&mut tx, me, g(bank, run)).await.unwrap();
    let elsewhere = broker::issue(&mut tx, me, g(forge, waiting)).await.unwrap();
    let fill = |handle: &str| {
        json!({ "action": "type", "secret": { "handle": handle, "field": "password" } })
    };
    let act = "browser_act";
    assert!(covered(&mut tx, run, act, fill(&ok)).await);
    assert!(!covered(&mut tx, run, act, fill(&wrong)).await);
    assert!(!covered(&mut tx, waiting, act, fill(&elsewhere)).await);
    let click = json!({ "action": "click", "role": "button", "name": "Pay" });
    assert!(!covered(&mut tx, run, act, click).await);
    let api = json!({ "site": "forge.test" });
    assert!(!covered(&mut tx, run, "find_credentials", api).await);

    // Taken back, it asks again.
    sign_ins::remove(&mut tx, me, nightly, given.id).await.unwrap();
    assert!(sign_ins::list(&mut tx, nightly).await.unwrap().is_empty());
    assert!(!covered(&mut tx, run, act, fill(&ok)).await);
    tx.commit().await.unwrap();
}
