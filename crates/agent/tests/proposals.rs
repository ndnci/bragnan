#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Settings the assistant proposes (ADR-0140): it keeps a proposal and changes nothing, never one with a key
//! nor about who signs in; it goes to those whose role covers it, and only they answer.

mod common;

use bragnan_agent::executor::execute;
use bragnan_agent::proposals::{self, Proposal, Thing};
use bragnan_agent::runs::RunJob;
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use common::{env, run_job, seed};

async fn propose(db: &Db, scope: Scope, args: Value) -> RunJob {
    let job = run_job(db, scope, &format!("[[tool:propose_setting {args}]]")).await;
    let tools = Registry::builtin().with_instance_settings(bragnan_settings::Environment::new(|k| {
        // What a server starts with.
        let value = match k {
            "BRAGNAN_MODE" => "test",
            "BRAGNAN_PUBLIC_URL" => "http://localhost:3000",
            "DATABASE_URL" => "postgres://unused",
            _ => return None,
        };
        Some(value.to_owned())
    }));
    let models = bragnan_agent::memory::Embedders::new(
        env(),
        Mode::Test,
        std::env::temp_dir().join("bragnan-no-models"),
    );
    execute(
        db,
        &env(),
        Mode::Test,
        &tools,
        &models,
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    job
}

/// How the call ended, and the proposal it made.
async fn made(db: &Db, scope: Scope, job: &RunJob) -> (String, Option<Proposal>) {
    let (status, subject): (String, Option<Value>) = sqlx::query_as(
        "SELECT status::text, tool_result -> 'subject' FROM run_steps WHERE run_id = $1 AND kind = 'tool'",
    )
    .bind(job.run_id)
    .fetch_one(db.system())
    .await
    .unwrap();
    let id = subject.and_then(|s| Uuid::parse_str(s["id"].as_str()?).ok());
    let mut tx = db.scoped(scope).await.unwrap();
    let kept = match id {
        Some(id) => proposals::get(&mut tx, id).await.unwrap(),
        None => None,
    };
    (status, kept)
}

fn upload(megabytes: u32) -> Value {
    json!({ "id": "max_upload", "values": { "value": megabytes }, "reason": "To send the film" })
}

async fn told(db: &Db, scope: Scope, kind: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = $2")
        .bind(scope.user_id)
        .bind(kind)
        .fetch_one(db.system())
        .await
        .unwrap()
}

/// Those of a kind still to read.
async fn unread(db: &Db, scope: Scope, kind: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = $2 AND read_at IS NULL",
    )
    .bind(scope.user_id)
    .bind(kind)
    .fetch_one(db.system())
    .await
    .unwrap()
}

#[tokio::test]
async fn once_one_decides_nobody_else_is_asked() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let admin = seed(&db, tenant, "admin@example.test", true).await;
    let other = seed(&db, tenant, "other@example.test", true).await;
    let ada = seed(&db, tenant, "ada@example.test", false).await;

    let job = propose(&db, ada, upload(1024)).await;
    let p = made(&db, ada, &job).await.1.unwrap();
    proposals::ask(&db, ada, &p).await.unwrap();
    for asked in [admin, other] {
        assert_eq!(unread(&db, asked, "instance.setting_request").await, 1);
    }
    let mut tx = db.scoped(admin).await.unwrap();
    let p = proposals::get(&mut tx, p.id).await.unwrap().unwrap();
    tx.commit().await.unwrap();
    proposals::decide(&db, admin, &p, false).await.unwrap();
    for asked in [admin, other] {
        assert_eq!(unread(&db, asked, "instance.setting_request").await, 0);
    }
    assert_eq!(unread(&db, ada, "instance.setting_settled").await, 1);
}

