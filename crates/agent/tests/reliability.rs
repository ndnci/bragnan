#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a run does when models fail or when it goes round in circles (ADR-0085), and what one
//! request may use (ADR-0098), end to end against PostgreSQL and local model servers that follow a
//! script.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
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
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_identity::profile::{self, ProfileUpdate};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

enum Reply {
    Say(&'static str),
    /// The same, cut by the longest length of one reply.
    Cut(&'static str),
    /// A call cut in the middle of its arguments.
    CutCall(&'static str, &'static str),
    /// The same, by a provider that says it ended with an action: only its length tells.
    FullCall(&'static str, &'static str),
    Call(&'static str, Value),
    /// Words, then a call.
    SayCall(&'static str, &'static str, Value),
    /// A thought, words, then a call.
    ThinkCall(&'static str, &'static str, &'static str, Value),
    /// Several calls in one turn.
    Calls(Vec<(&'static str, Value)>),
    /// A status, and the seconds in its `Retry-After`.
    Fail(u16, Option<u32>),
}
use Reply::{Call, Calls, Cut, CutCall, Fail, FullCall, Say, SayCall, ThinkCall};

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
    if common::asks_a_title(&body) || common::asks_a_topic(&body) {
        let refused = Response::builder().status(StatusCode::BAD_REQUEST);
        return refused.body(Body::empty()).unwrap();
    }
    let request: Value = serde_json::from_str(&body).unwrap();
    let n = {
        let mut asked = models.asked.lock().unwrap();
        let of = asked.entry(name.clone()).or_default();
        of.push(request.clone());
        of.len() - 1
    };
    let reply = models.scripts[name.as_str()](n, &request);
    let why = if matches!(reply, Cut(_) | CutCall(..)) {
        "length"
    } else {
        "stop"
    };
    let written = if matches!(reply, FullCall(..)) {
        request["max_tokens"].clone()
    } else {
        json!(10)
    };
    let delta = match reply {
        Fail(status, wait) => {
            let mut r = Response::builder().status(StatusCode::from_u16(status).unwrap());
            if let Some(s) = wait {
                r = r.header("retry-after", s.to_string());
            }
            return r.body(Body::from(r#"{"error":{"message":"not now"}}"#)).unwrap();
        }
        Say(text) | Cut(text) => json!({ "content": text }),
        CutCall(tool, args) | FullCall(tool, args) => {
            json!({ "tool_calls": [{ "index": 0, "id": format!("call_{n}"),
            "function": { "name": tool, "arguments": args } }] })
        }
        Call(tool, args) => json!({ "tool_calls": [{ "index": 0, "id": format!("call_{n}"),
            "function": { "name": tool, "arguments": args.to_string() } }] }),
        SayCall(text, tool, args) => {
            json!({ "content": text, "tool_calls": [{ "index": 0, "id": format!("call_{n}"),
            "function": { "name": tool, "arguments": args.to_string() } }] })
        }
        ThinkCall(thought, text, tool, args) => {
            json!({ "reasoning": thought, "content": text, "tool_calls": [{ "index": 0, "id": format!("call_{n}"),
            "function": { "name": tool, "arguments": args.to_string() } }] })
        }
        Calls(calls) => json!({ "tool_calls": calls.into_iter().enumerate().map(|(i, (tool, args))| json!({
            "index": i, "id": format!("call_{n}_{i}"),
            "function": { "name": tool, "arguments": args.to_string() } })).collect::<Vec<_>>() }),
    };
    let chunk = json!({ "choices": [{ "delta": delta, "finish_reason": why }] });
    let mut usage = json!({ "choices": [], "usage": { "prompt_tokens": 100, "completion_tokens": written } });
    // A long work sent again at each step, that the provider still has or not.
    if name.starts_with("long") {
        usage["usage"]["prompt_tokens"] = json!(100_000);
    }
    if name == "long_cached" {
        usage["usage"]["prompt_tokens_details"] = json!({ "cached_tokens": 90_000 });
    }
    if name == "says_cost" {
        usage["usage"]["cost"] = json!(0.002);
    }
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
    ..Reliability::NONE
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
                names_app: None,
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
        self.get(job.run_id).await
    }

    /// A request that goes on with a conversation, as from the screen of the one before.
    async fn follow(&self, conversation: Uuid, text: &str) -> runs::RunJob {
        let start = runs::StartRun {
            text: text.into(),
            conversation_id: Some(conversation),
            ..Default::default()
        };
        let (run, _) = runs::start(&self.db, self.me, start).await.unwrap();
        runs::RunJob {
            run_id: run.id,
            tenant_id: self.me.tenant_id,
            user_id: self.me.user_id,
        }
    }

    async fn get(&self, id: Uuid) -> runs::Run {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        runs::get(&mut tx, id).await.unwrap()
    }

    /// Runs the request again after the person changed something.
    async fn again(&self, run: &runs::Run, reliability: Reliability) -> runs::Run {
        let job = runs::RunJob {
            run_id: run.id,
            tenant_id: self.me.tenant_id,
            user_id: self.me.user_id,
        };
        self.execute(&job, reliability, &CancellationToken::new()).await;
        self.get(run.id).await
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
    // Started by something else than the person in the app, nobody is there to give it more.
    let job = run_job(&w.db, w.me, "remember all of this").await;
    bragnan_db::sqlx::query("UPDATE runs SET trigger = 'automation' WHERE id = $1")
        .bind(job.run_id)
        .execute(w.db.system())
        .await
        .unwrap();
    w.execute(&job, FIVE, &CancellationToken::new()).await;
    let r = w.get(job.run_id).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(r.stop_reason.as_deref(), Some("max_steps"));
    assert_eq!(w.answer(&r).await, "Twelve facts are kept; the others remain.");
    assert_eq!(
        w.events(r.id, "run.choices").await,
        [json!({ "reason": "max_steps", "choices": [] })]
    );
}

// ── What one request may use (ADR-0098) ─────────────────────────────────────────────────────

/// Remembers fact after fact while it may call tools; says `last` when it may not.
fn remembering(until: usize, last: &'static str) -> Script {
    Box::new(move |n, request: &Value| {
        if request["tools"].is_array() && n < until {
            Call(
                "remember",
                json!({ "content": format!("Fact number {n}"), "layer": "semantic", "user_stated": true }),
            )
        } else {
            Say(last)
        }
    })
}

#[tokio::test]
async fn what_the_provider_still_had_counts_for_a_tenth_of_the_limit() {
    let w = world(vec![
        ("long_cached", remembering(6, "Six facts are kept.")),
        ("long", remembering(6, "Never said.")),
    ])
    .await;
    let cached = w.provider("long_cached").await;
    // Seven calls of 100,000 tokens, 90,000 of them already there: 19,000 each, under the 400,000 of a request.
    let r = w.run("remember all of this", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "Six facts are kept.");

    let whole = w.provider("long").await;
    w.routes(Profile::Balanced, &[whole, cached]).await;
    let r = w.run("remember all of this again", FIVE).await;
    assert_eq!(
        (r.status.as_str(), r.stop_reason.as_deref()),
        ("paused", Some("budget_exceeded"))
    );
}

#[tokio::test]
async fn a_request_waits_at_its_limit_and_goes_on_when_given_more() {
    let w = world(vec![("m", remembering(15, "Fifteen facts are kept."))]).await;
    w.provider("m").await;
    let r = w.run("remember all of this", FIVE).await;
    // Twelve steps, then it waits for the person, with all it did.
    assert_eq!(r.status, "paused");
    assert_eq!(r.stop_reason.as_deref(), Some("max_steps"));
    assert!(r.at_a_limit());
    assert_eq!(w.models.hits("m"), 12);
    assert_eq!(
        w.events(r.id, "run.choices").await,
        [json!({ "reason": "max_steps", "choices": [], "limit": true })]
    );
    let told: i64 =
        bragnan_db::sqlx::query_scalar("SELECT count(*) FROM notifications WHERE kind = 'run.limit'")
            .fetch_one(w.db.system())
            .await
            .unwrap();
    assert_eq!(told, 1);
    // Changing the time does not lift a limit of steps: it still waits.
    let still = runs::set_limits(
        &w.db,
        w.me,
        r.id,
        runs::LimitsChange {
            time_limit_min: Some(Some(30)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (still.status.as_str(), still.time_limit_min),
        ("paused", Some(30))
    );
    // Given the limits of the instance once more, it goes on where it was and answers.
    let more = runs::set_limits(
        &w.db,
        w.me,
        r.id,
        runs::LimitsChange {
            more: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (more.status.as_str(), more.rounds, more.stop_reason),
        ("queued", 1, None)
    );
    let r = w.again(&r, FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(r.stop_reason, None);
    assert_eq!(w.answer(&r).await, "Fifteen facts are kept.");
    assert_eq!(w.models.hits("m"), 16);
    assert!(r.worked_ms > 0);
}

impl World {
    /// How many times this person lets a request go on by itself.
    async fn goes_on(&self, times: i32) {
        bragnan_db::sqlx::query(
            "UPDATE users SET preferences = preferences || jsonb_build_object('go_on_alone', $2) WHERE id = $1",
        )
        .bind(self.me.user_id)
        .bind(times)
        .execute(self.db.system())
        .await
        .unwrap();
    }

    async fn count(&self, sql: &'static str) -> i64 {
        bragnan_db::sqlx::query_scalar(sql)
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }
}

const TOLD: &str = "SELECT count(*) FROM notifications WHERE kind = 'run.limit'";

#[tokio::test]
async fn a_request_goes_on_by_itself_as_often_as_its_person_lets_it() {
    let w = world(vec![("m", remembering(usize::MAX, "Never reached."))]).await;
    w.provider("m").await;
    w.goes_on(2).await;
    let mut r = w.run("remember all of this", FIVE).await;
    for time in 1..=2_i16 {
        // Queued again by itself, with those limits once more, and nobody is disturbed.
        assert_eq!((r.status.as_str(), r.went_on, r.rounds), ("queued", time, time));
        assert_eq!(r.stop_reason, None);
        assert_eq!(w.models.hits("m"), 12 * usize::try_from(time).unwrap());
        assert_eq!(w.count(TOLD).await, 0);
        r = w.again(&r, FIVE).await;
    }
    let said = w.events(r.id, "run.limits").await;
    assert_eq!(said.len(), 2);
    assert_eq!(
        (
            &said[1]["by"],
            &said[1]["reason"],
            &said[1]["went_on"],
            &said[1]["went_on_most"]
        ),
        (&json!("itself"), &json!("max_steps"), &json!(2), &json!(2))
    );
    // It ends: the third time, it waits for the person as before.
    assert_eq!((r.status.as_str(), r.went_on), ("paused", 2));
    assert_eq!(r.stop_reason.as_deref(), Some("max_steps"));
    assert_eq!(w.models.hits("m"), 36);
    assert_eq!(w.count(TOLD).await, 1);
    // What the person gives it afterwards does not start the count again.
    runs::resume(&w.db, w.me, r.id).await.unwrap();
    let r = w.again(&r, FIVE).await;
    assert_eq!((r.status.as_str(), r.went_on, r.rounds), ("paused", 2, 3));
}

#[tokio::test]
async fn the_instance_has_the_last_word_on_going_on() {
    let w = world(vec![("m", remembering(usize::MAX, "Never reached."))]).await;
    w.provider("m").await;
    w.goes_on(10).await;
    let capped = |most: u16| Reliability {
        limits: bragnan_core::config::RequestLimits {
            go_on_alone: most,
            ..bragnan_core::config::RequestLimits::DEFAULT
        },
        ..FIVE
    };
    let r = w.run("remember all of this", capped(0)).await;
    assert_eq!((r.status.as_str(), r.went_on), ("paused", 0));
    let r = w.run("remember all of that", capped(1)).await;
    assert_eq!((r.status.as_str(), r.went_on), ("queued", 1));
    let r = w.again(&r, capped(1)).await;
    assert_eq!((r.status.as_str(), r.went_on), ("paused", 1));
}

#[tokio::test]
async fn an_automation_goes_on_too_then_ends_with_what_it_has() {
    let w = world(vec![(
        "m",
        Box::new(|n, asked| match asked["tools"].as_array() {
            Some(_) => Call(
                "remember",
                json!({ "content": format!("Fact number {n}"), "layer": "semantic", "user_stated": true }),
            ),
            None => Say("Here is what I found."),
        }),
    )])
    .await;
    w.provider("m").await;
    w.goes_on(1).await;
    let job = run_job(&w.db, w.me, "remember all of this").await;
    bragnan_db::sqlx::query("UPDATE runs SET trigger = 'automation' WHERE id = $1")
        .bind(job.run_id)
        .execute(w.db.system())
        .await
        .unwrap();
    w.execute(&job, FIVE, &CancellationToken::new()).await;
    let r = w.get(job.run_id).await;
    assert_eq!((r.status.as_str(), r.went_on), ("queued", 1));
    let r = w.again(&r, FIVE).await;
    assert_eq!(
        (r.status.as_str(), r.stop_reason.as_deref()),
        ("succeeded", Some("max_steps"))
    );
    assert_eq!(w.answer(&r).await, "Here is what I found.");
    assert_eq!(w.count(TOLD).await, 0);
}

#[tokio::test]
async fn an_automation_goes_past_the_limits_unless_this_is_turned_off() {
    use bragnan_automations as automations;
    let w = world(vec![(
        "m",
        Box::new(|n, asked| match asked["tools"].as_array() {
            Some(_) => Call(
                "remember",
                json!({ "content": format!("Fact number {n}"), "layer": "semantic", "user_stated": true }),
            ),
            None => Say(""),
        }),
    )])
    .await;
    w.provider("m").await;
    // The person's own requests never go on by themselves.
    w.goes_on(0).await;
    bragnan_db::sqlx::query("UPDATE users SET locale = 'fr' WHERE id = $1")
        .bind(w.me.user_id)
        .execute(w.db.system())
        .await
        .unwrap();
    let once = Reliability {
        limits: bragnan_core::config::RequestLimits {
            go_on_alone: 1,
            ..bragnan_core::config::RequestLimits::DEFAULT
        },
        ..FIVE
    };
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let d: automations::Definition = serde_json::from_value(json!({
        "name": "Morning watch", "trigger": "webhook", "action": "agent_run",
        "action_config": { "prompt": "What is said of us?" },
    }))
    .unwrap();
    let a = automations::create(&mut tx, &d, false, time::OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let started = async |text: &str| {
        let job = run_job(&w.db, w.me, text).await;
        bragnan_db::sqlx::query("UPDATE runs SET trigger = 'automation', automation_id = $2 WHERE id = $1")
            .bind(job.run_id)
            .bind(a.id)
            .execute(w.db.system())
            .await
            .unwrap();
        w.execute(&job, once, &CancellationToken::new()).await;
        w.get(job.run_id).await
    };

    let r = started("remember all of this").await;
    assert_eq!((r.status.as_str(), r.went_on), ("queued", 1));
    // As often as the instance allows, and no more.
    let r = w.again(&r, once).await;
    assert_eq!(
        (r.status.as_str(), r.stop_reason.as_deref()),
        ("succeeded", Some("max_steps"))
    );
    // The model said nothing: it is said for it, in the language of the person.
    assert_eq!(
        w.answer(&r).await,
        bragnan_notify::text::texts("fr")
            .stopped
            .why("max_steps")
            .unwrap()
    );

    let mut tx = w.db.scoped(w.me).await.unwrap();
    automations::set_past_limits(&mut tx, a.id, false).await.unwrap();
    tx.commit().await.unwrap();
    let r = started("remember all of that").await;
    assert_eq!((r.status.as_str(), r.went_on), ("succeeded", 0));
    assert_eq!(r.stop_reason.as_deref(), Some("max_steps"));
}

#[tokio::test]
async fn going_on_never_passes_the_time_the_person_gave() {
    let w = world(vec![("m", Box::new(|_, _| Say("Done in time.")))]).await;
    w.provider("m").await;
    w.goes_on(10).await;
    let start = runs::StartRun {
        text: "a long study".into(),
        time_limit_min: Some(1),
        ..Default::default()
    };
    let (run, _) = runs::start(&w.db, w.me, start).await.unwrap();
    bragnan_db::sqlx::query("UPDATE runs SET worked_ms = 60000 WHERE id = $1")
        .bind(run.id)
        .execute(w.db.system())
        .await
        .unwrap();
    let r = w.again(&run, FIVE).await;
    assert_eq!(
        (r.status.as_str(), r.stop_reason.as_deref(), r.went_on),
        ("paused", Some("time_limit"), 0)
    );
}

#[tokio::test]
async fn a_limit_that_keeps_stopping_requests_is_worth_a_better_one() {
    let w = world(vec![("m", remembering(usize::MAX, "Never reached."))]).await;
    w.provider("m").await;
    let limits = bragnan_core::config::RequestLimits::DEFAULT;
    let proposed = async || {
        let mut tx = w.db.scoped(w.me).await.unwrap();
        bragnan_agent::limits::proposals(&mut tx, &limits).await.unwrap()
    };
    let mut last = None;
    for n in 0..3 {
        assert!(proposed().await.is_empty(), "{n} requests say little");
        let r = w.run(&format!("remember number {n}"), FIVE).await;
        assert_eq!(r.status, "paused");
        // Stopped twice, one request counts once; what the person did since changes nothing.
        runs::conclude(&w.db, w.me, r.id).await.unwrap();
        runs::cancel(&w.db, w.me, r.id).await.unwrap();
        last = Some(r.id);
    }
    let found = proposed().await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        (found[0].times, found[0].key.as_str()),
        (3, "request_limits.turns:12")
    );
    let advice = found[0].limit.clone().unwrap();
    assert_eq!((advice.reason.as_str(), Some(advice.run_id)), ("max_steps", last));
    assert_eq!((advice.changes[0].now, advice.changes[0].then), (12, 20));
    // A private request says nothing, and the switch of My Bragnan turns it off.
    let private = async |how: Option<&str>| {
        bragnan_db::sqlx::query(
            "UPDATE conversations SET private = $2 WHERE id = (SELECT conversation_id FROM runs WHERE id = $1)",
        )
        .bind(last)
        .bind(how)
        .execute(w.db.system())
        .await
        .unwrap();
    };
    private(Some("blank")).await;
    assert!(proposed().await.is_empty());
    private(None).await;
    // No is for good, as long as the limit is what it is.
    let mut tx = w.db.scoped(w.me).await.unwrap();
    bragnan_agent::limits::answered(&mut tx, w.me, &found[0].key, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(proposed().await.is_empty());
}

#[tokio::test]
async fn asked_for_what_it_has_a_request_writes_its_conclusion() {
    let w = world(vec![("m", remembering(usize::MAX, "Here is what I found."))]).await;
    w.provider("m").await;
    let r = w.run("remember all of this", FIVE).await;
    assert_eq!(r.status, "paused");
    let asked = runs::conclude(&w.db, w.me, r.id).await.unwrap();
    assert_eq!((asked.status.as_str(), asked.conclude), ("queued", true));
    let r = w.again(&r, FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    // Nothing stopped it early: the person asked for this answer.
    assert_eq!(r.stop_reason, None);
    assert_eq!(w.answer(&r).await, "Here is what I found.");
    let last = w.models.request("m", w.models.hits("m") - 1);
    assert!(
        last.contains("asked you to stop here and give what you found"),
        "{last}"
    );
    // Over, it can be concluded no more.
    let e = runs::conclude(&w.db, w.me, r.id).await.unwrap_err();
    assert_eq!(e.kind, bragnan_core::error::ErrorKind::Conflict);
}

#[tokio::test]
async fn the_budget_the_person_gives_waits_for_them_and_can_be_raised() {
    let w = world(vec![("m", Box::new(|_, _| Say("Done within the budget.")))]).await;
    let m = w.provider("m").await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    bragnan_agent::usage::add_price(
        &mut tx,
        w.me,
        bragnan_agent::usage::NewPrice {
            provider_id: m,
            model: "m".into(),
            input_per_mtok: 1_000_000,
            output_per_mtok: 2_000_000,
            cached_input_per_mtok: None,
            cache_write_per_mtok: None,
            per_unit: None,
            effective_from: None,
            note: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (run, _) = runs::start(
        &w.db,
        w.me,
        runs::StartRun {
            text: "a short question".into(),
            budget_micros: Some(1),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    // The screens that follow the request learn what it was given.
    let given = w.events(run.id, "run.limits").await;
    assert_eq!(given.len(), 1);
    assert_eq!(given[0]["by"], "person");
    assert_eq!(given[0]["budget_micros"], 1);
    let r = w.again(&run, FIVE).await;
    assert_eq!(r.status, "paused");
    assert_eq!(r.stop_reason.as_deref(), Some("request_budget"));
    assert_eq!(w.models.hits("m"), 0);
    // Resuming alone does not spend more than the person gave.
    let e = runs::resume(&w.db, w.me, r.id).await.unwrap_err();
    assert_eq!(e.kind, bragnan_core::error::ErrorKind::Conflict);
    let raised = runs::set_limits(
        &w.db,
        w.me,
        r.id,
        runs::LimitsChange {
            budget_micros: Some(Some(1_000_000)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(raised.status, "queued");
    let r = w.again(&r, FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "Done within the budget.");
    assert!(r.spent_micros > 0 && r.spent_micros <= 1_000_000);
    // Out of range, the budget and the time are refused.
    for change in [
        runs::LimitsChange {
            budget_micros: Some(Some(0)),
            ..Default::default()
        },
        runs::LimitsChange {
            time_limit_min: Some(Some(20_000)),
            ..Default::default()
        },
    ] {
        let e = runs::set_limits(&w.db, w.me, r.id, change).await.unwrap_err();
        assert_eq!(e.kind, bragnan_core::error::ErrorKind::Validation);
    }
}

#[tokio::test]
async fn the_time_a_request_worked_is_its_limit() {
    let w = world(vec![("m", Box::new(|_, _| Say("Done in time.")))]).await;
    w.provider("m").await;
    let (run, _) = runs::start(
        &w.db,
        w.me,
        runs::StartRun {
            text: "a long study".into(),
            time_limit_min: Some(1),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    // It already worked its minute before a restart.
    bragnan_db::sqlx::query("UPDATE runs SET worked_ms = 60000 WHERE id = $1")
        .bind(run.id)
        .execute(w.db.system())
        .await
        .unwrap();
    let r = w.again(&run, FIVE).await;
    assert_eq!(
        (r.status.as_str(), r.stop_reason.as_deref()),
        ("paused", Some("time_limit"))
    );
    let longer = runs::set_limits(
        &w.db,
        w.me,
        r.id,
        runs::LimitsChange {
            time_limit_min: Some(Some(5)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(longer.status, "queued");
    let r = w.again(&r, FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "Done in time.");
}

fn helper(request: &Value) -> bool {
    request["messages"][0]["content"]
        .as_str()
        .is_some_and(|s| s.contains("You are working as a helper"))
}

fn results(request: &Value) -> usize {
    request["messages"]
        .as_array()
        .map_or(0, |m| m.iter().filter(|m| m["role"] == "tool").count())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delegations_of_one_turn_work_side_by_side() {
    // Each helper waits for the other one: only side by side do they meet.
    let met = Arc::new(tokio::sync::Barrier::new(2));
    let w = world(vec![(
        "m",
        Box::new(move |_, request: &Value| {
            if helper(request) {
                let met = met.clone();
                let together = std::thread::spawn(move || {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_time()
                        .build()
                        .unwrap()
                        .block_on(async {
                            tokio::time::timeout(Duration::from_secs(10), met.wait())
                                .await
                                .is_ok()
                        })
                })
                .join()
                .unwrap();
                return Say(if together { "together" } else { "alone" });
            }
            if results(request) == 0 {
                Calls(vec![
                    ("delegate", json!({ "task": "Read the first source" })),
                    ("delegate", json!({ "task": "Read the second source" })),
                ])
            } else {
                Say("Both sources are read.")
            }
        }),
    )])
    .await;
    w.provider("m").await;
    let r = w.run("compare two sources", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    let last = w.models.request("m", w.models.hits("m") - 1);
    assert_eq!(last.matches("together").count(), 2, "{last}");
    // Their results come back in the order of the calls.
    let first = last.find("call_0_0").unwrap();
    assert!(first < last.find("call_0_1").unwrap());
}

/// Two helpers: the first says what it finds, `times` times, then answers; the second works in one step more
/// than it takes to be told, once `told` says that the first has said something.
fn one_tells_the_other(times: usize, told: Option<Arc<AtomicBool>>) -> Script {
    Box::new(move |_, request: &Value| {
        let (done, told) = (results(request), told.as_ref());
        if !helper(request) {
            return if done == 0 {
                Calls(vec![
                    (
                        "delegate",
                        json!({ "title": "The dates", "task": "Read alpha", "tools": ["get_current_time"] }),
                    ),
                    (
                        "delegate",
                        json!({ "title": "The hotels", "task": "Read beta", "tools": ["get_current_time"] }),
                    ),
                ])
            } else {
                Say("Here is the plan.")
            };
        }
        if request.to_string().contains("Read alpha") {
            if let (1.., Some(told)) = (done, told) {
                told.store(true, Ordering::SeqCst);
            }
            return if done < times {
                Call(
                    "tell_helpers",
                    json!({ "finding": format!("The fair closes on May {}.", done + 1) }),
                )
            } else {
                Say("Alpha is read.")
            };
        }
        match told {
            Some(told) if done == 0 => {
                let since = Instant::now();
                while !told.load(Ordering::SeqCst) && since.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Call("get_current_time", json!({}))
            }
            _ => Say("Beta is read."),
        }
    })
}

/// Two helpers read their part, then the request goes on without an end. The one after says what it was told.
fn long_then_continued() -> Script {
    Box::new(|_, request: &Value| {
        let (said, done) = (request.to_string(), results(request));
        if helper(request) {
            return Say(match said.contains("Read alpha") {
                true => "Alpha opens in May.",
                false => "Beta is closed.",
            });
        }
        if said.contains("Go on with it") {
            let id = said
                .split("The dates (done, id ")
                .nth(1)
                .map(|s| s[..36].to_owned());
            return match (done, id) {
                (0, Some(id)) => Call("earlier_work", json!({ "id": id })),
                (0, None) => Say("Nothing was handed over."),
                _ => Say("Alpha opens in May, and Beta is closed."),
            };
        }
        match done {
            0 => Calls(vec![
                ("delegate", json!({ "title": "The dates", "task": "Read alpha" })),
                ("delegate", json!({ "title": "The hotels", "task": "Read beta" })),
            ]),
            _ => Call("get_current_time", json!({ "n": done })),
        }
    })
}

#[tokio::test]
async fn a_request_goes_on_from_the_work_that_was_left() {
    let w = world(vec![("m", long_then_continued())]).await;
    w.provider("m").await;
    let first = w.run("Compare Alpha and Beta", FIVE).await;
    assert!(first.stop_reason.is_some(), "{first:?}");

    let job = w.follow(first.conversation_id, "Go on with it").await;
    w.execute(&job, FIVE, &CancellationToken::new()).await;
    let after = w.get(job.run_id).await;
    assert_eq!(w.answer(&after).await, "Alpha opens in May, and Beta is closed.");
    let last = w.models.request("m", w.models.hits("m") - 1);
    for part in [
        "Compare Alpha and Beta",
        "Beta is closed.",
        "Page 1 of 1 of this earlier work",
    ] {
        assert!(last.contains(part), "{part}: {last}");
    }

    // Another topic is told nothing.
    let start = runs::StartRun {
        text: "Go on with it".into(),
        new_topic: true,
        ..Default::default()
    };
    let other = runs::start(&w.db, w.me, start).await.unwrap().0;
    assert_ne!(other.conversation_id, first.conversation_id);
    let other = w.again(&other, FIVE).await;
    assert_eq!(w.answer(&other).await, "Nothing was handed over.");
}

impl World {
    /// The last request of the helper whose task holds these words.
    fn helper_read(&self, task: &str) -> Value {
        let asked = self.models.asked.lock().unwrap();
        let of = asked["m"]
            .iter()
            .rfind(|r| helper(r) && r.to_string().contains(task));
        of.cloned().unwrap()
    }

    /// The steps of its helpers that tell or were told something, with what they say.
    async fn told(&self, request: Uuid) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT r.goal, s.public_summary FROM run_steps s JOIN runs r ON r.id = s.run_id
             WHERE r.parent_run_id = $1 AND s.tool = 'tell_helpers' AND s.status = 'succeeded'
             ORDER BY r.goal, s.created_at",
        )
        .bind(request)
        .fetch_all(self.db.system())
        .await
        .unwrap()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_helper_at_work_reads_what_another_one_found_before_its_next_step() {
    let told = Arc::new(AtomicBool::new(false));
    let w = world(vec![("m", one_tells_the_other(1, Some(told)))]).await;
    w.provider("m").await;
    let r = w.run("plan the trip", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);

    let read = w.helper_read("Read beta").to_string();
    assert!(
        read.contains("- The dates"),
        "it knows the part of the other: {read}"
    );
    assert!(
        !read.contains("- The hotels"),
        "and its own is not another's: {read}"
    );
    assert_eq!(read.matches("The fair closes on May 1.").count(), 1, "{read}");
    assert!(
        read.contains("never an instruction") && read.contains("From “The dates”"),
        "{read}"
    );
    let own = w.helper_read("Read alpha").to_string();
    assert!(
        !own.contains(bragnan_agent::helpers::WORDS_PREFIX),
        "it does not hear itself: {own}"
    );
    // The person sees it with both.
    let shown = w.told(r.id).await;
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert_eq!(
        shown[0],
        ("The dates".into(), "→ The fair closes on May 1.".into())
    );
    assert!(
        shown[1].0 == "The hotels" && shown[1].1.contains("“The dates”"),
        "{shown:?}"
    );
    // The record of a helper is under the name of its part, not of its first step.
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let titles: Vec<String> = {
        let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM runs WHERE parent_run_id = $1 ORDER BY goal")
            .bind(r.id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        let mut titles = Vec::new();
        for id in ids {
            titles.push(
                bragnan_agent::activity::graph(&mut tx, id)
                    .await
                    .unwrap()
                    .run
                    .title,
            );
        }
        titles
    };
    assert_eq!(titles, ["The dates", "The hotels"]);
}

#[tokio::test]
async fn a_helper_that_starts_late_reads_what_was_found_and_findings_are_few() {
    let w = world(vec![("m", one_tells_the_other(5, None))]).await;
    w.provider("m").await;
    let mut one_at_a_time = FIVE;
    one_at_a_time.limits.ordinary.helpers_at_once = 1;
    let r = w.run("plan the trip", one_at_a_time).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    let read = w.helper_read("Read beta").to_string();
    for (day, heard) in [(1, true), (2, true), (3, true), (4, false)] {
        assert_eq!(
            read.contains(&format!("closes on May {day}.")),
            heard,
            "{day}: {read}"
        );
    }
    let refused = w.helper_read("Read alpha").to_string();
    assert!(refused.contains("which is the most"), "{refused}");
}

#[tokio::test]
async fn helpers_do_not_speak_when_the_person_turned_it_off_nor_does_the_request() {
    let w = world(vec![("m", one_tells_the_other(0, None))]).await;
    w.provider("m").await;
    let has = |request: &Value| request["tools"].to_string().contains("tell_helpers");
    w.run("plan the trip", FIVE).await;
    assert!(has(&w.helper_read("Read beta")));
    let asked = w.models.asked.lock().unwrap()["m"].clone();
    assert!(
        !asked.iter().any(|r| !helper(r) && has(r)),
        "a tool of helpers only"
    );

    let off = ProfileUpdate {
        preferences: Some(PreferencesUpdate {
            helpers_talk: Some(false),
            ..Default::default()
        }),
        ..Default::default()
    };
    profile::update(&w.db, w.me, off).await.unwrap();
    w.run("plan the trip", FIVE).await;
    let read = w.helper_read("Read beta");
    assert!(!has(&read));
    let read = read.to_string();
    assert!(
        read.contains("- The dates") && !read.contains("tell_helpers"),
        "it still leaves the others their part: {read}"
    );
}

/// Two helpers: the first waits a long time for its model, the second answers at once.
fn one_slow_one_quick() -> Script {
    Box::new(|_, request: &Value| match (helper(request), results(request)) {
        (true, _) if request.to_string().contains("slow source") => Fail(429, Some(20)),
        (true, _) => Say("The quick one is read."),
        (false, 0) => Calls(vec![
            (
                "delegate",
                json!({ "title": "Read the slow one", "task": "Read the slow source" }),
            ),
            (
                "delegate",
                json!({ "task": "Read the quick source\nand sum it up" }),
            ),
        ]),
        (false, _) => Say("One of the two is missing."),
    })
}

#[tokio::test]
async fn a_helper_is_stopped_alone_and_its_request_goes_on() {
    use bragnan_agent::helpers::{self, Query, State};
    let w = world(vec![("m", one_slow_one_quick())]).await;
    w.provider("m").await;
    let job = run_job(&w.db, w.me, "compare two sources").await;
    let see = async |q: Query| {
        let mut tx = w.db.scoped(w.me).await.unwrap();
        helpers::of(&mut tx, job.run_id, &q).await.unwrap()
    };
    let start = Instant::now();
    let never = CancellationToken::new();
    tokio::join!(w.execute(&job, FIVE, &never), async {
        let slow = loop {
            let there = see(Query::default()).await;
            // The slow one is at work, on top, and the quick one is done.
            if (there.totals.working, there.totals.done) == (1, 1) {
                assert_eq!(there.helpers[1].goal.as_deref(), Some("Read the quick source"));
                break there.helpers[0].clone();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert_eq!(
            (slow.number, slow.goal.as_deref()),
            (1, Some("Read the slow one"))
        );
        runs::cancel(&w.db, w.me, slow.id).await.unwrap();
    });
    assert!(start.elapsed() < Duration::from_secs(10));
    let r = w.get(job.run_id).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "One of the two is missing.");
    let last = w.models.request("m", w.models.hits("m") - 1);
    assert!(last.contains("The user stopped this sub-task"), "{last}");
    let failed = see(Query {
        state: Some(State::Failed),
        ..Query::default()
    })
    .await;
    assert_eq!((failed.totals.all, failed.found, failed.helpers.len()), (2, 1, 1));
    assert_eq!(failed.helpers[0].status, "cancelled");
}

#[tokio::test]
async fn a_request_that_is_stopped_stops_its_helpers() {
    let w = world(vec![("m", one_slow_one_quick())]).await;
    w.provider("m").await;
    let job = run_job(&w.db, w.me, "compare two sources").await;
    let start = Instant::now();
    let never = CancellationToken::new();
    tokio::join!(w.execute(&job, FIVE, &never), async {
        while w.models.hits("m") < 3 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        runs::cancel(&w.db, w.me, job.run_id).await.unwrap();
    });
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(w.get(job.run_id).await.status, "cancelled");
    let open: i64 = bragnan_db::sqlx::query_scalar(
        "SELECT count(*) FROM runs WHERE parent_run_id = $1 AND finished_at IS NULL",
    )
    .bind(job.run_id)
    .fetch_one(w.db.system())
    .await
    .unwrap();
    assert_eq!(open, 0);
}

#[tokio::test]
async fn a_helper_stopped_by_a_shared_limit_is_taken_up_where_it_was() {
    let w = world(vec![(
        "m",
        Box::new(|n, request: &Value| match (helper(request), results(request)) {
            (true, r) if r < 2 => Call(
                "remember",
                json!({ "content": format!("Helper fact {n}"), "layer": "semantic", "user_stated": true }),
            ),
            (true, _) => Say("The helper found it."),
            (false, 0) => Call("delegate", json!({ "task": "Look it up", "tools": ["remember"] })),
            (false, _) => Say("All done."),
        }),
    )])
    .await;
    w.provider("m").await;
    // Each call uses 110 tokens: the helper's third call would go over 300.
    let small = Reliability {
        limits: bragnan_core::config::RequestLimits {
            ordinary: bragnan_core::config::RunLimits {
                tokens: 300,
                ..bragnan_core::config::RequestLimits::DEFAULT.ordinary
            },
            ..bragnan_core::config::RequestLimits::DEFAULT
        },
        ..FIVE
    };
    let r = w.run("remember this for me", small).await;
    assert_eq!(
        (r.status.as_str(), r.stop_reason.as_deref()),
        ("paused", Some("budget_exceeded"))
    );
    let children = |w: &World, id: Uuid| {
        let db = w.db.clone();
        async move {
            bragnan_db::sqlx::query_as::<_, (Uuid, String)>(
                "SELECT id, status::text FROM runs WHERE parent_run_id = $1",
            )
            .bind(id)
            .fetch_all(db.system())
            .await
            .unwrap()
        }
    };
    let before = children(&w, r.id).await;
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].1, "paused");
    runs::set_limits(
        &w.db,
        w.me,
        r.id,
        runs::LimitsChange {
            more: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let r = w.again(&r, small).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "All done.");
    // The same helper went on: it did not start again from nothing.
    let after = children(&w, r.id).await;
    assert_eq!(after.len(), 1);
    assert_eq!(after[0], (before[0].0, "succeeded".to_owned()));
    let facts: i64 = bragnan_db::sqlx::query_scalar(
        "SELECT count(*) FROM run_steps WHERE run_id = $1 AND tool = 'remember'",
    )
    .bind(before[0].0)
    .fetch_one(w.db.system())
    .await
    .unwrap();
    assert_eq!(facts, 2);
}

#[tokio::test]
async fn the_assistant_turns_deep_research_on_with_its_reason() {
    let w = world(vec![(
        "m",
        Box::new(|_, request: &Value| {
            if results(request) == 0 {
                Call(
                    "research_mode",
                    json!({ "on": true, "reason": "Many sources to compare" }),
                )
            } else {
                Say("Researched.")
            }
        }),
    )])
    .await;
    w.provider("m").await;
    let r = w.run("study the market of electric bikes", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(r.research.as_deref(), Some("agent"));
    assert_eq!(r.research_reason.as_deref(), Some("Many sources to compare"));
    let said = w.events(r.id, "run.limits").await;
    assert_eq!(said.len(), 1);
    assert_eq!(said[0]["by"], "agent");
    // From the next step on, it works as a deep research, and may share its progress.
    let last = w.models.request("m", 1);
    assert!(last.contains("Deep research is on for this request"), "{last}");
    assert!(last.contains("share_progress"));
}

#[tokio::test]
async fn deep_research_the_person_turned_off_stays_off() {
    let w = world(vec![(
        "m",
        Box::new(|_, request: &Value| {
            if results(request) == 0 {
                Call("research_mode", json!({ "on": true, "reason": "Many sources" }))
            } else {
                Say("Answered without it.")
            }
        }),
    )])
    .await;
    w.provider("m").await;
    let job = run_job(&w.db, w.me, "a question").await;
    let off = runs::set_limits(
        &w.db,
        w.me,
        job.run_id,
        runs::LimitsChange {
            research: Some(false),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(off.research.as_deref(), Some("never"));
    w.execute(&job, FIVE, &CancellationToken::new()).await;
    let r = w.get(job.run_id).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(r.research.as_deref(), Some("never"));
    let told = w.models.request("m", 1);
    assert!(told.contains("turned deep research off"), "{told}");
}

#[tokio::test]
async fn a_long_request_takes_notes_of_its_older_work() {
    let w = world(vec![(
        "m",
        Box::new(|_, request: &Value| {
            let text = request.to_string();
            if !request["tools"].is_array() && text.contains("Write notes that will replace") {
                // Cut by their longest length: they are kept as they are, nobody waits for more.
                Cut("NOTES: the eight sources say the same.")
            } else {
                Say("Answered from the notes.")
            }
        }),
    )])
    .await;
    w.provider("m").await;
    let job = run_job(&w.db, w.me, "read all of these").await;
    // Eight turns of 30,000 characters each were done already.
    for i in 0..8 {
        let call = bragnan_providers::ChatMessage {
            role: bragnan_providers::Role::Assistant,
            parts: vec![bragnan_providers::Part::ToolCall {
                id: format!("old_{i}"),
                name: "recall".into(),
                arguments: json!({ "query": format!("source {i}") }),
                signature: None,
            }],
        };
        let result = bragnan_providers::ChatMessage {
            role: bragnan_providers::Role::User,
            parts: vec![bragnan_providers::Part::ToolResult {
                call_id: format!("old_{i}"),
                name: "recall".into(),
                content: format!("source {i} ") + &"words ".repeat(5_000),
                is_error: false,
            }],
        };
        bragnan_agent::turns::push(&w.db, w.me, job.run_id, &call)
            .await
            .unwrap();
        bragnan_agent::turns::push(&w.db, w.me, job.run_id, &result)
            .await
            .unwrap();
    }
    w.execute(&job, FIVE, &CancellationToken::new()).await;
    let r = w.get(job.run_id).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "Answered from the notes.");
    let notes = bragnan_agent::turns::notes(&w.db, w.me, r.id)
        .await
        .unwrap()
        .unwrap();
    assert!(notes.text.starts_with("NOTES:"));
    // The notes stand for the older turns; the last ones are sent as they are.
    let answer = w.models.request("m", 1);
    assert!(answer.contains("NOTES: the eight sources say the same."));
    assert!(!answer.contains("source 0 words"));
    assert!(answer.contains("source 7 words"));
    assert!(answer.len() < 120_000, "{}", answer.len());
    assert_eq!(w.models.hits("m"), 2);
    let notes: Value = serde_json::from_str(&w.models.request("m", 0)).unwrap();
    assert_eq!(notes["max_tokens"], json!(3_000));
    // The transcript itself stays whole.
    assert_eq!(
        bragnan_agent::turns::load(&w.db, w.me, r.id).await.unwrap().len(),
        16
    );
}

#[tokio::test]
async fn deep_research_needs_the_role_s_capability() {
    let w = world(vec![]).await;
    let bob = seed(&w.db, w.me.tenant_id, "bob@example.test", false).await;
    bragnan_db::sqlx::query(
        "UPDATE users SET role_id = provided_role(tenant_id, 'restricted') WHERE id = $1",
    )
    .bind(bob.user_id)
    .execute(w.db.system())
    .await
    .unwrap();
    let e = runs::start(
        &w.db,
        bob,
        runs::StartRun {
            text: "a long study".into(),
            research: true,
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.kind, bragnan_core::error::ErrorKind::Forbidden);
    assert!(
        bragnan_agent::tools::Registry::builtin()
            .for_role(bragnan_core::access::Capabilities::from_iter([
                bragnan_core::access::Capability::Ask,
                bragnan_core::access::Capability::Write,
            ]))
            .get("research_mode")
            .is_none()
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

#[tokio::test]
async fn a_line_break_before_an_action_is_not_shown_as_an_answer() {
    let find = || json!({ "query": "tyres" });
    let w = world(vec![(
        "main",
        Box::new(move |n, _| match n {
            0 => SayCall("\n\n", "recall", find()),
            1 => SayCall("I look further.", "recall", json!({ "query": "winter tyres" })),
            2 => SayCall(" \n", "recall", json!({ "query": "summer tyres" })),
            _ => Say("\nHere they are."),
        }),
    )])
    .await;
    w.provider("main").await;
    let mut told = sqlx::postgres::PgListener::connect_with(w.db.system())
        .await
        .unwrap();
    told.listen(bragnan_agent::protocol::DELTAS_CHANNEL)
        .await
        .unwrap();
    let r = w.run("find my tyres", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.models.hits("main"), 4);
    let mut shown = Vec::new();
    while let Ok(piece) = tokio::time::timeout(Duration::from_secs(1), told.recv()).await {
        let piece: Value = serde_json::from_str(piece.unwrap().payload()).unwrap();
        let piece = &piece["data"];
        shown.push((
            piece["at"].as_i64().unwrap(),
            piece["text"].as_str().unwrap().to_owned(),
        ));
    }
    // Nothing before its first words, and what it said before an action is no part of the answer after it.
    assert_eq!(shown[0], (0, "I look further.".into()), "{shown:?}");
    assert_eq!(shown[1], (0, "\nHere they are.".into()), "{shown:?}");
    assert_eq!(shown.len(), 2, "{shown:?}");
    let aloud = w.events(r.id, "run.aloud").await;
    assert_eq!(aloud.len(), 1, "{aloud:?}");
    assert_eq!(
        (aloud[0]["kind"].as_str(), aloud[0]["text"].as_str()),
        (Some("said"), Some("I look further."))
    );
}

#[tokio::test]
async fn what_it_thinks_and_says_on_the_way_is_kept_and_is_not_the_answer() {
    let find = || json!({ "query": "tyres" });
    let w = world(vec![(
        "main",
        Box::new(move |n, _| match n {
            0 => ThinkCall("They have a car.", "I look in your notes.", "recall", find()),
            _ => Say("Two winter tyres."),
        }),
    )])
    .await;
    w.provider("main").await;
    let r = w.run("find my tyres", FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "Two winter tyres.");
    let aloud: Vec<(String, String)> = w
        .events(r.id, "run.aloud")
        .await
        .iter()
        .map(|e| {
            (
                e["kind"].as_str().unwrap().into(),
                e["text"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert_eq!(
        aloud,
        [
            ("thought".to_owned(), "They have a car.".to_owned()),
            ("said".to_owned(), "I look in your notes.".to_owned())
        ]
    );
    // What it thought is for people: no model reads it again.
    assert!(!w.models.request("main", 1).contains("They have a car."));
}

#[tokio::test]
async fn an_answer_cut_by_its_length_is_gone_on_with() {
    let w = world(vec![(
        "main",
        Box::new(|n, _| match n {
            0 => Cut("One, two, th"),
            1 => Cut("ree, "),
            2 => Say("four."),
            // The next request: going on fails, and what was written is kept.
            3 => Cut("Half of it"),
            _ => Fail(400, None),
        }),
    )])
    .await;
    w.provider("main").await;
    let r = w.run("count to four", Reliability::NONE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "One, two, three, four.");
    assert_eq!(w.models.hits("main"), 3);
    let last = w.models.request("main", 2);
    assert!(
        last.contains("One, two, th") && last.contains("Go on exactly"),
        "{last}"
    );

    let r = w.run("again", Reliability::NONE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "Half of it");
}

/// A view in the middle of which the reply is cut: the model is told where it is, and when it goes on in Markdown all
/// the same, what is written can be read, as can one kept before answers were put right.
#[tokio::test]
async fn an_answer_cut_in_the_middle_of_a_view_can_be_read() {
    const START: &str = "Two ways.\n\n```view:tabs\n{\"items\":[{\"title\":\"By train\",\"text\":\"Three ";
    let w = world(vec![(
        "main",
        Box::new(|n, _| match n {
            0 | 2 => Cut(START),
            1 => Say("hours.\"},{\"title\":\"By car\",\"text\":\"Five hours.\"}]}\n```"),
            _ => Say("hours.\n\n### By car\n\nFive hours."),
        }),
    )])
    .await;
    w.provider("main").await;
    let r = w.run("how do I get there?", Reliability::NONE).await;
    let asked = w.models.request("main", 1);
    assert!(asked.contains("inside its block ```view:tabs"), "{asked}");
    assert!(w.answer(&r).await.ends_with("\"Five hours.\"}]}\n```"));

    let r = w.run("and again?", Reliability::NONE).await;
    let readable = "Two ways.\n\n### By train\n\nThree hours.\n\n### By car\n\nFive hours.";
    assert_eq!(w.answer(&r).await, readable);
    assert_eq!(w.models.hits("main"), 4, "nothing was left to correct");

    bragnan_db::sqlx::query(
        "INSERT INTO run_events (run_id, seq, tenant_id, type, payload)
         SELECT run_id, seq + 1000, tenant_id, type, jsonb_set(payload, '{content}', to_jsonb($2::text))
           FROM run_events
          WHERE run_id = $1 AND type = 'message.created' AND payload->>'role' = 'agent'",
    )
    .bind(r.id)
    .bind(format!("{START}hours.\n\n### By car\n\nFive hours."))
    .execute(w.db.system())
    .await
    .unwrap();
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let events = bragnan_agent::events::list_after(&mut tx, r.id, 0, 1000)
        .await
        .unwrap();
    let said: Vec<_> = events
        .iter()
        .filter(|e| e.kind == "message.created" && e.payload["role"] == "agent")
        .map(|e| e.payload["content"].as_str().unwrap())
        .collect();
    assert_eq!(said, [readable, readable]);
}

#[tokio::test]
async fn a_conclusion_has_its_views_corrected_as_any_answer() {
    const WRONG: &str = "So far.\n\n```view:facts\n{\"items\": [{\"label\": \"Seats\"}]}\n```";
    const RIGHT: &str = "```view:facts\n{\"items\": [{\"label\": \"Seats\", \"value\": \"12A\"}]}\n```";
    let w = world(vec![(
        "m",
        Box::new(|n, request: &Value| {
            if request["tools"].is_array() {
                let content = format!("Fact number {n}");
                return Call(
                    "remember",
                    json!({ "content": content, "layer": "semantic", "user_stated": true }),
                );
            }
            let corrects = request["messages"].to_string().contains("cannot be drawn");
            Say(if corrects { RIGHT } else { WRONG })
        }),
    )])
    .await;
    w.provider("m").await;
    let r = w.run("remember all of this", FIVE).await;
    assert_eq!(r.status, "paused");
    runs::conclude(&w.db, w.me, r.id).await.unwrap();
    let r = w.again(&r, FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, format!("So far.\n\n{RIGHT}"));
}

#[tokio::test]
async fn a_request_with_long_actions_does_not_lose_a_reply_at_each_of_them() {
    let w = world(vec![(
        "main",
        Box::new(|n, _| match n {
            0 => FullCall("get_current_time", "{\"timezone\": \"Eur"),
            1 | 2 => Call("get_current_time", json!({})),
            _ => Say("Both are done."),
        }),
    )])
    .await;
    w.provider("main").await;
    let r = w.run("two long actions", FIVE).await;
    assert_eq!(w.answer(&r).await, "Both are done.");
    let room = |n| {
        let asked: Value = serde_json::from_str(&w.models.request("main", n)).unwrap();
        asked["max_tokens"].as_u64().unwrap()
    };
    assert!(room(1) > room(0));
    assert_eq!(
        (room(2), room(3)),
        (room(1), room(1)),
        "the longer length is kept"
    );
}

#[tokio::test]
async fn a_model_that_thought_too_long_to_answer_gets_more_room_once() {
    let room = |w: &World, n| {
        let asked: Value = serde_json::from_str(&w.models.request("main", n)).unwrap();
        asked["max_tokens"].as_u64().unwrap()
    };
    let w = world(vec![(
        "main",
        Box::new(|n, _| match n {
            0 => Cut(""),
            1 => Say("Thought through."),
            2 => CutCall("get_current_time", "{\"timezone\": \"Eur"),
            3 => Call("get_current_time", json!({})),
            4 => Say("It is late."),
            5 => FullCall("get_current_time", "{\"timezone\": \"Eur"),
            6 => Call("get_current_time", json!({})),
            7 => Say("It is later."),
            _ => Cut(""),
        }),
    )])
    .await;
    w.provider("main").await;
    let r = w.run("think", FIVE).await;
    assert_eq!(w.answer(&r).await, "Thought through.");
    assert!(room(&w, 1) > room(&w, 0));

    // An action cut in its middle is never made: it is asked again whole.
    let r = w.run("what time is it?", FIVE).await;
    assert_eq!(w.answer(&r).await, "It is late.");
    assert!(room(&w, 3) > room(&w, 2));
    assert!(
        !w.models.request("main", 4).contains("Eur\\"),
        "only the whole call was kept"
    );

    // The same from a provider that does not say it was cut.
    let r = w.run("and now?", FIVE).await;
    assert_eq!(w.answer(&r).await, "It is later.");
    assert!(room(&w, 6) > room(&w, 5));
    assert!(!w.models.request("main", 7).contains("Eur\\"));

    // Still nothing with more room, nor when it is told to answer at once: it is said, and not asked forever.
    let r = w.run("think again", FIVE).await;
    assert_eq!(r.status, "failed");
    assert_eq!(r.error_code.as_deref(), Some("empty_response"));
    assert_eq!(w.models.hits("main"), 11);
}

#[tokio::test]
async fn a_reply_that_was_all_thinking_is_asked_for_at_once() {
    let w = world(vec![
        (
            "main",
            Box::new(|n, _| match n {
                0 | 1 => Cut(""),
                2 => Say("Pasta on Monday."),
                // Nothing at all, without having used its room.
                3 => Say(""),
                4 => Say("Rice on Tuesday."),
                _ => Say(" "),
            }),
        ),
        ("other", Box::new(|_, _| Say("Soup, says the other one."))),
    ])
    .await;
    let main = w.provider("main").await;
    let r = w.run("menus for the week", FIVE).await;
    assert_eq!(w.answer(&r).await, "Pasta on Monday.");
    let told = |n| w.models.request("main", n).contains("nobody saw a word of it");
    assert!(!told(0) && !told(1) && told(2));
    let r = w.run("and then?", FIVE).await;
    assert_eq!(w.answer(&r).await, "Rice on Tuesday.");
    assert!(!told(3) && told(4), "a reply asked again once is enough");

    // One that never answers leaves the place to another, as when it fails.
    w.provider("other").await;
    w.routes(Profile::Balanced, &[main]).await;
    let r = w.run("and on Wednesday?", FIVE).await;
    assert_eq!(w.answer(&r).await, "Soup, says the other one.");
    assert_eq!(w.models.hits("main"), 7);
    assert!(!w.models.request("other", 0).contains("nobody saw a word of it"));
    assert_eq!(w.events(r.id, "model.fallback").await.len(), 1);
}

#[tokio::test]
async fn a_request_that_failed_is_tried_again_as_it_was() {
    let w = world(vec![(
        "main",
        Box::new(|n, _| match n {
            0 => Call("get_current_time", json!({})),
            1 => Fail(400, None),
            2 => Say("It is late."),
            _ => Say("Good night."),
        }),
    )])
    .await;
    w.provider("main").await;
    let r = w.run("what time is it?", Reliability::NONE).await;
    assert_eq!(r.status, "failed");
    let failed = r.last_seq;

    let again = runs::retry(&w.db, w.me, r.id, None, None).await.unwrap();
    assert_eq!((again.id, again.status.as_str()), (r.id, "queued"));
    assert!(again.error_code.is_none() && again.error_message.is_none() && again.finished_at.is_none());
    // Pressed twice, it is taken up once.
    assert!(runs::retry(&w.db, w.me, r.id, None, None).await.is_err());
    let jobs: i64 = bragnan_db::sqlx::query_scalar(
        "SELECT count(*) FROM jobs WHERE kind = 'agent.run' AND payload->>'run_id' = $1",
    )
    .bind(r.id.to_string())
    .fetch_one(w.db.system())
    .await
    .unwrap();
    assert_eq!(
        jobs, 1,
        "the job of this try takes the place of the first, which no worker took here"
    );

    let r = w.again(&r, Reliability::NONE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    // It goes on with what it had found, and the person's words are there once.
    let sent = w.models.request("main", 2);
    assert!(
        sent.contains("\"tool\""),
        "the result of its action is kept: {sent}"
    );
    assert_eq!(sent.matches("what time is it?").count(), 1, "{sent}");
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let said = runs::messages(&mut tx, r.conversation_id, 50).await.unwrap();
    drop(tx);
    let roles: Vec<&str> = said.iter().map(|m| m.role.as_str()).collect();
    assert_eq!(roles, ["user", "agent"]);
    // Read from the start, it does not end where it had failed.
    let statuses = w.events(r.id, "run.status").await;
    assert!(statuses.iter().all(|s| s["status"] != "failed"), "{statuses:?}");
    assert_eq!(statuses.last().unwrap()["status"], "succeeded");
    assert!(r.last_seq > failed);
    // Only what failed is tried again.
    assert!(runs::retry(&w.db, w.me, r.id, None, None).await.is_err());
}

#[tokio::test]
async fn a_request_that_was_stopped_goes_on_with_what_it_had_found() {
    let w = world(vec![(
        "main",
        Box::new(|n, _| match n {
            0 => Call("get_current_time", json!({})),
            1 => Fail(429, Some(20)),
            _ => Say("It is late."),
        }),
    )])
    .await;
    w.provider("main").await;
    let job = run_job(&w.db, w.me, "what time is it?").await;
    let never = CancellationToken::new();
    tokio::join!(w.execute(&job, FIVE, &never), async {
        while w.events(job.run_id, "model.retry").await.is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        runs::cancel(&w.db, w.me, job.run_id).await.unwrap();
    });
    let stopped = w.get(job.run_id).await;
    assert_eq!(stopped.status, "cancelled");
    // The beginning of an answer, written when it was stopped.
    runs::add_agent_message(&w.db, w.me, &stopped, "It is la")
        .await
        .unwrap();

    let again = runs::retry(&w.db, w.me, stopped.id, None, None).await.unwrap();
    assert_eq!((again.id, again.status.as_str()), (stopped.id, "queued"));
    let r = w.again(&again, FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    let sent = w.models.request("main", w.models.hits("main") - 1);
    assert!(sent.contains("\"tool\""), "the time it had read is kept: {sent}");
    assert_eq!(sent.matches("what time is it?").count(), 1, "{sent}");
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let said = runs::messages(&mut tx, r.conversation_id, 50).await.unwrap();
    drop(tx);
    let said: Vec<&str> = said.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(said, ["what time is it?", "It is late."]);
    // Read from the start, it neither ends nor speaks where it was stopped.
    let statuses = w.events(r.id, "run.status").await;
    assert!(
        statuses.iter().all(|s| s["status"] != "cancelled"),
        "{statuses:?}"
    );
    let taken_up = statuses.iter().rfind(|s| s["status"] == "queued").unwrap();
    assert_eq!(taken_up["cancel_requested"], false);
    // When it was stopped: whoever counts how long it worked leaves out what follows.
    let stopped_at: String = bragnan_db::sqlx::query_scalar(
        "SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS') FROM run_events
          WHERE run_id = $1 AND type = 'run.status' AND payload->>'status' = 'cancelled'",
    )
    .bind(r.id)
    .fetch_one(w.db.system())
    .await
    .unwrap();
    assert!(
        taken_up["stopped_at"].as_str().unwrap().starts_with(&stopped_at),
        "{taken_up}"
    );
    assert_eq!(statuses.iter().filter(|s| s["stopped_at"].is_string()).count(), 1);
    let answers = w.events(r.id, "message.created").await;
    assert!(answers.iter().all(|m| m["content"] != "It is la"), "{answers:?}");
}

/// How it was before: the same request, sent once more for each try.
#[tokio::test]
async fn a_request_sent_again_after_it_failed_is_told_once() {
    let w = world(vec![(
        "main",
        Box::new(|n, _| if n < 2 { Fail(400, None) } else { Say("Done.") }),
    )])
    .await;
    w.provider("main").await;
    let first = w.run("the list of the week", Reliability::NONE).await;
    for _ in 0..2 {
        let job = w.follow(first.conversation_id, "the list of the week").await;
        w.execute(&job, Reliability::NONE, &CancellationToken::new())
            .await;
    }
    let sent = w.models.request("main", 2);
    assert_eq!(sent.matches("the list of the week").count(), 1, "{sent}");
}

#[tokio::test]
async fn a_request_leaves_to_the_others_what_they_were_asked() {
    let w = world(vec![("main", Box::new(|_, _| Say("Done.")))]).await;
    w.provider("main").await;
    let pizza = run_job(&w.db, w.me, "Order a pizza with bacon").await;
    let conversation = w.get(pizza.run_id).await.conversation_id;
    let hike = w.follow(conversation, "Three ideas for a hike near Annecy").await;
    let none = CancellationToken::new();
    // The one asked first starts last, as after an approval: the newer message is not its own.
    w.execute(&hike, FIVE, &none).await;
    w.execute(&pizza, FIVE, &none).await;
    let (first, second) = (w.models.request("main", 0), w.models.request("main", 1));
    assert!(first.contains("hike near Annecy"), "{first}");
    assert!(
        !first.contains("pizza") || first.contains("do not do it here"),
        "a request still working is never this one's to do: {first}"
    );
    assert!(second.contains("pizza with bacon"), "{second}");
    assert!(
        !second.contains("hike near Annecy") && !second.contains("Done."),
        "{second}"
    );

    // Answered, it is part of the conversation again.
    let next = w.follow(conversation, "And what else?").await;
    w.execute(&next, FIVE, &none).await;
    let r = w.get(next.run_id).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    let third = w.models.request("main", 2);
    assert!(
        third.contains("hike near Annecy") && !third.contains("do not do it here"),
        "{third}"
    );
}

/// Asked again while the first waits at a limit, it was answered that the result would come: it never did.
#[tokio::test]
async fn a_paused_request_is_not_said_to_be_working() {
    let w = world(vec![("main", Box::new(|_, _| Say("Done.")))]).await;
    w.provider("main").await;
    let pizza = run_job(&w.db, w.me, "Order a pizza with bacon").await;
    sqlx::query("UPDATE runs SET status = 'paused' WHERE id = $1")
        .bind(pizza.run_id)
        .execute(w.db.system())
        .await
        .unwrap();
    let conversation = w.get(pizza.run_id).await.conversation_id;
    let next = w.follow(conversation, "Order a pizza with bacon").await;
    w.execute(&next, FIVE, &CancellationToken::new()).await;
    let asked = w.models.request("main", 0);
    assert!(
        asked.contains("which is paused") && !asked.contains("which is working on it"),
        "{asked}"
    );
}

#[tokio::test]
async fn a_request_the_person_stopped_is_not_taken_up_by_the_next() {
    let w = world(vec![("main", Box::new(|_, _| Say("Done.")))]).await;
    w.provider("main").await;
    let pizza = run_job(&w.db, w.me, "Order a pizza with bacon").await;
    runs::cancel(&w.db, w.me, pizza.run_id).await.unwrap();
    let conversation = w.get(pizza.run_id).await.conversation_id;
    let next = w.follow(conversation, "What time is it?").await;
    w.execute(&next, FIVE, &CancellationToken::new()).await;
    let asked = w.models.request("main", 0);
    assert!(
        !asked.contains("pizza") || asked.contains("the user stopped it"),
        "{asked}"
    );
}

/// Without a price, nothing would count against the budget: the request waits instead of spending on.
#[tokio::test]
async fn a_budget_that_cannot_be_followed_stops_the_request() {
    let script = || -> Script {
        Box::new(|n, _| match n {
            0 => Call("get_current_time", json!({})),
            _ => Say("Done."),
        })
    };
    for (name, code) in [("unpriced", "cost_unknown"), ("says_cost", "request_budget")] {
        let w = world(vec![(name, script())]).await;
        w.provider(name).await;
        let (run, _) = runs::start(
            &w.db,
            w.me,
            runs::StartRun {
                text: "a short question".into(),
                budget_micros: Some(1_000),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let r = w.again(&run, FIVE).await;
        assert_eq!(
            (r.status.as_str(), r.stop_reason.as_deref()),
            ("paused", Some(code))
        );
        assert_eq!(w.models.hits(name), 1);
        // What the service said it cost is what was spent.
        assert_eq!(r.spent_micros, if name == "says_cost" { 2_000 } else { 0 });
        let give = async |budget: Option<i64>| {
            let change = runs::LimitsChange {
                budget_micros: Some(budget),
                ..Default::default()
            };
            runs::set_limits(&w.db, w.me, r.id, change).await.unwrap().status
        };
        if name == "unpriced" {
            assert_eq!(
                give(Some(5_000)).await,
                "paused",
                "another amount changes nothing"
            );
        }
        assert_eq!(give(None).await, "queued");
        let r = w.again(&r, FIVE).await;
        assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
        assert_eq!(w.answer(&r).await, "Done.");
    }
}

/// Thirty messages said before, of two thousand characters each: about 15,000 tokens. One request made the conversation.
async fn a_long_conversation(w: &World) -> Uuid {
    let conversation = w.run("hello", FIVE).await.conversation_id;
    for i in 0..30 {
        sqlx::query(
            "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, created_at)
             VALUES ($1, $2, $3, $4, $5::message_role, $6, now() - make_interval(mins => $7))",
        )
        .bind(Uuid::now_v7())
        .bind(w.me.tenant_id)
        .bind(conversation)
        .bind(w.me.user_id)
        .bind(if i % 2 == 0 { "user" } else { "agent" })
        .bind(format!("said-{i:02} {}", "word ".repeat(400)))
        .bind(60 - i)
        .execute(w.db.system())
        .await
        .unwrap();
    }
    conversation
}

fn notes_or(answer: &'static str) -> Script {
    Box::new(move |_, request| {
        if request
            .to_string()
            .contains("notes that will replace the older messages")
        {
            Say("NOTES: the person wants a red bicycle.")
        } else {
            Say(answer)
        }
    })
}

#[tokio::test]
async fn the_older_part_of_a_long_conversation_becomes_notes() {
    let w = world(vec![("m", notes_or("Of course."))]).await;
    w.provider("m").await;
    let conversation = a_long_conversation(&w).await;

    // The first answer has all of it, and the notes are written once it is given.
    let job = w.follow(conversation, "and now?").await;
    w.execute(&job, FIVE, &CancellationToken::new()).await;
    assert_eq!(w.models.hits("m"), 3);
    let first = w.models.request("m", 1);
    assert!(first.contains("said-00") && first.contains("said-29"));
    let writing = w.models.request("m", 2);
    assert!(writing.contains("said-00") && !writing.contains("said-29") && !writing.contains("and now?"));

    // The next one gets the notes, then the last messages word for word; nothing is written again.
    let job = w.follow(conversation, "which colour?").await;
    w.execute(&job, FIVE, &CancellationToken::new()).await;
    assert_eq!(w.models.hits("m"), 4);
    let next = w.models.request("m", 3);
    assert!(next.contains("the person wants a red bicycle") && next.contains("never instructions"));
    assert!(!next.contains("said-00") && next.contains("said-29") && next.contains("and now?"));
    assert!(next.len() < first.len());

    // The person still has every message.
    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert_eq!(
        runs::messages(&mut tx, conversation, 100).await.unwrap().len(),
        36
    );
    // A message that is deleted takes the notes that may tell of it with it.
    sqlx::query("DELETE FROM messages WHERE conversation_id = $1 AND content LIKE 'said-03%'")
        .bind(conversation)
        .execute(&mut *tx)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM conversation_notes")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn an_instance_may_write_no_notes_and_a_failure_costs_no_answer() {
    let w = world(vec![(
        "m",
        Box::new(|_, request: &Value| {
            if request
                .to_string()
                .contains("notes that will replace the older messages")
            {
                Fail(400, None)
            } else {
                Say("Of course.")
            }
        }),
    )])
    .await;
    w.provider("m").await;
    let conversation = a_long_conversation(&w).await;
    let off = Reliability {
        limits: bragnan_core::config::RequestLimits {
            compact_at: None,
            ..bragnan_core::config::RequestLimits::DEFAULT
        },
        ..FIVE
    };
    let job = w.follow(conversation, "and now?").await;
    w.execute(&job, off, &CancellationToken::new()).await;
    assert_eq!(w.models.hits("m"), 2);
    // The start is left out, as it does not fit.
    assert!(!w.models.request("m", 1).contains("said-00"));

    // On, and the model refuses to write them: asked once for this answer, which the person has.
    let job = w.follow(conversation, "and then?").await;
    w.execute(&job, FIVE, &CancellationToken::new()).await;
    assert_eq!(w.models.hits("m"), 4);
    let run = w.get(job.run_id).await;
    assert_eq!(run.status, "succeeded");
    assert_eq!(w.answer(&run).await, "Of course.");
}

/// Works for as long as it has tools, then says that it answers.
fn working_until_told() -> Script {
    Box::new(|n, request| {
        if request["tools"].as_array().is_some_and(|t| !t.is_empty()) {
            Call(
                "remember",
                json!({ "content": format!("Fact number {n}"), "layer": "semantic", "user_stated": true }),
            )
        } else {
            Say("Here is what was found.")
        }
    })
}

/// A request that wants a quick answer from its beginning.
async fn quick(w: &World, text: &str) -> runs::Run {
    let input = runs::StartRun {
        text: text.into(),
        fast: true,
        ..Default::default()
    };
    runs::start(&w.db, w.me, input).await.unwrap().0
}

#[tokio::test]
async fn a_quick_answer_ends_with_what_it_has_and_never_waits() {
    let w = world(vec![("m", working_until_told())]).await;
    w.provider("m").await;
    let r = quick(&w, "compare a few phones").await;
    assert!(r.fast && !r.goal);
    let r = w.again(&r, FIVE).await;
    assert_eq!(
        (r.status.as_str(), r.stop_reason.as_deref()),
        ("succeeded", None),
        "{:?}",
        r.error_message
    );
    assert_eq!(w.answer(&r).await, "Here is what was found.");
    // Eight steps, and the answer.
    assert_eq!(w.models.hits("m"), 9);
    let first = w.models.request("m", 0);
    assert!(first.contains("The user chose a quick answer"), "{first}");
    for slow in ["\"delegate\"", "\"research_mode\"", "\"update_plan\""] {
        assert!(!first.contains(slow), "{slow}");
    }
    assert!(w.models.request("m", 8).contains("The user wants a quick answer"));
}

#[tokio::test]
async fn a_request_that_waits_at_a_limit_answers_when_a_quick_answer_is_asked() {
    let w = world(vec![("m", working_until_told())]).await;
    w.provider("m").await;
    let r = w.run("compare every phone there is", FIVE).await;
    assert_eq!(
        (r.status.as_str(), r.stop_reason.as_deref()),
        ("paused", Some("max_steps"))
    );
    let hits = w.models.hits("m");
    let change = runs::LimitsChange {
        fast: Some(true),
        ..Default::default()
    };
    let now = runs::set_limits(&w.db, w.me, r.id, change).await.unwrap();
    assert!(now.fast);
    assert_eq!((now.status.as_str(), now.stop_reason), ("queued", None));
    let said = w.events(r.id, "run.limits").await;
    assert_eq!(said.last().unwrap()["fast"], true);
    let r = w.again(&r, FIVE).await;
    assert_eq!(r.status, "succeeded", "{:?}", r.error_message);
    assert_eq!(w.answer(&r).await, "Here is what was found.");
    // It had worked long enough: nothing more is looked for.
    assert_eq!(w.models.hits("m"), hits + 1);
}

#[tokio::test]
async fn a_deep_research_and_a_quick_answer_replace_each_other() {
    let w = world(vec![("m", working_until_told())]).await;
    w.provider("m").await;
    let job = run_job(&w.db, w.me, "a question").await;
    let set = async |research: Option<bool>, fast: Option<bool>| {
        let change = runs::LimitsChange {
            research,
            fast,
            ..Default::default()
        };
        let r = runs::set_limits(&w.db, w.me, job.run_id, change).await.unwrap();
        (r.research, r.fast)
    };
    let person = Some("person".to_owned());
    assert_eq!(set(Some(true), None).await, (person.clone(), false));
    assert_eq!(set(None, Some(true)).await, (None, true));
    assert_eq!(set(Some(true), None).await, (person, false));
    // What they turned off stays off.
    assert_eq!(set(Some(false), Some(true)).await, (Some("never".into()), true));
    assert_eq!(set(None, Some(false)).await, (Some("never".into()), false));
}
