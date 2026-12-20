#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The assistant follows the role of the person (ADR-0096): the tools it is given, what its policy
//! refuses, what their requests may cost and how many run at once.

use bragnan_agent::policy::{self, Decision};
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_agent::usage::{self, Hold};
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::{fresh_db, give_role};
use bragnan_db::{Db, Scope, sqlx};
use uuid::Uuid;

mod common;
use common::{run_job, seed};

/// Gives `user` a role of the instance with these limits (millionths).
async fn limited(db: &Db, user: Scope, month: Option<i64>, request: Option<i64>, at_once: Option<i16>) {
    let role = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO roles (id, tenant_id, name, capabilities, limit_micros, run_micros, runs_at_once)
         VALUES ($1, $2, $1::text, '{ask,write}', $3, $4, $5)",
    )
    .bind(role)
    .bind(user.tenant_id)
    .bind(month)
    .bind(request)
    .bind(at_once)
    .execute(db.system())
    .await
    .unwrap();
    sqlx::query("UPDATE users SET role_id = $2 WHERE id = $1")
        .bind(user.user_id)
        .bind(role)
        .execute(db.system())
        .await
        .unwrap();
}

async fn ask(db: &Db, scope: Scope, text: &str) -> Result<runs::Run, bragnan_core::Error> {
    let input = StartRun {
        text: text.into(),
        ..Default::default()
    };
    runs::start(db, scope, input).await.map(|(run, _)| run)
}

#[tokio::test]
async fn a_tool_the_role_leaves_out_is_neither_offered_nor_run() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let all = Registry::builtin();
    let automation = all.get("create_automation").unwrap();
    let task = all.get("create_task").unwrap();
    for (role, acts, writes) in [
        ("member", true, true),
        ("restricted", false, true),
        ("guest", false, false),
    ] {
        give_role(&db, ada.user_id, role).await;
        let mut tx = db.scoped(ada).await.unwrap();
        // Even when the person always allows it.
        sqlx::query(
            "INSERT INTO tool_policies (id, tenant_id, user_id, tool, decision, origin)
             VALUES (gen_random_uuid(), $1, $2, 'create_automation', 'allow', 'user')",
        )
        .bind(ada.tenant_id)
        .bind(ada.user_id)
        .execute(&mut *tx)
        .await
        .unwrap();
        let offered = all.for_role(bragnan_db::capabilities(&mut tx).await.unwrap());
        for (def, allowed) in [(automation.def(), acts), (task.def(), writes)] {
            assert_eq!(offered.get(def.name).is_some(), allowed, "{role}: {}", def.name);
            let d = policy::decide(&mut tx, ada, def).await.unwrap();
            assert_eq!(!matches!(d, Decision::Deny(_)), allowed, "{role}: {}", def.name);
        }
        // Reading is for everyone.
        assert!(offered.get("list_tasks").is_some(), "{role}");
    }
    let e = ask(&db, ada, "hello").await.unwrap_err();
    assert_eq!(
        (e.kind, e.fields[0].field.as_str(), e.fields[0].code.as_str()),
        (ErrorKind::Forbidden, "role", "ask")
    );
}

#[tokio::test]
async fn the_limits_of_a_role_stop_the_call_that_goes_over() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    // $1 a month, 40 cents for a request.
    limited(&db, ada, Some(1_000_000), Some(400_000), None).await;
    let hold = async |run: Uuid, micros: i64| usage::reserve(&db, ada, run, micros, 10).await.unwrap();
    let stopped = |h: Hold| match h {
        Hold::Refused(hit) => hit,
        Hold::Granted(_) => panic!("granted"),
    };
    let first = run_job(&db, ada, "one").await.run_id;
    assert!(matches!(hold(first, 300_000).await, Hold::Granted(_)));
    let hit = stopped(hold(first, 200_000).await);
    assert_eq!((hit.scope.as_str(), hit.limit_micros), ("request", Some(400_000)));
    assert!(hit.describe().contains("one request"), "{}", hit.describe());
    // Other requests still fit, until the month is used up.
    for text in ["two", "three"] {
        let run = run_job(&db, ada, text).await.run_id;
        assert!(matches!(hold(run, 300_000).await, Hold::Granted(_)), "{text}");
    }
    sqlx::query("UPDATE runs SET status = 'succeeded' WHERE user_id = $1")
        .bind(ada.user_id)
        .execute(db.system())
        .await
        .unwrap();
    let last = run_job(&db, ada, "four").await.run_id;
    let hit = stopped(hold(last, 300_000).await);
    assert_eq!((hit.scope.as_str(), hit.period.as_str()), ("role", "month"));
    assert!(hit.raise().contains("Roles"));
    // The limit is each person's own: someone else with the role has all of theirs.
    let bob = seed(&db, ada.tenant_id, "bob@example.test", false).await;
    sqlx::query("UPDATE users SET role_id = (SELECT role_id FROM users WHERE id = $2) WHERE id = $1")
        .bind(bob.user_id)
        .bind(ada.user_id)
        .execute(db.system())
        .await
        .unwrap();
    let his = run_job(&db, bob, "hi").await.run_id;
    assert!(matches!(
        usage::reserve(&db, bob, his, 300_000, 10).await.unwrap(),
        Hold::Granted(_)
    ));
}

#[tokio::test]
async fn a_role_says_how_many_requests_run_at_once() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    limited(&db, ada, None, None, Some(2)).await;
    ask(&db, ada, "one").await.unwrap();
    ask(&db, ada, "two").await.unwrap();
    let e = ask(&db, ada, "three").await.unwrap_err();
    assert_eq!(
        (e.kind, e.fields[0].code.as_str()),
        (ErrorKind::RateLimited, "at_once")
    );
}
