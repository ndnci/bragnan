//! Automations that start from what happens in a connected service (ADR-0166), against PostgreSQL and a local MCP
//! server that says what happens in it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use bragnan_agent::service_events::{list, sweep};
use bragnan_agent::tools::mcp::McpAccess;
use bragnan_agent::tools::{Registry, ToolCtx, service_events as tool};
use bragnan_automations::{self as automations, Action, Automation, Definition, Status, Trigger};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_mcp::client::{self, Target};
use bragnan_mcp::servers::{self, New};
use bragnan_mcp::testing::{self, FakeServer};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

const TOKEN: &str = "mcp-secret-token";

async fn connected(db: &Db, scope: Scope, fake: &FakeServer) -> (Uuid, McpAccess) {
    let private = vec![fake.origin.clone()];
    let (info, tools) = client::check(Target {
        url: &fake.url,
        token: Some(TOKEN),
        private_origins: &private,
        known: None,
    })
    .await
    .unwrap();
    let new = New {
        name: "Tables",
        url: &fake.url,
        token: Some(TOKEN),
        agent: false,
    };
    let mut tx = db.scoped(scope).await.unwrap();
    let server = servers::create(&mut tx, &env(), scope, new, &info, &tools)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let access = McpAccess {
        private_origins: Arc::new(private),
        ..Default::default()
    };
    (server.id, access)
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
        envelope: env(),
        outside: false,
        plain: Default::default(),
    }
}

fn follows(server: Uuid, event: &str, arguments: Value) -> Definition {
    serde_json::from_value(json!({
        "name": "New booking", "trigger": "event", "event_kind": "mcp.event",
        "event_filter": { "server_id": server, "event": event, "arguments": arguments },
        "action": "agent_run", "action_config": { "prompt": "Prepare the table." }
    }))
    .unwrap()
}

async fn create(db: &Db, scope: Scope, d: &Definition) -> Result<Automation, bragnan_core::Error> {
    let mut tx = db.scoped(scope).await.unwrap();
    let a = automations::create(&mut tx, d, false, OffsetDateTime::now_utc()).await?;
    tx.commit().await.unwrap();
    Ok(a)
}

async fn get(db: &Db, scope: Scope, id: Uuid) -> Automation {
    let mut tx = db.scoped(scope).await.unwrap();
    automations::get(&mut tx, id).await.unwrap()
}

