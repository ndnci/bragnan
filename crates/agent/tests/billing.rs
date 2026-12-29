#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Prices, usage, budgets and model profiles (ADR-0010), end to end against PostgreSQL and local
//! model servers.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{Router, body::Body, http::StatusCode, response::Response, routing::post};
use bragnan_agent::budgets::{self, BudgetInput, BudgetPatch};
use bragnan_agent::events;
use bragnan_agent::executor::execute;
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::routing::{self, Profile, RouteOwner};
use bragnan_agent::runs;
use bragnan_agent::tools::Registry;
use bragnan_agent::usage::{self, NewPrice};
use bragnan_core::config::Mode;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

mod common;
use common::{env, run_job, seed};

fn sse(chunks: &[&str]) -> Response<Body> {
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from(chunks.concat()))
        .unwrap()
}

/// `/ok` answers with 1,000 input and 200 output tokens; `/down` always fails with 503; `/light`
/// answers plainly; `/eager` (a light model) always wants to rename the agent.
async fn servers(hits: Arc<AtomicUsize>) -> String {
    let ok_hits = hits.clone();
    let app = Router::new()
        .route(
            "/light/v1/chat/completions",
            post(|| async {
                sse(&[
                    "data: {\"choices\":[{\"delta\":{\"content\":\"From the light model.\"},\"finish_reason\":\"stop\"}]}\n\n",
                    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":10}}\n\n",
                    "data: [DONE]\n\n",
                ])
            }),
        )
        .route(
            "/eager/v1/chat/completions",
            post(|| async {
                sse(&[
                    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"create_task\",\"arguments\":\"{\\\"title\\\":\\\"Call Bob\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":10}}\n\n",
                    "data: [DONE]\n\n",
                ])
            }),
        )
        .route(
            "/ok/v1/chat/completions",
            post(move |body: String| {
                let aside = common::asks_a_title(&body) || common::asks_a_topic(&body);
                if !aside {
                    ok_hits.fetch_add(1, Ordering::SeqCst);
                }
                async move {
                    if aside {
                        let refused = Response::builder().status(StatusCode::BAD_REQUEST);
                        return refused.body(Body::empty()).unwrap();
                    }
                    let chunks = [
                        "data: {\"choices\":[{\"delta\":{\"content\":\"From the backup model.\"},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1000,\"completion_tokens\":200}}\n\n",
                        "data: [DONE]\n\n",
                    ];
                    Response::builder()
                        .header("content-type", "text/event-stream")
                        .body(Body::from(chunks.concat()))
                        .unwrap()
                }
            }),
        )
        .route(
            "/down/v1/chat/completions",
            post(|| async {
                Response::builder()
                    .status(StatusCode::SERVICE_UNAVAILABLE)
                    .body(Body::from("{\"error\":{\"message\":\"overloaded\"}}"))
                    .unwrap()
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// An administrator-shared local server (private addresses need that).
async fn local_provider(db: &Db, scope: Scope, base: &str, path: &str, label: &str) -> Uuid {
    let mut tx = db.scoped(scope).await.unwrap();
    let row = providers::create(
        &mut tx,
        &env(),
        scope,
        Mode::Production,
        NewProvider {
            kind: "openai_compatible".into(),
            label: Some(label.into()),
            base_url: Some(format!("{base}/{path}/v1")),
            api_key: None,
            default_model: Some("m".into()),
            shared: true,
            allow_private: true,
            names_app: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row.id
}

async fn run(db: &Db, scope: Scope, text: &str) -> runs::Run {
    let job = run_job(db, scope, text).await;
    execute(
        db,
        &env(),
        Mode::Production,
        &Registry::builtin(),
        &bragnan_agent::memory::Embedders::new(
            env(),
            Mode::Production,
            std::env::temp_dir().join("bragnan-no-models"),
        ),
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    runs::get(&mut tx, job.run_id).await.unwrap()
}

async fn events_of(db: &Db, scope: Scope, run: Uuid, kind: &str) -> Vec<serde_json::Value> {
    let mut tx = db.scoped(scope).await.unwrap();
    events::list_after(&mut tx, run, 0, 500)
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.kind == kind)
        .map(|e| e.payload)
        .collect()
}

async fn last_agent_message(db: &Db, scope: Scope, run: &runs::Run) -> String {
    let mut tx = db.scoped(scope).await.unwrap();
    runs::messages(&mut tx, run.conversation_id, 50)
        .await
        .unwrap()
        .into_iter()
        .rfind(|m| m.role == "agent")
        .map(|m| m.content)
        .unwrap_or_default()
}

#[tokio::test]
async fn priced_usage_is_recorded_and_budget_alerts_fire_once_per_level() {
    let db = fresh_db().await;
    let base = servers(Arc::default()).await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let ok = local_provider(&db, ada, &base, "ok", "Backup").await;

    let mut tx = db.scoped(ada).await.unwrap();
    // $1 per million input tokens, $2 per million output tokens.
    let price = usage::add_price(
        &mut tx,
        ada,
        NewPrice {
            provider_id: ok,
            model: "m".into(),
            input_per_mtok: 1_000_000,
            output_per_mtok: 2_000_000,
            cached_input_per_mtok: None,
            cache_write_per_mtok: None,
            per_unit: None,
            effective_from: None,
            note: Some("from the vendor's page".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(price.currency, "USD");
    // A soft daily budget of 2,000 micro-dollars, alerting at half.
    budgets::create(
        &mut tx,
        ada,
        true,
        BudgetInput {
            scope: "user".into(),
            workspace_id: None,
            user_id: None,
            period: "day".into(),
            limit_micros: Some(2_000),
            limit_tokens: None,
            alert_percent: Some(50),
            hard_stop: Some(false),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let first = run(&db, ada, "hello").await;
    assert_eq!(first.status, "succeeded", "{:?}", first.error_message);
    // 1,000 × $1/M + 200 × $2/M = 1,400 micro-dollars.
    assert_eq!(first.cost_micros, 1_400);
    let row: (i64, i64, Option<i64>, String, bool, Option<Uuid>) = sqlx::query_as(
        "SELECT tokens_in, tokens_out, cost_micros, currency, estimated, price_id FROM usage_records WHERE run_id = $1",
    )
    .bind(first.id)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(row, (1000, 200, Some(1_400), "USD".into(), false, Some(price.id)));
    let alerts = events_of(&db, ada, first.id, "budget.alert").await;
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0]["level"], "alert");

    // Over the limit: a soft budget alerts ("exceeded") but does not stop.
    let second = run(&db, ada, "again").await;
    assert_eq!(second.status, "succeeded");
    let alerts = events_of(&db, ada, second.id, "budget.alert").await;
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0]["level"], "exceeded");
    let third = run(&db, ada, "once more").await;
    assert!(events_of(&db, ada, third.id, "budget.alert").await.is_empty());

    let mut tx = db.scoped(ada).await.unwrap();
    let listed = budgets::list(&mut tx).await.unwrap();
    assert_eq!(listed[0].spent_micros, 4_200);
    let days = budgets::usage_by_day(&mut tx, ada, 7).await.unwrap();
    assert_eq!(
        (days[0].calls, days[0].cost_micros, days[0].unpriced_calls),
        (3, 4_200, 0)
    );
}

#[tokio::test]
async fn hard_budgets_stop_before_the_call_and_say_why() {
    let db = fresh_db().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let base = servers(hits.clone()).await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    local_provider(&db, ada, &base, "ok", "Backup").await;
    let mut tx = db.scoped(ada).await.unwrap();
    // Fewer tokens than one call may use (the hold covers the maximum answer length).
    budgets::create(
        &mut tx,
        ada,
        true,
        BudgetInput {
            scope: "agent".into(),
            workspace_id: None,
            user_id: None,
            period: "month".into(),
            limit_micros: None,
            limit_tokens: Some(500),
            alert_percent: None,
            hard_stop: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let r = run(&db, ada, "hello").await;
    assert_eq!(r.status, "succeeded");
    assert_eq!(r.stop_reason.as_deref(), Some("spending_limit"));
    assert!(
        last_agent_message(&db, ada, &r)
            .await
            .contains("the budget of your assistant (per month)")
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0, "the model was never called");
    let held: i64 = sqlx::query_scalar("SELECT count(*) FROM budget_reservations")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(held, 0);
}

#[tokio::test]
async fn profiles_fall_back_explicitly_and_private_mode_stays_local() {
    let db = fresh_db().await;
    let base = servers(Arc::default()).await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let down = local_provider(&db, ada, &base, "down", "Main").await;
    let ok = local_provider(&db, ada, &base, "ok", "Backup").await;
    let mut tx = db.scoped(ada).await.unwrap();
    routing::set_routes(
        &mut tx,
        ada,
        RouteOwner::User,
        Profile::Balanced,
        &[(down, "m".into()), (ok, "m".into())],
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let r = run(&db, ada, "hello").await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(last_agent_message(&db, ada, &r).await, "From the backup model.");
    let fallbacks = events_of(&db, ada, r.id, "model.fallback").await;
    assert_eq!(fallbacks.len(), 1);
    assert_eq!(fallbacks[0]["from_provider"], "Main");
    assert_eq!(fallbacks[0]["to_provider"], "Backup");

    // Without an explicit fallback the failure is reported, not hidden.
    let mut tx = db.scoped(ada).await.unwrap();
    routing::set_routes(
        &mut tx,
        ada,
        RouteOwner::User,
        Profile::Balanced,
        &[(down, "m".into())],
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let r = run(&db, ada, "hello").await;
    assert_eq!(r.status, "failed");

    // Private mode refuses non-local models, and fails rather than leave the infrastructure.
    let eve = seed(&db, Uuid::now_v7(), "eve@example.test", false).await;
    let mut tx = db.scoped(eve).await.unwrap();
    let cloud = providers::create(
        &mut tx,
        &env(),
        eve,
        Mode::Production,
        NewProvider {
            kind: "openai".into(),
            api_key: Some(Zeroizing::new("sk-test-0123456789abcdef".into())),
            default_model: Some("gpt-test".into()),
            ..NewProvider::default()
        },
    )
    .await
    .unwrap();
    let e = routing::set_routes(
        &mut tx,
        eve,
        RouteOwner::User,
        Profile::LocalPrivate,
        &[(cloud.id, "gpt-test".into())],
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Validation);
    routing::set_user_profile(&mut tx, eve, Some(Profile::LocalPrivate))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let r = run(&db, eve, "hello").await;
    assert_eq!(r.status, "failed");
    assert_eq!(r.error_code.as_deref(), Some("no_local_model"));
}

#[tokio::test]
async fn budgets_respect_who_may_change_them() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let limit = |scope: &str, user: Option<Uuid>| BudgetInput {
        scope: scope.into(),
        workspace_id: None,
        user_id: user,
        period: "week".into(),
        limit_micros: Some(5_000_000),
        limit_tokens: None,
        alert_percent: None,
        hard_stop: None,
    };

    let mut tx = db.scoped(bob).await.unwrap();
    let e = budgets::create(&mut tx, bob, false, limit("instance", None))
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    drop(tx);
    let mut tx = db.scoped(bob).await.unwrap();
    let e = budgets::create(&mut tx, bob, false, limit("user", Some(ada.user_id)))
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    drop(tx);

    let mut tx = db.scoped(ada).await.unwrap();
    budgets::create(&mut tx, ada, true, limit("instance", None))
        .await
        .unwrap();
    let on_bob = budgets::create(&mut tx, ada, true, limit("user", Some(bob.user_id)))
        .await
        .unwrap();
    assert!(on_bob.set_by_admin);
    tx.commit().await.unwrap();

    let mut tx = db.scoped(bob).await.unwrap();
    let seen = budgets::list(&mut tx).await.unwrap();
    assert_eq!(seen.len(), 2, "the instance budget and the one on Bob");
    let e = budgets::update(
        &mut tx,
        on_bob.id,
        BudgetPatch {
            limit_micros: Some(Some(50_000_000)),
            ..BudgetPatch::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    drop(tx);
    let mut tx = db.scoped(bob).await.unwrap();
    assert_eq!(
        budgets::delete(&mut tx, on_bob.id).await.unwrap_err().kind,
        ErrorKind::Forbidden
    );
    drop(tx);
    // Bob may still limit himself further, and remove his own limit.
    let mut tx = db.scoped(bob).await.unwrap();
    let own = budgets::create(&mut tx, bob, false, limit("user", None))
        .await
        .unwrap();
    budgets::delete(&mut tx, own.id).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_light_model_answers_simple_requests_and_escalates_to_act() {
    let db = fresh_db().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let base = servers(hits.clone()).await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let main = local_provider(&db, ada, &base, "ok", "Main").await;
    let light = local_provider(&db, ada, &base, "light", "Light").await;
    let eager = local_provider(&db, ada, &base, "eager", "Eager").await;
    let set = |light_id: Uuid| {
        let db = db.clone();
        async move {
            let mut tx = db.scoped(ada).await.unwrap();
            routing::set_routes(
                &mut tx,
                ada,
                RouteOwner::User,
                Profile::Balanced,
                &[(main, "m".into())],
                Some(&(light_id, "small".into())),
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    };

    // A simple question: the light model answers, the main model is never called.
    set(light).await;
    let r = run(&db, ada, "What is the capital of Peru?").await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(last_agent_message(&db, ada, &r).await, "From the light model.");
    let routed = events_of(&db, ada, r.id, "model.routed").await;
    assert_eq!(routed.len(), 1);
    assert_eq!(routed[0]["tier"], "light");
    assert_eq!(routed[0]["reason"], "simple");
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // An action goes straight to the main model.
    let r = run(&db, ada, "Send the summary to Anna").await;
    assert_eq!(last_agent_message(&db, ada, &r).await, "From the backup model.");
    let routed = events_of(&db, ada, r.id, "model.routed").await;
    assert_eq!(routed[0]["tier"], "main");
    assert_eq!(routed[0]["reason"], "action");

    // A light model that wants to act hands over; its call is still counted.
    set(eager).await;
    let before = hits.load(Ordering::SeqCst);
    let r = run(&db, ada, "hello there").await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(last_agent_message(&db, ada, &r).await, "From the backup model.");
    assert_eq!(hits.load(Ordering::SeqCst), before + 1);
    let routed = events_of(&db, ada, r.id, "model.routed").await;
    assert_eq!(routed.len(), 2);
    assert_eq!(routed[1]["reason"], "escalated");
    assert_eq!(routed[1]["tool"], "create_task");
    let mut tx = db.scoped(ada).await.unwrap();
    let models: Vec<String> =
        sqlx::query_scalar("SELECT model FROM usage_records WHERE run_id = $1 ORDER BY created_at")
            .bind(r.id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(models, ["small", "m"]);
    // No task was created: the light model's call never ran.
    let created: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks WHERE title = 'Call Bob'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(created, 0);

    // A light model needs a main model.
    let e = routing::set_routes(
        &mut tx,
        ada,
        RouteOwner::User,
        Profile::Balanced,
        &[],
        Some(&(light, "small".into())),
    )
    .await
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Validation);
}
