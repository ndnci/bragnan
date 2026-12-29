#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Choosing a model per message and the performance models for code (ADR-0076), end to end
//! against PostgreSQL and local model servers.

use axum::{Router, body::Body, http::StatusCode, response::Response, routing::post};
use bragnan_agent::events;
use bragnan_agent::executor::execute;
use bragnan_agent::model_choice::{self, Policy};
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::routing::{self, Profile, RouteOwner};
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

fn sse(chunks: &[&str]) -> Response<Body> {
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from(chunks.concat()))
        .unwrap()
}

fn text(words: &str) -> Response<Body> {
    sse(&[
        &format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{words}\"}},\"finish_reason\":\"stop\"}}]}}\n\n"
        ),
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":10}}\n\n",
        "data: [DONE]\n\n",
    ])
}

fn tool_call(name: &str, args: &str) -> Response<Body> {
    let args = args.replace('"', "\\\"");
    sse(&[
        &format!(
            "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{{\"name\":\"{name}\",\"arguments\":\"{args}\"}}}}]}},\"finish_reason\":\"tool_calls\"}}]}}\n\n"
        ),
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":10}}\n\n",
        "data: [DONE]\n\n",
    ])
}

/// `/main`, `/light`, `/picked`, `/perf` answer in words; `/down` always fails; `/coder` asks to
/// run code until it has a tool result, then answers; `/delegating` hands a code sub-task to a
/// helper until it has its result, then answers; `/naming` names topics, renames one when asked for a
/// better title, and answers the rest.
async fn servers() -> String {
    let answered = |body: &str| body.contains("tool_call_id");
    let app = Router::new()
        .route(
            "/main/v1/chat/completions",
            post(|| async { text("From the main model.") }),
        )
        .route(
            "/light/v1/chat/completions",
            post(|| async { text("From the light model.") }),
        )
        .route(
            "/picked/v1/chat/completions",
            post(|| async { text("From the chosen model.") }),
        )
        .route(
            "/perf/v1/chat/completions",
            post(|| async { text("From the performance model.") }),
        )
        .route(
            "/down/v1/chat/completions",
            post(|| async {
                Response::builder()
                    .status(StatusCode::SERVICE_UNAVAILABLE)
                    .body(Body::from("{\"error\":{\"message\":\"overloaded\"}}"))
                    .unwrap()
            }),
        )
        .route(
            "/coder/v1/chat/completions",
            post(move |body: String| async move {
                if answered(&body) {
                    text("From the main model.")
                } else {
                    tool_call("run_code", r#"{"language":"python","code":"print(1)"}"#)
                }
            }),
        )
        .route(
            "/delegating/v1/chat/completions",
            post(move |body: String| async move {
                if answered(&body) {
                    text("Done.")
                } else {
                    tool_call("delegate", r#"{"task":"Write the parser","kind":"code"}"#)
                }
            }),
        )
        .route(
            "/naming/v1/chat/completions",
            post(move |body: String| async move {
                if body.contains("You name the subject") {
                    text("Packing for Lisbon")
                } else if body.contains("better title") && !answered(&body) {
                    tool_call("rename_topic", r#"{"title":"Suitcase"}"#)
                } else {
                    text("Take a raincoat.")
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// An administrator-shared local server (private addresses need that), whose model is `m`.
async fn provider(db: &Db, admin: Scope, base: &str, path: &str) -> Uuid {
    let mut tx = db.scoped(admin).await.unwrap();
    let row = providers::create(
        &mut tx,
        &env(),
        admin,
        Mode::Production,
        NewProvider {
            kind: "openai_compatible".into(),
            label: Some(path.into()),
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

async fn routes(db: &Db, who: Scope, profile: Profile, models: &[Uuid], light: Option<Uuid>) {
    let mut tx = db.scoped(who).await.unwrap();
    let models: Vec<(Uuid, String)> = models.iter().map(|id| (*id, "m".to_string())).collect();
    let light = light.map(|id| (id, "m".to_string()));
    routing::set_routes(&mut tx, who, RouteOwner::User, profile, &models, light.as_ref())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn start(db: &Db, who: Scope, text: &str, model: Option<Uuid>) -> Result<RunJob, bragnan_core::Error> {
    let (run, _) = runs::start(
        db,
        who,
        StartRun {
            text: text.into(),
            model: model.map(|id| (id, "m".to_string())),
            ..Default::default()
        },
    )
    .await?;
    Ok(RunJob {
        run_id: run.id,
        tenant_id: who.tenant_id,
        user_id: who.user_id,
    })
}

async fn execute_job(db: &Db, job: &RunJob) -> runs::Run {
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
        job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let who = Scope {
        tenant_id: job.tenant_id,
        user_id: job.user_id,
    };
    let mut tx = db.scoped(who).await.unwrap();
    runs::get(&mut tx, job.run_id).await.unwrap()
}

async fn run(db: &Db, who: Scope, text: &str, model: Option<Uuid>) -> runs::Run {
    let job = start(db, who, text, model).await.unwrap();
    execute_job(db, &job).await
}

async fn events_of(db: &Db, who: Scope, run: Uuid, kind: &str) -> Vec<serde_json::Value> {
    let mut tx = db.scoped(who).await.unwrap();
    events::list_after(&mut tx, run, 0, 500)
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.kind == kind)
        .map(|e| e.payload)
        .collect()
}

async fn answer(db: &Db, who: Scope, run: &runs::Run) -> String {
    let mut tx = db.scoped(who).await.unwrap();
    runs::messages(&mut tx, run.conversation_id, 50)
        .await
        .unwrap()
        .into_iter()
        .rfind(|m| m.role == "agent")
        .map(|m| m.content)
        .unwrap_or_default()
}

/// The providers each model call of `run` went to, in order.
async fn called(db: &Db, run: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar("SELECT provider_id FROM usage_records WHERE run_id = $1 ORDER BY created_at")
        .bind(run)
        .fetch_all(db.system())
        .await
        .unwrap()
}

async fn set_instance(db: &Db, admin: Scope, mode: &str, models: &[&str]) {
    let mut tx = db.scoped(admin).await.unwrap();
    let policy = Policy::new(mode, models.iter().map(|m| (*m).to_string()).collect()).unwrap();
    model_choice::set_instance_policy(&mut tx, admin, &policy)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn keep(db: &Db, who: Scope, provider: Uuid) {
    let mut tx = db.scoped(who).await.unwrap();
    let ws: Uuid = sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = $1")
        .bind(who.user_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let gate = model_choice::gate(&mut tx, ws).await.unwrap();
    model_choice::set_kept(&mut tx, who, &gate, provider, "m")
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn kept(db: &Db, who: Scope) -> Option<(Uuid, String)> {
    let mut tx = db.scoped(who).await.unwrap();
    let k = model_choice::kept(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    k
}

#[tokio::test]
async fn a_chosen_model_answers_alone_without_light_model_or_fallback() {
    let db = fresh_db().await;
    let base = servers().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let down = provider(&db, ada, &base, "down").await;
    let main = provider(&db, ada, &base, "main").await;
    let light = provider(&db, ada, &base, "light").await;
    let picked = provider(&db, ada, &base, "picked").await;
    routes(&db, ada, Profile::Balanced, &[down, main], Some(light)).await;

    // The profile: the light model takes a simple question.
    let r = run(&db, ada, "What is the capital of Peru?", None).await;
    assert_eq!(answer(&db, ada, &r).await, "From the light model.");
    assert_eq!(r.model_chosen_by, None);

    // Chosen for this message: it answers, the light model is not asked, and the run says who chose.
    let r = run(&db, ada, "What is the capital of Peru?", Some(picked)).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(answer(&db, ada, &r).await, "From the chosen model.");
    assert_eq!(r.model_chosen_by.as_deref(), Some("message"));
    // It is also the one asked which topic this is about: no other model reads the message.
    assert_eq!(called(&db, r.id).await, [picked, picked]);
    let routed = events_of(&db, ada, r.id, "model.routed").await;
    assert_eq!(routed.len(), 1);
    assert_eq!(routed[0]["reason"], "chosen");
    assert_eq!(routed[0]["chosen_by"], "message");

    // A chosen model that fails is not replaced by the profile's backup.
    let r = run(&db, ada, "hello", Some(down)).await;
    assert_eq!(r.status, "failed");
    assert!(called(&db, r.id).await.iter().all(|p| *p == down));
    assert!(events_of(&db, ada, r.id, "model.fallback").await.is_empty());

    // For one message only: the next one follows the profile again (its backup after the failure).
    let r = run(&db, ada, "Send the summary to Anna", None).await;
    assert_eq!(answer(&db, ada, &r).await, "From the main model.");
    assert_eq!(r.model_chosen_by, None);
}

#[tokio::test]
async fn a_kept_choice_applies_until_it_is_no_longer_allowed() {
    let db = fresh_db().await;
    let base = servers().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let main = provider(&db, ada, &base, "main").await;
    let picked = provider(&db, ada, &base, "picked").await;
    routes(&db, ada, Profile::Balanced, &[main], None).await;

    keep(&db, ada, picked).await;
    for _ in 0..2 {
        let r = run(&db, ada, "hello", None).await;
        assert_eq!(answer(&db, ada, &r).await, "From the chosen model.");
        assert_eq!(r.model_chosen_by.as_deref(), Some("kept"));
    }
    // A model sent with the message wins over the kept one.
    let r = run(&db, ada, "hello", Some(main)).await;
    assert_eq!(answer(&db, ada, &r).await, "From the main model.");
    assert_eq!(r.model_chosen_by.as_deref(), Some("message"));

    // Queued, then the administrator turns choosing off: the run says so and the choice goes.
    let job = start(&db, ada, "hello", None).await.unwrap();
    set_instance(&db, ada, "off", &[]).await;
    let r = execute_job(&db, &job).await;
    assert_eq!(r.status, "failed");
    assert_eq!(r.error_code.as_deref(), Some("kept_model_cleared"));
    assert!(called(&db, r.id).await.is_empty());
    assert_eq!(kept(&db, ada).await, None);

    // Kept again under a list that names it, then the list changes: the next message is refused
    // once, saying the choice was removed, and the one after follows the profile.
    set_instance(&db, ada, "list", &["m"]).await;
    keep(&db, ada, picked).await;
    set_instance(&db, ada, "list", &["another"]).await;
    let e = start(&db, ada, "hello", None).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);
    assert_eq!(
        (e.fields[0].field.as_str(), e.fields[0].code.as_str()),
        ("kept_model", "model_not_allowed")
    );
    assert_eq!(kept(&db, ada).await, None);
    let r = run(&db, ada, "hello", None).await;
    assert_eq!(answer(&db, ada, &r).await, "From the main model.");

    // A choice for one message is refused outright, and checked again when the run starts.
    let e = start(&db, ada, "hello", Some(picked)).await.unwrap_err();
    assert_eq!(
        (e.kind, e.fields[0].code.as_str()),
        (ErrorKind::Forbidden, "model_not_allowed")
    );
    set_instance(&db, ada, "all", &[]).await;
    let job = start(&db, ada, "hello", Some(picked)).await.unwrap();
    set_instance(&db, ada, "off", &[]).await;
    let r = execute_job(&db, &job).await;
    assert_eq!(r.error_code.as_deref(), Some("chosen_model_unusable"));
}

#[tokio::test]
async fn writing_code_moves_to_the_performance_models_when_allowed() {
    let db = fresh_db().await;
    let base = servers().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let coder = provider(&db, ada, &base, "coder").await;
    let perf = provider(&db, ada, &base, "perf").await;
    routes(&db, ada, Profile::Balanced, &[coder], None).await;
    routes(&db, ada, Profile::Performance, &[perf], None).await;

    // The main model asks to run code: that turn is asked again of the performance model.
    let r = run(&db, ada, "Compute it with a script", None).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(answer(&db, ada, &r).await, "From the performance model.");
    // The last call gives the new topic its title: the model that answered is asked.
    assert_eq!(called(&db, r.id).await, [coder, perf, perf]);
    assert_eq!(r.performance_reason.as_deref(), Some("writes_code"));
    let routed = events_of(&db, ada, r.id, "model.routed").await;
    assert_eq!(routed.len(), 1);
    assert_eq!(
        (
            routed[0]["tier"].as_str(),
            routed[0]["reason"].as_str(),
            routed[0]["tool"].as_str()
        ),
        (Some("performance"), Some("writes_code"), Some("run_code"))
    );

    // Not when an administrator turned it off: the code call stays with the main model.
    let mut tx = db.scoped(ada).await.unwrap();
    routing::set_code_on_performance(&mut tx, ada, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let r = run(&db, ada, "Compute it with a script", None).await;
    assert_eq!(answer(&db, ada, &r).await, "From the main model.");
    assert_eq!(called(&db, r.id).await, [coder, coder]);
    assert_eq!(r.performance_reason, None);
    let mut tx = db.scoped(ada).await.unwrap();
    routing::set_code_on_performance(&mut tx, ada, true)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Nor for a model the person chose.
    let r = run(&db, ada, "Compute it with a script", Some(coder)).await;
    assert_eq!(called(&db, r.id).await, [coder, coder]);
    assert_eq!(r.performance_reason, None);

    // Only administrators switch it.
    let bob = seed(&db, ada.tenant_id, "bob@example.test", false).await;
    let mut tx = db.scoped(bob).await.unwrap();
    let e = routing::set_code_on_performance(&mut tx, bob, false)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
}

#[tokio::test]
async fn a_helper_for_code_works_on_the_performance_models() {
    let db = fresh_db().await;
    let base = servers().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let delegating = provider(&db, ada, &base, "delegating").await;
    let perf = provider(&db, ada, &base, "perf").await;
    routes(&db, ada, Profile::Balanced, &[delegating], None).await;
    routes(&db, ada, Profile::Performance, &[perf], None).await;

    let r = run(&db, ada, "Write me a parser", None).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(answer(&db, ada, &r).await, "Done.");
    // The main agent stayed on its model; the helper worked on the performance one.
    assert_eq!(called(&db, r.id).await, [delegating, delegating]);
    assert_eq!(r.performance_reason, None);
    let (child, reason): (Uuid, Option<String>) =
        sqlx::query_as("SELECT id, performance_reason FROM runs WHERE parent_run_id = $1")
            .bind(r.id)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("code_helper"));
    assert_eq!(called(&db, child).await, [perf]);
}

async fn title_of(db: &Db, who: Scope, run: &runs::Run) -> String {
    let mut tx = db.scoped(who).await.unwrap();
    let topic = runs::get(&mut tx, run.id).await.unwrap().context_id.unwrap();
    bragnan_memory::contexts::get(&mut tx, topic).await.unwrap().title
}

#[tokio::test]
async fn without_a_light_model_the_one_that_answers_names_the_topic_and_the_assistant_can_rename_it() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let base = servers().await;
    let naming = provider(&db, ada, &base, "naming").await;
    let words = "I would like to know what to pack for Lisbon in the spring with two children";

    routes(&db, ada, Profile::Balanced, &[naming], None).await;
    let run = run(&db, ada, words, None).await;
    assert_eq!(answer(&db, ada, &run).await, "Take a raincoat.");
    assert_eq!(title_of(&db, ada, &run).await, "Packing for Lisbon");

    // Asked for in the topic, the title changes, and its history says who did it.
    let (again, _) = runs::start(
        &db,
        ada,
        StartRun {
            text: "Give this conversation a better title".into(),
            context_id: runs::get(&mut db.scoped(ada).await.unwrap(), run.id)
                .await
                .unwrap()
                .context_id,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let job = RunJob {
        run_id: again.id,
        tenant_id: ada.tenant_id,
        user_id: ada.user_id,
    };
    let again = execute_job(&db, &job).await;
    assert_eq!(again.status, "succeeded");
    assert_eq!(title_of(&db, ada, &run).await, "Suitcase");
    let by: Vec<String> = sqlx::query_scalar(
        "SELECT actor FROM context_events WHERE kind = 'renamed' AND context_id = $1 ORDER BY created_at",
    )
    .bind(again.context_id)
    .fetch_all(db.system())
    .await
    .unwrap();
    assert_eq!(by, ["system", "agent"]);
}

#[tokio::test]
async fn a_model_chosen_for_a_message_names_its_topic_too() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let base = servers().await;
    let (main, light) = (
        provider(&db, ada, &base, "main").await,
        provider(&db, ada, &base, "light").await,
    );
    let naming = provider(&db, ada, &base, "naming").await;
    routes(&db, ada, Profile::Balanced, &[main], Some(light)).await;
    let run = run(
        &db,
        ada,
        "What should we pack for two weeks in Lisbon",
        Some(naming),
    )
    .await;
    assert_eq!(title_of(&db, ada, &run).await, "Packing for Lisbon");
}
