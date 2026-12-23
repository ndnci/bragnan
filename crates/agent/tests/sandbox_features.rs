#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The code sandbox's optional features (ADR-0045): the environment's values apply until an
//! instance administrator chooses, only they can, and a request is not offered the tools of a
//! feature that is off.

mod common;

use bragnan_agent::executor::execute;
use bragnan_agent::runs::RunJob;
use bragnan_agent::sandbox_features::{self as features, Features};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_sandbox::client::SandboxClient;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use common::{env, run_job, seed};

const ALL: Features = Features {
    internet: true,
    browser: true,
    app_builds: true,
    workshop: true,
};
const AUDITED: &str = "SELECT count(*) FROM audit_log WHERE action = 'admin.sandbox.features'";
const TOOL_STEPS: &str = "SELECT tool FROM run_steps WHERE run_id = $1 AND kind = 'tool' ORDER BY created_at";

#[tokio::test]
async fn administrators_choose_and_the_environment_applies_until_then() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let admin = seed(&db, tenant, "admin@example.test", true).await;
    let ada = seed(&db, tenant, "ada@example.test", false).await;

    // Until someone chooses, the environment's values apply.
    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(features::current(&mut tx, ALL).await.unwrap(), ALL);
    assert!(!features::chosen(&mut tx).await.unwrap());
    // Only an instance administrator can choose.
    let none = Features::default();
    let e = features::set(&mut tx, ada, none).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    drop(tx);

    let mut tx = db.scoped(admin).await.unwrap();
    // The browser needs internet access.
    let browser_only = Features {
        browser: true,
        ..Features::default()
    };
    let e = features::set(&mut tx, admin, browser_only).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Validation);
    let builds_only = Features {
        app_builds: true,
        ..Features::default()
    };
    features::set(&mut tx, admin, builds_only).await.unwrap();
    tx.commit().await.unwrap();

    // The choice applies to everyone, whatever the environment says, and is audited.
    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(features::current(&mut tx, ALL).await.unwrap(), builds_only);
    assert!(features::chosen(&mut tx).await.unwrap());
    tx.commit().await.unwrap();
    let pool = db.system();
    let audited: i64 = sqlx::query_scalar(AUDITED).fetch_one(pool).await.unwrap();
    assert_eq!(audited, 1);
}

/// The sites programs and the browser may reach: an administrator's list inside the sandbox's,
/// written the way the sandbox writes it; until then, everything the sandbox allows.
#[tokio::test]
async fn administrators_choose_the_sites_programs_may_reach() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let admin = seed(&db, tenant, "admin@example.test", true).await;
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let list = |v: &[&str]| Some(v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());

    assert_eq!(features::read_sites(&db, ada).await.unwrap(), None);
    let mut tx = db.scoped(ada).await.unwrap();
    let e = features::set_sites(&mut tx, ada, list(&["pypi.org"]))
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    drop(tx);

    let mut tx = db.scoped(admin).await.unwrap();
    let e = features::set_sites(&mut tx, admin, list(&["not a host"]))
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Validation);
    let too_many = vec!["a.example".to_owned(); 101];
    assert!(features::set_sites(&mut tx, admin, Some(too_many)).await.is_err());
    let saved = features::set_sites(
        &mut tx,
        admin,
        list(&[" PyPI.org ", "", "*.github.com", "nas.lan:8080"]),
    )
    .await
    .unwrap();
    assert_eq!(saved, list(&["pypi.org", "*.github.com", "nas.lan:8080"]));
    tx.commit().await.unwrap();
    assert_eq!(features::read_sites(&db, ada).await.unwrap(), saved);

    // Back to everything the sandbox allows.
    let mut tx = db.scoped(admin).await.unwrap();
    features::set_sites(&mut tx, admin, None).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(features::read_sites(&db, ada).await.unwrap(), None);
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.sandbox.sites'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(audited, 2);
}

#[tokio::test]
async fn a_request_is_not_offered_the_tools_of_a_feature_that_is_off() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let admin = seed(&db, tenant, "admin@example.test", true).await;
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    // The environment turns internet access on. Nothing listens at this address: no program runs.
    let token = bragnan_core::redact::Secret::new("x".repeat(32));
    let client = SandboxClient::new("http://127.0.0.1:9", token).unwrap();
    let tools = Registry::builtin().with_sandbox(Some(client.with_internet(true)));
    let ask = r#"Fetch it [[tool:run_code_online {"language":"python","code":"print(1)"}]]"#;

    // On: the tool is offered and called (it then waits for the person's approval).
    let job = run_job(&db, ada, ask).await;
    run(&db, &tools, &job).await;
    assert_eq!(
        tool_steps(&db, job.run_id).await,
        vec!["run_code_online".to_owned()]
    );

    // Turned off by an administrator: not offered, so never called.
    let mut tx = db.scoped(admin).await.unwrap();
    let none = Features::default();
    features::set(&mut tx, admin, none).await.unwrap();
    tx.commit().await.unwrap();
    let job = run_job(&db, ada, ask).await;
    run(&db, &tools, &job).await;
    assert!(tool_steps(&db, job.run_id).await.is_empty());
}

async fn run(db: &Db, tools: &Registry, job: &RunJob) {
    let models = bragnan_agent::memory::Embedders::new(
        env(),
        Mode::Test,
        std::env::temp_dir().join("bragnan-no-models"),
    );
    let cancel = CancellationToken::new();
    let done = execute(db, &env(), Mode::Test, tools, &models, job, &cancel).await;
    done.unwrap();
}

async fn tool_steps(db: &Db, run: Uuid) -> Vec<String> {
    let pool = db.system();
    sqlx::query_scalar(TOOL_STEPS)
        .bind(run)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// The Rust build image follows the switch (ADR-0045): the job that keeps it in step has the
/// controller remove it when apps in Rust are off and pull it again when they are on. Needs
/// Docker; uses a copy of the runtime image, so nothing is downloaded.
#[tokio::test]
async fn the_build_image_follows_the_switch() {
    use bragnan_sandbox::docker::Docker;
    use bragnan_sandbox::images::ImageState;

    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let admin = seed(&db, tenant, "admin@example.test", true).await;
    let docker = Docker::new("/var/run/docker.sock");
    let tag = Uuid::now_v7().simple().to_string();
    let image = format!("bragnan-test-build-switch:{tag}");
    bragnan_sandbox::testing::copy_of_runtime(&docker, "bragnan-test-build-switch", &tag).await;
    let (client, _) = bragnan_sandbox::testing::controller_on_demand(&image).await;

    // Without a sandbox there is nothing to do.
    features::reconcile_images(db.system(), ALL, None, false)
        .await
        .unwrap();

    // The environment turns apps in Rust on: the image stays.
    features::reconcile_images(db.system(), ALL, Some(&client), false)
        .await
        .unwrap();
    assert!(docker.image_exists(&image).await.unwrap());

    // An administrator turns them off: the image goes.
    let mut tx = db.scoped(admin).await.unwrap();
    features::set(&mut tx, admin, Features::default()).await.unwrap();
    tx.commit().await.unwrap();
    features::reconcile_images(db.system(), ALL, Some(&client), false)
        .await
        .unwrap();
    assert!(!docker.image_exists(&image).await.unwrap());
    let h = client.health().await.unwrap();
    assert_eq!(h.build_image.unwrap().state, ImageState::Absent);
    assert!(!h.builds);
}