#[tokio::test]
async fn a_proposal_changes_nothing_and_goes_to_those_who_may_decide() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let admin = seed(&db, tenant, "admin@example.test", true).await;
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;

    let job = propose(&db, ada, upload(1024)).await;
    let (status, p) = made(&db, ada, &job).await;
    let p = p.unwrap();
    assert_eq!((status.as_str(), p.status.as_str()), ("succeeded", "open"));
    assert_eq!(
        (p.note.as_str(), p.wanted["value"].as_str()),
        ("To send the film", "1024")
    );
    assert_eq!(p.run_id, Some(job.run_id));
    let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM instance_options")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(saved, 0);

    // Until she sends it, it is hers alone.
    for other in [admin, bob] {
        let mut tx = db.scoped(other).await.unwrap();
        assert!(proposals::get(&mut tx, p.id).await.unwrap().is_none());
    }
    // She cannot accept what her role does not cover: the database refuses.
    assert!(proposals::decide(&db, ada, &p, true).await.is_err());

    // Other values are another proposal: what was on screen is no longer there to accept.
    let job = propose(&db, ada, upload(2048)).await;
    let newer = made(&db, ada, &job).await.1.unwrap();
    assert_ne!(newer.id, p.id);
    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(
        proposals::get(&mut tx, p.id).await.unwrap().unwrap().status,
        "replaced"
    );
    tx.commit().await.unwrap();
    assert!(proposals::ask(&db, ada, &p).await.is_err());

    proposals::ask(&db, ada, &newer).await.unwrap();
    assert_eq!(told(&db, admin, "instance.setting_request").await, 1);
    assert_eq!(told(&db, bob, "instance.setting_request").await, 0);
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(proposals::asked(&mut tx).await.unwrap().is_empty());
    let mut tx = db.scoped(admin).await.unwrap();
    let asked = proposals::asked(&mut tx).await.unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(proposals::count(&mut tx).await.unwrap(), 1);
    tx.commit().await.unwrap();
    // Sent already: the assistant does not send it twice.
    let job = propose(&db, ada, upload(4096)).await;
    assert_eq!(made(&db, ada, &job).await.0, "failed");

    // The setting is saved on its screen: whoever asked is told, once.
    let Some(Thing::Instance(unit)) = asked[0].thing() else {
        panic!("a setting of the instance");
    };
    proposals::settled(&db, admin, unit).await.unwrap();
    proposals::settled(&db, admin, unit).await.unwrap();
    assert_eq!(told(&db, ada, "instance.setting_settled").await, 1);
    assert_eq!(unread(&db, admin, "instance.setting_request").await, 0);
    let mut tx = db.scoped(ada).await.unwrap();
    let now = proposals::get(&mut tx, newer.id).await.unwrap().unwrap();
    assert_eq!(now.status, "accepted");
}

#[tokio::test]
async fn keys_sign_in_and_values_no_screen_accepts_are_never_proposed() {
    let db = fresh_db().await;
    let admin = seed(&db, Uuid::now_v7(), "admin@example.test", true).await;
    for (id, values) in [
        ("telegram", json!({ "bot_token": "1:secret" })),
        ("oidc", json!({ "issuer": "https://other.example" })),
        ("app_publishers", json!({ "value": "someone" })),
        ("webhooks", json!({ "value": true })),
        ("max_upload", json!({ "value": 0 })),
        ("max_upload", json!({})),
        // Without its port, the server would refuse it once accepted.
        ("private_mail", json!({ "value": "mail.home" })),
        ("kill_switch", json!({ "value": true })),
        ("nothing_like_this", json!({})),
        ("part.root", json!({})),
        ("theme", json!({ "value": "purple" })),
    ] {
        let args = json!({ "id": id, "values": values, "reason": "Because" });
        let job = propose(&db, admin, args).await;
        let (status, p) = made(&db, admin, &job).await;
        assert_eq!((status.as_str(), p.is_none()), ("failed", true), "{id}");
    }
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM proposals")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(kept, 0);
}

#[tokio::test]
async fn an_open_proposal_goes_with_its_request() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let args = json!({ "id": "theme", "values": { "value": "dark" }, "reason": "Easier at night" });
    let job = propose(&db, ada, args).await;
    assert!(made(&db, ada, &job).await.1.is_some());
    sqlx::query("DELETE FROM runs WHERE id = $1")
        .bind(job.run_id)
        .execute(db.system())
        .await
        .unwrap();
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM proposals")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(kept, 0);
}
