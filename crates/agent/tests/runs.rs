#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for the run lifecycle and the event log (ADR-0005).

use bragnan_agent::events;
use bragnan_agent::protocol::EventType;
use bragnan_agent::runs::{self, Outcome, StartRun};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use uuid::Uuid;

async fn seed(db: &Db, email: &str) -> Scope {
    let (tenant, user, ws, agent) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    for (sql, binds) in [
        ("INSERT INTO tenants (id, name) VALUES ($1, 't')", vec![tenant]),
        (
            "INSERT INTO users (id, tenant_id, email, display_name) VALUES ($1, $2, $3, 'U')",
            vec![user, tenant],
        ),
        (
            "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
            vec![ws, tenant, user],
        ),
        (
            "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
            vec![tenant, ws, user],
        ),
        (
            "INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)",
            vec![agent, tenant, ws, user],
        ),
    ] {
        let mut q = sqlx::query(sql);
        for b in &binds {
            q = q.bind(*b);
        }
        if sql.contains("email") {
            q = q.bind(email);
        }
        q.execute(pool).await.unwrap();
    }
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

fn ask(text: &str) -> StartRun {
    StartRun {
        text: text.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn start_creates_message_run_event_and_job_atomically() {
    let db = fresh_db().await;
    let alice = seed(&db, "alice@example.test").await;
    let (run, msg) = runs::start(&db, alice, ask("  Plan my week\nplease "))
        .await
        .unwrap();
    assert_eq!(run.status, "queued");
    assert_eq!(msg.content, "Plan my week\nplease");
    assert_eq!(msg.run_id, Some(run.id));

    let (kind, key): (String, String) =
        sqlx::query_as("SELECT kind, idempotency_key FROM jobs WHERE tenant_id = $1")
            .bind(alice.tenant_id)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!((kind.as_str(), key), ("agent.run", format!("run:{}", run.id)));

    // A message sent from a conversation continues it. One sent alone starts another, and so does "new
    // topic", even from a conversation: the router says what it goes on with (ADR-0116).
    let from_here = StartRun {
        conversation_id: Some(run.conversation_id),
        ..ask("And next week?")
    };
    let (run2, _) = runs::start(&db, alice, from_here).await.unwrap();
    assert_eq!(run2.conversation_id, run.conversation_id);
    let (alone, _) = runs::start(&db, alice, ask("And my car?")).await.unwrap();
    assert_ne!(alone.conversation_id, run.conversation_id);
    let (run3, _) = runs::start(
        &db,
        alice,
        StartRun {
            conversation_id: Some(run.conversation_id),
            new_topic: true,
            ..ask("Other subject")
        },
    )
    .await
    .unwrap();
    assert_ne!(run3.conversation_id, run.conversation_id);

    let mut tx = db.scoped(alice).await.unwrap();
    let convs = runs::conversations(&mut tx, 10).await.unwrap();
    assert_eq!(convs.len(), 3);
    assert_eq!(
        convs
            .iter()
            .find(|c| c.id == run.conversation_id)
            .unwrap()
            .title
            .as_deref(),
        Some("Plan my week")
    );
    assert_eq!(
        runs::messages(&mut tx, run.conversation_id, 10)
            .await
            .unwrap()
            .len(),
        2
    );

    // Validation.
    assert!(runs::start(&db, alice, ask("   ")).await.is_err());
    assert!(
        runs::start(&db, alice, ask(&"x".repeat(runs::MAX_INPUT_CHARS + 1)))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn events_are_gapless_resumable_and_append_only() {
    let db = fresh_db().await;
    let alice = seed(&db, "alice@example.test").await;
    let (run, _) = runs::start(&db, alice, ask("hello")).await.unwrap();
    let started = runs::begin(&db, alice, run.id).await.unwrap().expect("runs");
    assert_eq!(started.status, "running");
    let reply = runs::add_agent_message(&db, alice, &started, "Hi! My api_key is not here.")
        .await
        .unwrap();
    assert_eq!(reply.role, "agent");
    runs::finish(&db, alice, run.id, Outcome::Succeeded)
        .await
        .unwrap();
    runs::finish(
        &db,
        alice,
        run.id,
        Outcome::Failed {
            code: "x".into(),
            message: "y".into(),
        },
    )
    .await
    .unwrap(); // no-op

    let mut tx = db.scoped(alice).await.unwrap();
    let all = events::list_after(&mut tx, run.id, 0, 100).await.unwrap();
    let seqs: Vec<i64> = all.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![1, 2, 3, 4]);
    let kinds: Vec<&str> = all.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(
        kinds,
        vec!["run.status", "run.status", "message.created", "run.status"]
    );
    assert_eq!(all[3].payload["status"], "succeeded");
    // Resume from a cursor.
    let tail = events::list_after(&mut tx, run.id, 2, 100).await.unwrap();
    assert_eq!(tail.first().map(|e| e.seq), Some(3));
    drop(tx);

    // Append-only, even for the owner role.
    let err = sqlx::query("UPDATE run_events SET payload = '{}' WHERE run_id = $1")
        .bind(run.id)
        .execute(db.system())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"));

    // Payloads are redacted before storage.
    let mut tx = db.scoped(alice).await.unwrap();
    events::append(
        &mut tx,
        alice.tenant_id,
        run.id,
        None,
        EventType::Usage,
        serde_json::json!({ "token": "abc" }),
    )
    .await
    .unwrap();
    let last = events::list_after(&mut tx, run.id, 4, 10).await.unwrap();
    assert_ne!(last[0].payload["token"], "abc");
}

#[tokio::test]
async fn cancellation_paths() {
    let db = fresh_db().await;
    let alice = seed(&db, "alice@example.test").await;

    // Queued → cancelled immediately; the worker then refuses to begin it.
    let (queued, _) = runs::start(&db, alice, ask("one")).await.unwrap();
    let cancelled = runs::cancel(&db, alice, queued.id).await.unwrap();
    assert_eq!(cancelled.status, "cancelled");
    assert!(runs::begin(&db, alice, queued.id).await.unwrap().is_none());
    assert!(runs::cancel(&db, alice, queued.id).await.is_err()); // already finished

    // Running → flagged; the executor observes the flag and finishes as cancelled.
    let (run, _) = runs::start(&db, alice, ask("two")).await.unwrap();
    runs::begin(&db, alice, run.id).await.unwrap().unwrap();
    sqlx::query("UPDATE jobs SET status = 'running', lease_expires_at = now() + interval '1 minute' WHERE status = 'queued'")
        .execute(db.system())
        .await
        .unwrap();
    let flagged = runs::cancel(&db, alice, run.id).await.unwrap();
    assert_eq!(
        (flagged.status.as_str(), flagged.cancel_requested),
        ("running", true)
    );
    assert!(runs::cancel_requested(&db, alice, run.id).await.unwrap());
    runs::finish(&db, alice, run.id, Outcome::Cancelled)
        .await
        .unwrap();
    let mut tx = db.scoped(alice).await.unwrap();
    assert_eq!(runs::get(&mut tx, run.id).await.unwrap().status, "cancelled");
}

#[tokio::test]
async fn runs_and_events_are_private_to_their_owner() {
    let db = fresh_db().await;
    let alice = seed(&db, "alice@example.test").await;
    let bob = seed(&db, "bob@example.test").await;
    let (run, _) = runs::start(&db, alice, ask("secret plans")).await.unwrap();

    let mut tx = db.scoped(bob).await.unwrap();
    assert!(runs::get(&mut tx, run.id).await.is_err());
    assert!(runs::list(&mut tx, None, 50).await.unwrap().is_empty());
    assert!(
        events::list_after(&mut tx, run.id, 0, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        runs::messages(&mut tx, run.conversation_id, 10)
            .await
            .unwrap()
            .is_empty()
    );
    // Bob cannot inject events into Alice's run nor continue her conversation.
    assert!(
        events::append(
            &mut tx,
            bob.tenant_id,
            run.id,
            None,
            EventType::Usage,
            serde_json::json!({})
        )
        .await
        .is_err()
    );
    drop(tx);
    assert!(runs::cancel(&db, bob, run.id).await.is_err());
    let r = runs::start(
        &db,
        bob,
        StartRun {
            conversation_id: Some(run.conversation_id),
            ..ask("hi")
        },
    )
    .await;
    assert!(r.is_err());
}

#[tokio::test]
async fn active_runs_are_capped() {
    let db = fresh_db().await;
    let alice = seed(&db, "alice@example.test").await;
    for i in 0..runs::MAX_ACTIVE_RUNS {
        runs::start(&db, alice, ask(&format!("task {i}"))).await.unwrap();
    }
    let err = runs::start(&db, alice, ask("one too many")).await.unwrap_err();
    assert_eq!(err.kind, bragnan_core::error::ErrorKind::RateLimited);
}

#[tokio::test]
async fn scoped_transactions_cannot_enqueue_jobs_for_another_tenant() {
    let db = fresh_db().await;
    let alice = seed(&db, "alice@example.test").await;
    let bob = seed(&db, "bob@example.test").await;
    let mut tx = db.scoped(alice).await.unwrap();
    let job = bragnan_queue::NewJob::new("agent", "agent.run", serde_json::json!({})).tenant(bob.tenant_id);
    assert!(bragnan_queue::Queue::enqueue_in(&mut tx, job).await.is_err());
}