async fn pause(db: &Db, scope: Scope, id: Uuid, paused: bool) {
    let mut tx = db.scoped(scope).await.unwrap();
    automations::set_paused(&mut tx, id, paused, OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// What the automation was started for: its status, what it was given, and whether that comes from outside.
async fn started(db: &Db, id: Uuid) -> Vec<(String, Option<Value>, bool)> {
    sqlx::query_as(
        "SELECT status::text, input, outside_content FROM automation_runs WHERE automation_id = $1 ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(db.system())
    .await
    .unwrap()
}

#[tokio::test]
async fn what_happens_in_a_service_starts_an_automation_once() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    let fake = testing::start_modern(TOKEN).await;
    let (server, access) = connected(&db, ada, &fake).await;

    // What can happen there, with what each event wants to know.
    let all = list(&db, &env(), &access, ada, server).await.unwrap().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!((all[0].fields.len(), all[0].obstacle), (1, None));
    assert!(all[1].obstacle.is_some(), "it is only sent");
    assert!(list(&db, &env(), &access, bob, server).await.is_err());

    // Only a service of theirs.
    let zoe = json!({ "place": "Chez Zoé" });
    let d = follows(server, "table.booked", zoe.clone());
    assert!(create(&db, bob, &d).await.is_err());
    let a = create(&db, ada, &d).await.unwrap();
    let f = a.follows.unwrap().0;
    assert_eq!((f.service.as_str(), f.enabled, f.seen_at), ("Tables", true, None));

    // It starts from now: what was there before is not told.
    fake.book("old", "Chez Zoé");
    let mut now = OffsetDateTime::now_utc() + Duration::seconds(1);
    assert_eq!(sweep(&db, &env(), &access, now).await.unwrap(), 0);
    assert!(get(&db, ada, a.id).await.follows.unwrap().0.seen_at.is_some());

    fake.book("b1", "Chez Zoé");
    fake.book("b2", "Elsewhere");
    // Not before its time, whatever the service says (one second).
    let asked = fake.methods().len();
    assert_eq!(
        sweep(&db, &env(), &access, now + Duration::seconds(5))
            .await
            .unwrap(),
        0
    );
    assert_eq!(fake.methods().len(), asked);
    now += Duration::seconds(61);
    assert_eq!(sweep(&db, &env(), &access, now).await.unwrap(), 1);
    let runs = started(&db, a.id).await;
    assert_eq!(runs.len(), 1);
    let (status, input, outside) = &runs[0];
    assert_eq!(status, "queued");
    let subject = &input.as_ref().unwrap()["subject"];
    assert_eq!(
        (&subject["service"], &subject["data"]["place"]),
        (&json!("Tables"), &json!("Chez Zoé"))
    );
    assert!(*outside, "what a service says never counts as the person's words");

    // The same event told again starts nothing.
    fake.book("b1", "Chez Zoé");
    now += Duration::seconds(61);
    assert_eq!(sweep(&db, &env(), &access, now).await.unwrap(), 0);

    // More than one answer holds: all of them, in one sweep.
    for n in 0..70 {
        fake.book(&format!("many-{n}"), "Chez Zoé");
    }
    now += Duration::seconds(61);
    assert_eq!(sweep(&db, &env(), &access, now).await.unwrap(), 70);

    // The service no longer had some of them: said in the history.
    fake.book("lost", "Chez Zoé");
    fake.forget_bookings();
    now += Duration::seconds(61);
    assert_eq!(sweep(&db, &env(), &access, now).await.unwrap(), 0);
    assert_eq!(started(&db, a.id).await.last().unwrap().0, "skipped");

    // Paused, then resumed: what happened meanwhile is not caught up.
    pause(&db, ada, a.id, true).await;
    fake.book("meanwhile", "Chez Zoé");
    now += Duration::seconds(61);
    assert_eq!(sweep(&db, &env(), &access, now).await.unwrap(), 0);
    pause(&db, ada, a.id, false).await;
    assert_eq!(sweep(&db, &env(), &access, now).await.unwrap(), 0);
    fake.book("after", "Chez Zoé");
    now += Duration::seconds(61);
    assert_eq!(sweep(&db, &env(), &access, now).await.unwrap(), 1);

    // Another place: another flow. The service gone: the automation says so, and nothing is asked.
    let mut tx = db.scoped(ada).await.unwrap();
    let other = follows(server, "table.booked", json!({ "place": "Elsewhere" }));
    automations::update(&mut tx, a.id, &other, now).await.unwrap();
    tx.commit().await.unwrap();
    assert!(get(&db, ada, a.id).await.follows.unwrap().0.seen_at.is_none());
    let mut tx = db.scoped(ada).await.unwrap();
    servers::delete(&mut tx, ada, "user", server).await.unwrap();
    tx.commit().await.unwrap();
    assert!(get(&db, ada, a.id).await.follows.is_none());
    assert_eq!(
        sweep(&db, &env(), &access, now + Duration::days(1))
            .await
            .unwrap(),
        0
    );
}

/// ADR-0127: a service that always fails is asked a limited number of times, then the automation is paused and its
/// owner is told once.
#[tokio::test]
async fn a_service_that_always_fails_is_left_alone_in_the_end() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let fake = testing::start_modern(TOKEN).await;
    let (server, access) = connected(&db, ada, &fake).await;
    let a = create(
        &db,
        ada,
        &follows(server, "table.booked", json!({ "place": "Chez Zoé" })),
    )
    .await
    .unwrap();
    fake.stay_silent(true);
    let polls = || fake.methods().iter().filter(|m| *m == "events/poll").count();
    let now = OffsetDateTime::now_utc() + Duration::seconds(1);
    sweep(&db, &env(), &access, now).await.unwrap();
    // It waits before the next one, whatever the number of sweeps.
    sweep(&db, &env(), &access, now + Duration::minutes(1))
        .await
        .unwrap();
    assert_eq!(polls(), 1);
    let f = get(&db, ada, a.id).await.follows.unwrap().0;
    assert_eq!(
        (f.error.as_deref(), f.said.as_deref()),
        (Some("refused"), Some("The kitchen is on fire"))
    );

    for _ in 0..40 {
        sqlx::query("UPDATE tries SET next_at = now() - interval '1 second' WHERE next_at IS NOT NULL")
            .execute(db.system())
            .await
            .unwrap();
        sweep(&db, &env(), &access, now + Duration::days(1))
            .await
            .unwrap();
    }
    assert_eq!(polls(), 9, "the first, then one after each wait");
    assert_eq!(get(&db, ada, a.id).await.status, Status::Paused);
    let told: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications WHERE kind = 'automation.paused'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(told, 1);

    // Somebody resumes it: asked again, and it works.
    fake.stay_silent(false);
    pause(&db, ada, a.id, false).await;
    sweep(&db, &env(), &access, now + Duration::days(1))
        .await
        .unwrap();
    let f = get(&db, ada, a.id).await.follows.unwrap().0;
    assert!(f.seen_at.is_some() && f.error.is_none());
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM tries")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn an_event_the_service_does_not_have_is_said() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let fake = testing::start_modern(TOKEN).await;
    let (server, access) = connected(&db, ada, &fake).await;
    let now = OffsetDateTime::now_utc() + Duration::seconds(1);
    for (event, arguments, code) in [
        ("table.burnt", json!({}), "no_event"),
        ("kitchen.closed", json!({}), "no_event"),
        ("table.booked", json!({}), "arguments"),
    ] {
        let a = create(&db, ada, &follows(server, event, arguments))
            .await
            .unwrap();
        sweep(&db, &env(), &access, now).await.unwrap();
        let error = get(&db, ada, a.id).await.follows.unwrap().0.error.unwrap();
        assert_eq!(error, code, "{event}");
    }
    // An older service says nothing of the kind.
    fake.speak_modern(false);
    assert!(list(&db, &env(), &access, ada, server).await.unwrap().is_none());

    for filter in [
        json!({}),
        json!({ "server_id": "x", "event": "a" }),
        json!({ "server_id": server }),
    ] {
        let mut d = follows(server, "a", json!({}));
        d.event_filter = Some(filter);
        assert!(create(&db, ada, &d).await.is_err());
    }
}

#[tokio::test]
async fn the_assistant_reads_the_events_and_makes_the_automation() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let fake = testing::start_modern(TOKEN).await;
    let (server, access) = connected(&db, ada, &fake).await;
    let run = run_job(&db, ada, "Tell me when a table is booked").await.run_id;
    let registry = Registry::builtin().with_service_events(access);
    let call = |name: &'static str, args: Value| {
        let (t, c) = (registry.get(name).unwrap().clone(), ctx(&db, ada, run));
        async move { t.call(c, args).await }
    };
    let said = call(tool::LIST, json!({})).await.unwrap().content;
    assert!(
        said.contains(&server.to_string()) && said.contains("table.booked"),
        "{said}"
    );
    let args = json!({
        "name": "Booked", "trigger": "event", "event_kind": "mcp.event",
        "event_filter": { "server_id": server, "event": "table.booked", "arguments": { "place": "Chez Zoé" } },
        "action": "notify", "action_config": { "title": "A table is booked" }
    });
    let def = registry.get("create_automation").unwrap().def().clone();
    bragnan_agent::tools::validate(&def, &args).unwrap();
    call("create_automation", args).await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let all = automations::list(&mut tx).await.unwrap();
    assert_eq!(
        (all.len(), all[0].trigger, all[0].action),
        (1, Trigger::Event, Action::Notify)
    );
    drop(tx);
    let listed = call("list_automations", json!({})).await.unwrap().content;
    assert!(listed.contains("on “table.booked” in Tables"), "{listed}");
}
