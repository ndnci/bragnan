#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Health data read by the assistant (ADR-0217): only with models of the person's own network, or with the online ones they
//! allowed, and then without what comes from an iPhone; and nothing of anybody else.

mod common;

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use bragnan_agent::executor::execute_with_files;
use bragnan_agent::feature_requests::Setup;
use bragnan_agent::health_data::{self, Day, Offer, Source, Workout};
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::reliability::Reliability;
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_core::config::Mode;
use bragnan_core::features::On;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use common::{asks_a_title, asks_a_topic, claimed, env, run_job, seed};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// The names of the tools of each call.
type Offered = Arc<Mutex<Vec<Vec<String>>>>;

async fn service(offered: Offered) -> String {
    let models = json!({ "data": [{ "id": "lab/some", "supported_parameters": ["tools"],
                                    "architecture": { "output_modalities": ["text"] } }] });
    let app = Router::new()
        .route("/v1/models", get(move || async move { Json(models) }))
        .route(
            "/v1/chat/completions",
            post(|State(offered): State<Offered>, Json(v): Json<Value>| async move {
                let whole = v.to_string();
                if !asks_a_title(&whole) && !asks_a_topic(&whole) {
                    let tools = v["tools"].as_array().cloned().unwrap_or_default();
                    let names = tools.iter().filter_map(|t| t["function"]["name"].as_str());
                    offered.lock().unwrap().push(names.map(str::to_owned).collect());
                }
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Here it is\"},\"finish_reason\":\"stop\"}]}\n\n\
                         data: [DONE]\n\n",
                    ))
                    .unwrap()
            }),
        )
        .with_state(offered);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/v1/")
}

async fn provider(db: &Db, me: Scope, label: &str) -> Uuid {
    let mut tx = db.scoped(me).await.unwrap();
    let new = NewProvider {
        kind: "openrouter".into(),
        label: Some(label.into()),
        base_url: None,
        api_key: Some("sk-or-0123456789abcdef".to_owned().into()),
        default_model: Some("lab/some".into()),
        shared: true,
        allow_private: false,
        names_app: None,
    };
    let row = providers::create(&mut tx, &env(), me, Mode::Production, new)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    row.id
}

/// Whether the model that answers was offered `read_health`.
async fn offered(db: &Db, me: Scope, seen: &Offered) -> bool {
    let job = run_job(db, me, "How did I sleep this week?").await;
    claimed(db).await;
    let folder = std::env::temp_dir().join("bragnan-no-models");
    execute_with_files(
        db,
        &env(),
        Mode::Production,
        &Registry::builtin().with_setup(Setup {
            // Off until an administrator turns it on.
            switches: On::read(|v| (v == "BRAGNAN_FEATURE_HEALTH_DATA").then(|| "on".into())).unwrap(),
            ..Setup::default()
        }),
        &bragnan_agent::memory::Embedders::new(env(), Mode::Production, folder),
        None,
        // As on a server: another service takes over.
        Reliability::new(0, true),
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    let calls = std::mem::take(&mut *seen.lock().unwrap());
    assert!(!calls.is_empty(), "the model of the test was asked");
    calls.iter().flatten().any(|n| n == "read_health")
}

#[tokio::test]
async fn an_online_model_is_not_offered_it_until_the_person_says_so() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let seen = Offered::default();
    let here = provider(&db, ada, "At home").await;
    // The service of the test is a model of the person's own network.
    sqlx::query("UPDATE model_providers SET base_url = $2, allow_private = true WHERE id = $1")
        .bind(here)
        .bind(service(seen.clone()).await)
        .execute(db.system())
        .await
        .unwrap();
    assert!(offered(&db, ada, &seen).await, "every model is at home");

    // Another one, online, takes over when the first fails: what was read would go to it.
    provider(&db, ada, "Far away").await;
    assert!(!offered(&db, ada, &seen).await);

    sqlx::query("UPDATE users SET preferences = preferences || '{\"health_online\": true}' WHERE id = $1")
        .bind(ada.user_id)
        .execute(db.system())
        .await
        .unwrap();
    assert!(offered(&db, ada, &seen).await);
}

async fn ctx(db: &Db, me: Scope) -> ToolCtx {
    let input = StartRun {
        text: "How did I sleep this week?".into(),
        ..Default::default()
    };
    let run = runs::start(db, me, input).await.unwrap().0.id;
    ToolCtx {
        db: db.clone(),
        scope: me,
        run_id: run,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run}:c"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env(),
        outside: false,
        plain: Default::default(),
    }
}

async fn read(ctx: &ToolCtx, offer: Offer, args: Value) -> String {
    let tools = Registry::builtin().for_health(offer);
    let out = tools.get("read_health").unwrap().call(ctx.clone(), args).await;
    out.unwrap().content
}

fn of(day: &str, steps: i32) -> Day {
    Day {
        day: day.into(),
        steps: Some(steps),
        ..Day::default()
    }
}

#[tokio::test]
async fn it_reads_the_days_of_the_person_alone_and_keeps_an_iphone_at_home() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", true).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let (hers, his) = (ctx(&db, ada).await, ctx(&db, bob).await);
    let may = json!({ "from": "2026-05-01", "to": "2026-05-31" });
    let none = read(&hers, Offer::All, may.clone()).await;
    assert!(none.contains("More, Settings, Health data"), "{none}");

    let mut tx = db.scoped(ada).await.unwrap();
    let mut walked = of("2026-05-04", 8000);
    walked.workouts.push(Workout {
        kind: "hiking".into(),
        minutes: 90,
    });
    health_data::keep(&mut tx, ada, Source::Android, &[walked, of("2026-05-05", 4000)])
        .await
        .unwrap();
    health_data::keep(&mut tx, ada, Source::Apple, &[of("2026-05-06", 1234)])
        .await
        .unwrap();
    // Sent again, without what the phone does not say any more.
    let slept = Day {
        sleep_minutes: Some(430),
        ..of("2026-05-05", 5000)
    };
    health_data::keep(&mut tx, ada, Source::Android, &[slept])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let all = read(&hers, Offer::All, may.clone()).await;
    assert_eq!(
        all,
        "- 2026-05-06: 1234 steps\n- 2026-05-05: 5000 steps; slept 7 h 10\n- 2026-05-04: 8000 steps; hiking 90 min\n"
    );
    let online = read(&hers, Offer::NotApple, may.clone()).await;
    assert!(
        online.contains("8000 steps") && !online.contains("1234"),
        "{online}"
    );
    assert!(online.contains("iPhone"), "what is left out is said: {online}");
    let month = json!({ "from": "2026-05-01", "to": "2026-05-31", "by": "month" });
    let month = read(&hers, Offer::NotApple, month).await;
    assert!(
        month.starts_with("- 2026-05, 2 day(s): 6500 steps a day"),
        "{month}"
    );

    let his = read(&his, Offer::All, may).await;
    assert!(!his.contains("steps"), "{his}");
}
