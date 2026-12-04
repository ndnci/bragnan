#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Run executor and provider settings, end to end against PostgreSQL and a local model server.

use std::sync::Arc;
use std::time::Duration;

use axum::{Router, body::Body, http::HeaderMap, response::Response, routing::post};
use bragnan_agent::executor::execute;
use bragnan_agent::providers::{self, NewProvider, ProviderUpdate};
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::{events, steps};
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_vault::{Envelope, Keyring};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

const KEY: &str = "sk-local-test-key-42";

async fn seed(db: &Db, tenant: Uuid, email: &str, admin: bool) -> Scope {
    let (user, ws, agent) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name, is_instance_admin) VALUES ($1, $2, $3, 'Ada', $4)")
        .bind(user)
        .bind(tenant)
        .bind(email)
        .bind(admin)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id, name) VALUES ($1, $2, $3, $4, 'Nova')")
        .bind(agent)
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

fn env() -> Envelope {
    Envelope::new(Arc::new(Keyring::from_key(1, [3u8; 32])))
}

async fn model_server() -> String {
    let app = Router::new()
        .route(
            "/v1/chat/completions",
            post(|h: HeaderMap, body: String| async move {
                assert_eq!(h["authorization"], format!("Bearer {KEY}"));
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                let system = v["messages"][0]["content"].as_str().unwrap();
                assert!(system.contains("You are Nova") && system.contains("Ada"));
                assert_eq!(v["model"], "local-model");
                let chunks = [
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Ada\"},\"finish_reason\":\"stop\"}]}\n\n",
                    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":20,\"completion_tokens\":2}}\n\n",
                    "data: [DONE]\n\n",
                ];
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(chunks.concat()))
                    .unwrap()
            }),
        )
        .route(
            "/slow/v1/chat/completions",
            post(|| async {
                let stream = async_stream_body();
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(stream)
                    .unwrap()
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// Ten chunks, 300 ms apart.
fn async_stream_body() -> Body {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<String, std::io::Error>>(4);
    tokio::spawn(async move {
        for i in 0..10 {
            let line = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"part{i} \"}}}}]}}\n\n");
            if tx.send(Ok(line)).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    });
    Body::from_stream(tokio_stream_from(rx))
}

fn tokio_stream_from(
    mut rx: tokio::sync::mpsc::Receiver<Result<String, std::io::Error>>,
) -> impl futures_core_stream::Stream<Item = Result<String, std::io::Error>> {
    futures_core_stream::poll_fn(move |cx| rx.poll_recv(cx))
}

mod futures_core_stream {
    pub use futures_util::stream::{Stream, poll_fn};
}

async fn run_job(db: &Db, scope: Scope, text: &str) -> RunJob {
    let (run, _) = runs::start(
        db,
        scope,
        StartRun {
            text: text.into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    RunJob {
        run_id: run.id,
        tenant_id: scope.tenant_id,
        user_id: scope.user_id,
    }
}

async fn event_types(db: &Db, scope: Scope, run: Uuid) -> Vec<String> {
    let mut tx = db.scoped(scope).await.unwrap();
    events::list_after(&mut tx, run, 0, 100)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.kind)
        .collect()
}

#[tokio::test]
async fn offline_model_in_test_mode_and_honest_failure_in_production() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let job = run_job(&db, ada, "What is on my agenda?").await;
    execute(&db, &env(), Mode::Test, &job, &CancellationToken::new())
        .await
        .unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    assert_eq!(run.status, "succeeded");
    assert_eq!(run.model.as_deref(), Some(bragnan_providers::fake::MODEL));
    assert!(run.tokens_out > 0);
    let msgs = runs::messages(&mut tx, run.conversation_id, 10).await.unwrap();
    assert_eq!(msgs.len(), 2);
    assert!(msgs[1].content.starts_with("Offline test model") && msgs[1].content.contains("agenda"));
    drop(tx);
    assert_eq!(
        event_types(&db, ada, job.run_id).await,
        vec![
            "run.status",
            "run.status",
            "step.created",
            "usage",
            "message.created",
            "step.updated",
            "run.status"
        ]
    );

    // Production: no provider configured → explicit failure, no fake fallback.
    let job = run_job(&db, ada, "Hello?").await;
    execute(&db, &env(), Mode::Production, &job, &CancellationToken::new())
        .await
        .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    assert_eq!(
        (run.status.as_str(), run.error_code.as_deref()),
        ("failed", Some("no_model_provider"))
    );
}

#[tokio::test]
async fn configured_provider_streams_with_decrypted_key() {
    let db = fresh_db().await;
    let base = model_server().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let p = providers::create(
        &mut tx,
        &env(),
        ada,
        Mode::Production,
        NewProvider {
            kind: "openai_compatible".into(),
            label: Some("Local".into()),
            base_url: Some(format!("{base}/v1")),
            api_key: Some(Zeroizing::new(KEY.into())),
            default_model: Some("local-model".into()),
            shared: true,
            allow_private: true,
        },
    )
    .await
    .unwrap();
    assert!(p.is_default && p.has_key);
    assert_eq!(p.key_hint.as_deref(), Some("y-42"));
    tx.commit().await.unwrap();

    let (ct,): (Vec<u8>,) = sqlx::query_as("SELECT ciphertext FROM model_providers WHERE id = $1")
        .bind(p.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert!(!ct.windows(8).any(|w| w == b"sk-local"));

    let job = run_job(&db, ada, "Say hello").await;
    execute(&db, &env(), Mode::Production, &job, &CancellationToken::new())
        .await
        .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    assert_eq!((run.tokens_in, run.tokens_out), (20, 2));
    let msgs = runs::messages(&mut tx, run.conversation_id, 10).await.unwrap();
    assert_eq!(msgs[1].content, "Hello Ada");
}

#[tokio::test]
async fn cancellation_mid_stream_keeps_partial_answer() {
    let db = fresh_db().await;
    let base = model_server().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let mut tx = db.scoped(ada).await.unwrap();
    providers::create(
        &mut tx,
        &env(),
        ada,
        Mode::Production,
        NewProvider {
            kind: "openai_compatible".into(),
            base_url: Some(format!("{base}/slow/v1")),
            default_model: Some("slow".into()),
            shared: true,
            allow_private: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let job = run_job(&db, ada, "Write a long text").await;
    let (db2, job2) = (db.clone(), job.clone());
    let task = tokio::spawn(async move {
        execute(&db2, &env(), Mode::Production, &job2, &CancellationToken::new()).await
    });
    tokio::time::sleep(Duration::from_millis(900)).await;
    runs::cancel(&db, ada, job.run_id).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("stops promptly")
        .unwrap()
        .unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    assert_eq!(run.status, "cancelled");
    let msgs = runs::messages(&mut tx, run.conversation_id, 10).await.unwrap();
    assert!(msgs[1].content.starts_with("part0") && !msgs[1].content.contains("part9"));
}

#[tokio::test]
async fn interrupted_steps_are_closed_and_tool_steps_become_uncertain() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let job = run_job(&db, ada, "Do something").await;
    runs::begin(&db, ada, job.run_id).await.unwrap().unwrap();
    use bragnan_agent::protocol::StepKind;
    let tool = steps::start(
        &db,
        ada,
        steps::NewStep {
            run_id: job.run_id,
            parent: None,
            kind: StepKind::Tool,
            title: "Send email",
            model: None,
            tool: Some("email.send"),
        },
    )
    .await
    .unwrap();
    let model = steps::start(
        &db,
        ada,
        steps::NewStep {
            run_id: job.run_id,
            parent: None,
            kind: StepKind::Model,
            title: "Think",
            model: Some("m"),
            tool: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(steps::close_interrupted(&db, ada, job.run_id).await.unwrap(), 2);
    let status = |id: Uuid| {
        let db = db.clone();
        async move {
            let (s,): (String,) = sqlx::query_as("SELECT status::text FROM run_steps WHERE id = $1")
                .bind(id)
                .fetch_one(db.system())
                .await
                .unwrap();
            s
        }
    };
    assert_eq!(status(tool).await, "uncertain");
    assert_eq!(status(model).await, "failed");
}

#[tokio::test]
async fn provider_settings_access_rules() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let admin = seed(&db, tenant, "admin@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let key = || Some(Zeroizing::new("sk-0123456789abcdef".to_string()));

    // Bob: personal provider OK; shared or private-network ones are refused.
    let mut tx = db.scoped(bob).await.unwrap();
    let mine = providers::create(
        &mut tx,
        &env(),
        bob,
        Mode::Production,
        NewProvider {
            kind: "openai".into(),
            api_key: key(),
            default_model: Some("gpt-x".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(
        providers::create(
            &mut tx,
            &env(),
            bob,
            Mode::Production,
            NewProvider {
                kind: "openai".into(),
                api_key: key(),
                shared: true,
                ..Default::default()
            }
        )
        .await
        .is_err()
    );
    assert!(
        providers::create(
            &mut tx,
            &env(),
            bob,
            Mode::Production,
            NewProvider {
                kind: "ollama".into(),
                ..Default::default()
            }
        )
        .await
        .is_err()
    );
    assert!(
        providers::create(
            &mut tx,
            &env(),
            bob,
            Mode::Production,
            NewProvider {
                kind: "anthropic".into(),
                ..Default::default()
            }
        )
        .await
        .is_err(),
        "key required"
    );
    assert!(
        providers::create(
            &mut tx,
            &env(),
            bob,
            Mode::Production,
            NewProvider {
                kind: "fake".into(),
                ..Default::default()
            }
        )
        .await
        .is_err()
    );
    tx.commit().await.unwrap();

    // Admin: shared provider visible to Bob, read-only for him.
    let mut tx = db.scoped(admin).await.unwrap();
    let shared = providers::create(
        &mut tx,
        &env(),
        admin,
        Mode::Production,
        NewProvider {
            kind: "mistral".into(),
            api_key: key(),
            shared: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(
        providers::list(&mut tx)
            .await
            .unwrap()
            .iter()
            .all(|p| p.id != mine.id),
        "personal providers stay private"
    );
    tx.commit().await.unwrap();

    let mut tx = db.scoped(bob).await.unwrap();
    let visible: Vec<Uuid> = providers::list(&mut tx)
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(visible, vec![mine.id, shared.id]);
    assert!(
        providers::update(
            &mut tx,
            &env(),
            bob,
            shared.id,
            ProviderUpdate {
                label: Some("mine now".into()),
                ..Default::default()
            }
        )
        .await
        .is_err()
    );
    tx.rollback().await.unwrap();
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(providers::delete(&mut tx, bob, shared.id).await.is_err());
    tx.rollback().await.unwrap();

    // Bob's personal default wins over the shared one; disabling it falls back to the shared.
    let mut tx = db.scoped(bob).await.unwrap();
    assert_eq!(providers::resolve(&mut tx).await.unwrap().unwrap().id, mine.id);
    providers::update(
        &mut tx,
        &env(),
        bob,
        mine.id,
        ProviderUpdate {
            enabled: Some(false),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(providers::resolve(&mut tx).await.unwrap().unwrap().id, shared.id);
    // The decrypted config carries the key; listing never does.
    let (_, cfg) = providers::config(&mut tx, &env(), bob, mine.id).await.unwrap();
    assert_eq!(cfg.api_key.unwrap().as_str(), "sk-0123456789abcdef");
}
