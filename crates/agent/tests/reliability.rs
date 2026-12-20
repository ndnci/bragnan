#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a run does when models fail or when it goes round in circles (ADR-0085), end to end
//! against PostgreSQL and local model servers that follow a script.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::{Router, body::Body, http::StatusCode, response::Response, routing::post};
use bragnan_agent::executor::execute_with_files;
use bragnan_agent::providers::{self, NewProvider, ProviderUpdate};
use bragnan_agent::reliability::Reliability;
use bragnan_agent::routing::{self, Profile, RouteOwner};
use bragnan_agent::tools::Registry;
use bragnan_agent::{events, runs};
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, testing::fresh_db};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

enum Reply {
    Say(&'static str),
    Call(&'static str, Value),
    /// A status, and the seconds in its `Retry-After`.
    Fail(u16, Option<u32>),
}
use Reply::{Call, Fail, Say};

/// What a model answers to its n-th request (from 0), given the request.
type Script = Box<dyn Fn(usize, &Value) -> Reply + Send + Sync>;

#[derive(Clone, Default)]
struct Models {
    scripts: Arc<HashMap<&'static str, Script>>,
    /// The requests each one got.
    asked: Arc<Mutex<HashMap<String, Vec<Value>>>>,
}

impl Models {
    fn hits(&self, name: &str) -> usize {
        self.asked.lock().unwrap().get(name).map_or(0, Vec::len)
    }

    fn request(&self, name: &str, n: usize) -> String {
        self.asked.lock().unwrap()[name][n].to_string()
    }
}

async fn answer(State(models): State<Models>, Path(name): Path<String>, body: String) -> Response<Body> {
    let request: Value = serde_json::from_str(&body).unwrap();
    let n = {
        let mut asked = models.asked.lock().unwrap();
        let of = asked.entry(name.clone()).or_default();
        of.push(request.clone());
        of.len() - 1
    };
    let delta = match models.scripts[name.as_str()](n, &request) {
        Fail(status, wait) => {
            let mut r = Response::builder().status(StatusCode::from_u16(status).unwrap());
            if let Some(s) = wait {
                r = r.header("retry-after", s.to_string());
            }
            return r.body(Body::from(r#"{"error":{"message":"not now"}}"#)).unwrap();
        }
        Say(text) => json!({ "content": text }),
        Call(tool, args) => json!({ "tool_calls": [{ "index": 0, "id": format!("call_{n}"),
            "function": { "name": tool, "arguments": args.to_string() } }] }),
    };
    let chunk = json!({ "choices": [{ "delta": delta, "finish_reason": "stop" }] });
    let usage = json!({ "choices": [], "usage": { "prompt_tokens": 100, "completion_tokens": 10 } });
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from(format!(
            "data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n"
        )))
        .unwrap()
}

struct World {
    db: Db,
    me: Scope,
    models: Models,
    base: String,
}

async fn world(scripts: Vec<(&'static str, Script)>) -> World {
    let models = Models {
        scripts: Arc::new(scripts.into_iter().collect()),
        ..Default::default()
    };
    let app = Router::new()
        .route("/{name}/v1/chat/completions", post(answer))
        .with_state(models.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let db = fresh_db().await;
    let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    World { db, me, models, base }
}

const FIVE: Reliability = Reliability {
    retries: 5,
    failover: true,
    first_wait: Duration::from_millis(1),
};

impl World {
    async fn provider(&self, name: &str) -> Uuid {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let row = providers::create(
            &mut tx,
            &env(),
            self.me,
            Mode::Production,
            NewProvider {
                kind: "openai_compatible".into(),
                label: Some(name.into()),
                base_url: Some(format!("{}/{name}/v1", self.base)),
                api_key: None,
                default_model: Some("m".into()),
                shared: true,
                allow_private: true,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row.id
    }

    async fn routes(&self, profile: Profile, models: &[Uuid]) {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let models: Vec<_> = models.iter().map(|id| (*id, "m".to_string())).collect();
        routing::set_routes(&mut tx, self.me, RouteOwner::User, profile, &models, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn run(&self, text: &str, reliability: Reliability) -> runs::Run {
        let job = run_job(&self.db, self.me, text).await;
        self.execute(&job, reliability, &CancellationToken::new()).await;
        let mut tx = self.db.scoped(self.me).await.unwrap();
        runs::get(&mut tx, job.run_id).await.unwrap()
    }

    async fn execute(&self, job: &runs::RunJob, reliability: Reliability, cancel: &CancellationToken) {
        execute_with_files(
            &self.db,
            &env(),
            Mode::Production,
            &Registry::builtin(),
            &bragnan_agent::memory::Embedders::new(
                env(),
                Mode::Production,
                std::env::temp_dir().join("bragnan-no-models"),
            ),
            None,
            reliability,
            job,
            cancel,
        )
        .await
        .unwrap();
    }

    async fn events(&self, run: Uuid, kind: &str) -> Vec<Value> {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        events::list_after(&mut tx, run, 0, 500)
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.kind == kind)
            .map(|e| e.payload)
            .collect()
    }

    async fn answer(&self, run: &runs::Run) -> String {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        runs::messages(&mut tx, run.conversation_id, 50)
            .await
            .unwrap()
            .into_iter()
            .rfind(|m| m.role == "agent")
            .map(|m| m.content)
            .unwrap_or_default()
    }
}

#[tokio::test]
async fn a_passing_failure_is_tried_again_and_the_run_says_so() {
    let w = world(vec![(
        "busy",
        Box::new(|n, _| match n {
            0 => Fail(500, None),
            1 => Fail(429, Some(0)),
            _ => Say("Here I am."),
        }),
    )])
    .await;
    w.provider("busy").await;
    let r = w.run("hello", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "Here I am.");
    assert_eq!(w.models.hits("busy"), 3);
    let again = w.events(r.id, "model.retry").await;
    assert_eq!(again.len(), 2);
    assert_eq!(
        (&again[1]["attempt"], &again[1]["attempts"], &again[1]["provider"]),
        (&json!(2), &json!(5), &json!("busy"))
    );
    // One step for the whole call, and nothing left held against the budgets.
    assert_eq!(w.events(r.id, "step.created").await.len(), 1);
    let held: i64 = bragnan_db::sqlx::query_scalar("SELECT count(*) FROM budget_reservations")
        .fetch_one(w.db.system())
        .await
        .unwrap();
    assert_eq!(held, 0);
}

#[tokio::test]
async fn the_wait_a_provider_asks_for_is_respected() {
    let w = world(vec![(
        "busy",
        Box::new(|n, _| if n == 0 { Fail(429, Some(1)) } else { Say("ok") }),
    )])
    .await;
    w.provider("busy").await;
    let start = Instant::now();
    let r = w.run("hello", FIVE).await;
    assert_eq!(r.status, "succeeded");
    assert!(start.elapsed() >= Duration::from_secs(1));
}

#[tokio::test]
async fn after_every_attempt_another_provider_takes_over_then_is_asked_first() {
    let w = world(vec![
        ("down", Box::new(|_, _| Fail(503, None))),
        ("other", Box::new(|_, _| Say("From the other one."))),
    ])
    .await;
    let down = w.provider("down").await;
    w.provider("other").await;
    w.routes(Profile::Balanced, &[down]).await;

    let r = w.run("hello", FIVE).await;
    assert_eq!(w.answer(&r).await, "From the other one.");
    assert_eq!(w.models.hits("down"), 6, "the call and five new attempts");
    let fallback = w.events(r.id, "model.fallback").await;
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0]["to_provider"], "other");

    // The next request does not wait for the one that just failed.
    let r = w.run("again", FIVE).await;
    assert_eq!(w.answer(&r).await, "From the other one.");
    assert_eq!(w.models.hits("down"), 6);
    assert_eq!(w.events(r.id, "model.fallback").await.len(), 1, "and says it");
}

#[tokio::test]
async fn a_refused_key_moves_on_at_once() {
    let w = world(vec![
        ("refused", Box::new(|_, _| Fail(401, None))),
        ("other", Box::new(|_, _| Say("From the other one."))),
    ])
    .await;
    let refused = w.provider("refused").await;
    w.provider("other").await;
    w.routes(Profile::Balanced, &[refused]).await;
    let r = w.run("hello", FIVE).await;
    assert_eq!(w.answer(&r).await, "From the other one.");
    assert_eq!(w.models.hits("refused"), 1);
    assert!(w.events(r.id, "model.retry").await.is_empty());
    // A key put right is used by the very next request.
    w.run("again", FIVE).await;
    assert_eq!(w.models.hits("refused"), 2);
}

#[tokio::test]
async fn without_failover_the_failure_is_said() {
    let w = world(vec![
        ("down", Box::new(|_, _| Fail(503, None))),
        ("other", Box::new(|_, _| Say("never"))),
    ])
    .await;
    let down = w.provider("down").await;
    w.provider("other").await;
    w.routes(Profile::Balanced, &[down]).await;
    let r = w
        .run(
            "hello",
            Reliability {
                retries: 2,
                failover: false,
                ..FIVE
            },
        )
        .await;
    assert_eq!(
        (r.status.as_str(), r.error_code.as_deref()),
        ("failed", Some("provider_unavailable"))
    );
    assert_eq!((w.models.hits("down"), w.models.hits("other")), (3, 0));
}

/// The local and private profile never goes on with a provider outside the person's network. The
/// remote one here is local in truth, and only marked as not allowed to be.
#[tokio::test]
async fn private_never_goes_on_with_a_remote_provider() {
    let w = world(vec![
        ("down", Box::new(|_, _| Fail(503, None))),
        ("remote", Box::new(|_, _| Say("never"))),
        ("home", Box::new(|_, _| Say("From home."))),
    ])
    .await;
    let down = w.provider("down").await;
    let remote = w.provider("remote").await;
    bragnan_db::sqlx::query("UPDATE model_providers SET allow_private = false WHERE id = $1")
        .bind(remote)
        .execute(w.db.system())
        .await
        .unwrap();
    w.routes(Profile::LocalPrivate, &[down]).await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    routing::set_user_profile(&mut tx, w.me, Some(Profile::LocalPrivate))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let r = w.run("hello", FIVE).await;
    assert_eq!(r.status, "failed");
    assert!(w.events(r.id, "model.fallback").await.is_empty());
    w.provider("home").await;
    let r = w.run("hello", FIVE).await;
    assert_eq!(w.answer(&r).await, "From home.");
    assert_eq!(w.models.hits("remote"), 0);
}

#[tokio::test]
async fn a_model_chosen_by_hand_goes_on_with_the_profile_s() {
    let w = world(vec![
        ("chosen", Box::new(|_, _| Fail(503, None))),
        ("mine", Box::new(|_, _| Say("From my profile."))),
        ("other", Box::new(|_, _| Say("never"))),
    ])
    .await;
    let chosen = w.provider("chosen").await;
    w.provider("other").await;
    let mine = w.provider("mine").await;
    w.routes(Profile::Balanced, &[mine]).await;
    let ask = async |reliability| {
        let (run, _) = runs::start(
            &w.db,
            w.me,
            runs::StartRun {
                text: "hello".into(),
                model: Some((chosen, "m".into())),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let job = runs::RunJob {
            run_id: run.id,
            tenant_id: w.me.tenant_id,
            user_id: w.me.user_id,
        };
        w.execute(&job, reliability, &CancellationToken::new()).await;
        let mut tx = w.db.scoped(w.me).await.unwrap();
        runs::get(&mut tx, run.id).await.unwrap()
    };
    let r = ask(Reliability {
        failover: false,
        ..FIVE
    })
    .await;
    assert_eq!(r.status, "failed");
    let r = ask(FIVE).await;
    assert_eq!(w.answer(&r).await, "From my profile.");
    assert_eq!(w.events(r.id, "model.fallback").await[0]["to_provider"], "mine");
}

#[tokio::test]
async fn a_run_waiting_to_try_again_can_be_stopped() {
    let w = world(vec![("busy", Box::new(|_, _| Fail(429, Some(20))))]).await;
    w.provider("busy").await;
    let job = run_job(&w.db, w.me, "hello").await;
    let start = Instant::now();
    let never = CancellationToken::new();
    tokio::join!(w.execute(&job, FIVE, &never), async {
        while w.events(job.run_id, "model.retry").await.is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        runs::cancel(&w.db, w.me, job.run_id).await.unwrap();
    });
    assert!(start.elapsed() < Duration::from_secs(10));
    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert_eq!(runs::get(&mut tx, job.run_id).await.unwrap().status, "cancelled");
}

/// A model that lists the tasks again and again, until it is told that it goes round in circles.
fn circling(then: fn(&Value) -> Reply) -> Script {
    Box::new(move |_, request| {
        if request.to_string().contains("going round in circles") {
            then(request)
        } else {
            Call("list_tasks", json!({}))
        }
    })
}

#[tokio::test]
async fn a_run_in_circles_starts_afresh_and_can_finish() {
    let w = world(vec![("m", circling(|_| Say("You have no task.")))]).await;
    w.provider("m").await;
    let r = w.run("what are my tasks?", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "You have no task.");
    assert_eq!(r.stop_reason, None, "it found its way");
    // Made twice, given back once, then the fresh start: the model says it on its fifth turn.
    assert_eq!(w.models.hits("m"), 5);
    assert!(w.models.request("m", 2).contains("You already did exactly this"));
    assert!(w.models.request("m", 3).contains("Not done again"));
    assert!(w.models.request("m", 4).contains("[The same as below.]"));
}

#[tokio::test]
async fn still_stuck_it_asks_with_answers_to_choose_from() {
    let w = world(vec![(
        "m",
        Box::new(|_, request: &Value| {
            if request["tools"][0]["function"]["name"] == "ask_person" {
                Call(
                    "ask_person",
                    json!({ "so_far": "I only find an empty list.", "question": "Where are your tasks?",
                            "choices": ["In the shared space", "Forget it"] }),
                )
            } else {
                Call("list_tasks", json!({}))
            }
        }),
    )])
    .await;
    w.provider("m").await;
    let r = w.run("what are my tasks?", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(r.stop_reason.as_deref(), Some("loop_detected"));
    assert_eq!(
        w.answer(&r).await,
        "I only find an empty list.\n\nWhere are your tasks?\n\n1. In the shared space\n2. Forget it"
    );
    assert_eq!(
        w.events(r.id, "run.choices").await,
        [json!({ "reason": "loop_detected", "choices": ["In the shared space", "Forget it"] })]
    );
}

#[tokio::test]
async fn at_the_limit_of_steps_it_says_where_things_stand_and_can_be_continued() {
    let w = world(vec![(
        "m",
        Box::new(|n, request: &Value| {
            if request["tools"].is_array() {
                Call("remember", json!({ "content": format!("Fact number {n}"), "layer": "semantic", "user_stated": true }))
            } else {
                Say("Twelve facts are kept; the others remain.")
            }
        }),
    )])
    .await;
    w.provider("m").await;
    let r = w.run("remember all of this", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(r.stop_reason.as_deref(), Some("max_steps"));
    assert_eq!(w.answer(&r).await, "Twelve facts are kept; the others remain.");
    assert_eq!(
        w.events(r.id, "run.choices").await,
        [json!({ "reason": "max_steps", "choices": [] })]
    );
}

#[tokio::test]
async fn the_fresh_start_is_on_the_performance_models() {
    let w = world(vec![
        ("small", circling(|_| Say("never"))),
        ("large", Box::new(|_, _| Say("From the large one."))),
    ])
    .await;
    let (small, large) = (w.provider("small").await, w.provider("large").await);
    w.routes(Profile::Balanced, &[small]).await;
    w.routes(Profile::Performance, &[large]).await;
    let r = w.run("what are my tasks?", FIVE).await;
    assert_eq!(w.answer(&r).await, "From the large one.");
    assert_eq!(r.performance_reason.as_deref(), Some("stuck"));
    let routed = w.events(r.id, "model.routed").await;
    assert_eq!(routed.last().unwrap()["reason"], "stuck");
}

#[tokio::test]
async fn a_provider_turned_off_is_not_gone_on_with() {
    let w = world(vec![
        ("down", Box::new(|_, _| Fail(404, None))),
        ("off", Box::new(|_, _| Say("never"))),
    ])
    .await;
    let down = w.provider("down").await;
    let off = w.provider("off").await;
    w.routes(Profile::Balanced, &[down]).await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    providers::update(
        &mut tx,
        &env(),
        w.me,
        off,
        ProviderUpdate {
            enabled: Some(false),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let r = w.run("hello", FIVE).await;
    assert_eq!(r.error_code.as_deref(), Some("provider_model_not_found"));
    assert_eq!((w.models.hits("down"), w.models.hits("off")), (1, 0));
}

#[tokio::test]
async fn a_view_that_cannot_be_drawn_is_written_again_once() {
    const WRONG: &str = "Here.\n\n```view:facts\n{\"items\": [{\"label\": \"Seats\"}]}\n```\n\nSee you.";
    const RIGHT: &str = "```view:facts\n{\"items\": [{\"label\": \"Seats\", \"value\": \"12A\"}]}\n```";
    let w = world(vec![(
        "main",
        Box::new(|n, _| match n {
            0 => Say(WRONG),
            1 => Say(RIGHT),
            2 => Say(WRONG),
            _ => Say("Sorry."),
        }),
    )])
    .await;
    w.provider("main").await;
    let r = w.run("which seats?", FIVE).await;
    assert_eq!(w.answer(&r).await, format!("Here.\n\n{RIGHT}\n\nSee you."));
    assert_eq!(w.models.hits("main"), 2);
    let asked = w.models.request("main", 1);
    assert!(asked.contains("items[0] has no value"), "{asked}");
    assert!(!asked.contains("which seats?"), "only the block is sent again");
    // What was being corrected was never shown as the answer.
    let shown = json!(w.events(r.id, "message.delta").await).to_string();
    assert!(!shown.contains("12A"), "{shown}");

    // No better the second time: the answer stays as it was written.
    let r = w.run("again?", FIVE).await;
    assert_eq!(r.status, "succeeded");
    assert_eq!(w.answer(&r).await, WRONG);
    assert_eq!(w.models.hits("main"), 4);
}
