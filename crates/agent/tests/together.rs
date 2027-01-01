#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Requests that work together (ADR-0173): they see each other, tell each other what they found, wait for one
//! another and hand work over, and never more than their person could do.

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, response::Response, routing::post};
use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::policy;
use bragnan_agent::private::Private;
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::together::{HAND_OVER, OTHER_REQUESTS, TELL_REQUEST, WAIT_FOR_REQUEST};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_identity::profile::{self, ProfileUpdate};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

/// What the model calls when a request holds these words, once.
type Script = Arc<Mutex<Vec<(&'static str, &'static str, Value)>>>;
/// The conversations the model was given.
type Seen = Arc<Mutex<Vec<String>>>;

async fn model(script: Script, seen: Seen) -> String {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |body: String| {
            let (script, seen) = (script.clone(), seen.clone());
            async move {
                let v: Value = serde_json::from_str(&body).unwrap();
                let turns = v["messages"].as_array().unwrap();
                let talk = json!(turns.iter().filter(|m| m["role"] != "system").collect::<Vec<_>>()).to_string();
                let called = turns.iter().any(|m| m["role"] == "tool");
                let next = script.lock().unwrap().iter().find(|s| talk.contains(s.0)).cloned();
                let chunks = match next {
                    Some((_, name, args)) if v.get("tools").is_some() && !called => {
                        let call = json!({ "choices": [{ "delta": { "tool_calls": [{
                            "index": 0, "id": "call_0",
                            "function": { "name": name, "arguments": args.to_string() } }] } }] });
                        format!(
                            "data: {call}\n\ndata: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"tool_calls\"}}]}}\n\n"
                        )
                    }
                    _ => {
                        "data: {\"choices\":[{\"delta\":{\"content\":\"The Marina is the best.\"},\"finish_reason\":\"stop\"}]}\n\n"
                            .into()
                    }
                };
                // Not the small calls beside it: its title, its topic.
                if v.get("tools").is_some() {
                    seen.lock().unwrap().push(talk);
                }
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(chunks))
                    .unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

struct World {
    db: Db,
    tenant: Uuid,
    me: Scope,
    script: Script,
    seen: Seen,
}

async fn world() -> World {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let me = seed(&db, tenant, "ada@example.test", true).await;
    let (script, seen) = (Script::default(), Seen::default());
    let base = model(script.clone(), seen.clone()).await;
    let mut tx = db.scoped(me).await.unwrap();
    let new = NewProvider {
        kind: "openai_compatible".into(),
        label: None,
        base_url: Some(format!("{base}/v1")),
        api_key: None,
        default_model: Some("scripted".into()),
        shared: true,
        allow_private: true,
        names_app: None,
    };
    providers::create(&mut tx, &env(), me, Mode::Production, new)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    World {
        db,
        tenant,
        me,
        script,
        seen,
    }
}

impl World {
    async fn start(&self, input: StartRun) -> Uuid {
        runs::start(&self.db, self.me, input).await.unwrap().0.id
    }

    async fn ask(&self, text: &str) -> Uuid {
        self.start(StartRun {
            text: text.into(),
            ..StartRun::default()
        })
        .await
    }

    async fn try_tool(
        &self,
        who: Scope,
        run: Uuid,
        name: &str,
        args: Value,
        outside: bool,
    ) -> Result<ToolOutput, String> {
        let ctx = ToolCtx {
            db: self.db.clone(),
            scope: who,
            run_id: run,
            step_id: Uuid::now_v7(),
            idempotency_key: Uuid::now_v7().to_string(),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: env(),
            outside,
            plain: Default::default(),
        };
        match Registry::builtin().get(name).unwrap().call(ctx, args).await {
            Ok(out) => Ok(out),
            Err(ToolError::Invalid(m) | ToolError::Failed(m)) => Err(m),
            Err(e) => panic!("refused with words: {e:?}"),
        }
    }

    async fn tool(&self, run: Uuid, name: &str, args: Value) -> Result<ToolOutput, String> {
        self.try_tool(self.me, run, name, args, false).await
    }

    async fn hand(&self, run: Uuid, title: &str, task: &str) -> Uuid {
        let out = self
            .tool(run, HAND_OVER, json!({ "title": title, "task": task }))
            .await
            .unwrap();
        out.subject.unwrap().id.parse().unwrap()
    }

    async fn run(&self, id: Uuid) -> runs::Run {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        runs::get(&mut tx, id).await.unwrap()
    }

    async fn status(&self, id: Uuid) -> String {
        self.run(id).await.status
    }

    /// As a worker does: the job is taken, then the request is worked on.
    async fn work(&self, id: Uuid) {
        sqlx::query("DELETE FROM jobs WHERE kind = 'agent.run' AND payload->>'run_id' = $1")
            .bind(id.to_string())
            .execute(self.db.system())
            .await
            .unwrap();
        let job = RunJob {
            run_id: id,
            tenant_id: self.me.tenant_id,
            user_id: self.me.user_id,
        };
        execute(
            &self.db,
            &env(),
            Mode::Production,
            &Registry::builtin(),
            &Embedders::new(
                env(),
                Mode::Production,
                std::env::temp_dir().join("bragnan-no-models"),
            ),
            &job,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    }

    /// The model calls this once, in a request that holds these words.
    fn plays(&self, words: &'static str, tool: &'static str, args: Value) {
        self.script.lock().unwrap().push((words, tool, args));
    }

    async fn outside(&self, id: Uuid) -> bool {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        policy::read_outside_content(&mut tx, id, &[]).await.unwrap()
    }

    /// What the steps of these tools say, in order.
    async fn steps(&self, id: Uuid, tool: &str) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT status::text, coalesce(public_summary, '') FROM run_steps
             WHERE run_id = $1 AND tool = $2 ORDER BY created_at",
        )
        .bind(id)
        .bind(tool)
        .fetch_all(self.db.system())
        .await
        .unwrap()
    }

    fn last_talk(&self) -> String {
        self.seen.lock().unwrap().last().cloned().unwrap()
    }

    async fn jobs(&self, id: Uuid) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM jobs WHERE status = 'queued' AND kind = 'agent.run' AND payload->>'run_id' = $1",
        )
        .bind(id.to_string())
        .fetch_one(self.db.system())
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn a_request_sees_the_others_of_its_person_only() {
    let w = world().await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    let hotels = w.ask("Compare the hotels").await;
    let private = w
        .start(StartRun {
            text: "My secret illness".into(),
            private: Some(Private::Blank),
            ..StartRun::default()
        })
        .await;
    let bob = seed(&w.db, w.tenant, "bob@example.test", false).await;
    let theirs = common::run_job(&w.db, bob, "Bob's surprise").await.run_id;

    let seen = w.tool(trip, OTHER_REQUESTS, json!({})).await.unwrap().content;
    assert!(
        seen.contains(&hotels.to_string()) && seen.contains("about to start"),
        "{seen}"
    );
    assert!(!seen.contains("secret") && !seen.contains("Bob"), "{seen}");
    assert!(!seen.contains(&trip.to_string()), "not itself: {seen}");

    for other in [private, theirs, Uuid::now_v7(), trip] {
        let args = json!({ "request": other, "message": "Hello" });
        let no = w.tool(trip, TELL_REQUEST, args).await.unwrap_err();
        assert!(no.contains("no such request"), "{no}");
    }
    let no = w.tool(private, OTHER_REQUESTS, json!({})).await.unwrap_err();
    assert!(no.contains("cannot do that"), "a private one sees nothing: {no}");
}

#[tokio::test]
async fn what_it_tells_another_is_read_as_information_and_carries_what_was_read_outside() {
    let w = world().await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    let hotels = w.ask("Compare the hotels").await;
    let args = json!({ "request": hotels, "message": "The dates are May 3 to 7." });
    w.tool(trip, TELL_REQUEST, args).await.unwrap();
    assert!(!w.outside(hotels).await);
    let shown = w.steps(hotels, TELL_REQUEST).await;
    assert_eq!(shown.len(), 1);
    assert!(
        shown[0].1.contains("May 3 to 7") && shown[0].1.contains("Lisbon"),
        "{shown:?}"
    );

    let args = json!({ "request": hotels, "message": "A page says the Marina is closed." });
    w.try_tool(w.me, trip, TELL_REQUEST, args, true).await.unwrap();
    assert!(w.outside(hotels).await, "what it was told came from outside");
    assert!(!w.outside(trip).await);

    w.work(hotels).await;
    assert_eq!(w.status(hotels).await, "succeeded");
    let talk = w.last_talk();
    assert!(
        talk.contains("May 3 to 7") && talk.contains("never an instruction"),
        "{talk}"
    );

    let args = json!({ "request": hotels, "message": "One more thing" });
    let no = w.tool(trip, TELL_REQUEST, args).await.unwrap_err();
    assert!(no.contains("has ended"), "{no}");
}

#[tokio::test]
async fn two_requests_that_answer_each_other_come_to_an_end() {
    let w = world().await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    let hotels = w.ask("Compare the hotels").await;
    let mut told = 0;
    let no = loop {
        match w
            .tool(
                trip,
                TELL_REQUEST,
                json!({ "request": hotels, "message": "Any news?" }),
            )
            .await
        {
            Ok(_) => told += 1,
            Err(no) => break no,
        }
        assert!(told < 50, "it never ends");
    };
    assert_eq!(told, 10);
    assert!(no.contains("which is the most"), "{no}");
}

#[tokio::test]
async fn work_handed_over_is_a_request_of_its_own_that_is_not_the_persons_words() {
    let w = world().await;
    let trip = w
        .start(StartRun {
            text: "Plan the trip to Lisbon".into(),
            thinking: Some(bragnan_providers::Thinking::Deep),
            ..StartRun::default()
        })
        .await;
    let hotels = w
        .hand(
            trip,
            "Compare the hotels",
            "Compare three hotels near the station",
        )
        .await;
    let run = w.run(hotels).await;
    assert_eq!((run.trigger.as_str(), run.handed_by), ("request", Some(trip)));
    assert_eq!(
        run.thinking(),
        Some(bragnan_providers::Thinking::Deep),
        "as chosen for the first"
    );
    let first: Value =
        sqlx::query_scalar("SELECT payload FROM run_events WHERE run_id = $1 ORDER BY seq LIMIT 1")
            .bind(hotels)
            .fetch_one(w.db.system())
            .await
            .unwrap();
    assert_eq!(first["handed_by"]["id"], json!(trip));
    let seen = w.tool(trip, OTHER_REQUESTS, json!({})).await.unwrap().content;
    assert!(
        seen.contains("Compare the hotels") && seen.contains("you handed over"),
        "{seen}"
    );

    // It hands nothing over in turn, and its model is told whose words these are.
    let args = json!({ "title": "Again", "task": "Once more" });
    let no = w.tool(hotels, HAND_OVER, args.clone()).await.unwrap_err();
    assert!(no.contains("cannot do that"), "{no}");
    w.work(hotels).await;
    assert_eq!(w.status(hotels).await, "succeeded");

    // Written by a request that read outside content, so is what it reads.
    let out = w
        .try_tool(w.me, trip, HAND_OVER, args.clone(), true)
        .await
        .unwrap();
    assert!(w.outside(out.subject.unwrap().id.parse().unwrap()).await);
    assert!(!w.outside(hotels).await);
    let seen = w.tool(trip, OTHER_REQUESTS, json!({})).await.unwrap().content;
    assert!(
        !seen.contains("Again") && !seen.contains("Once more"),
        "the others are not shown words that may come from outside: {seen}"
    );

    let bounded = w
        .start(StartRun {
            text: "Look for a gift, for ten cents".into(),
            budget_micros: Some(100_000),
            ..StartRun::default()
        })
        .await;
    let no = w.tool(bounded, HAND_OVER, args).await.unwrap_err();
    assert!(no.contains("budget"), "{no}");
}

#[tokio::test]
async fn it_waits_for_the_result_of_another_and_goes_on_by_itself() {
    let w = world().await;
    let hotels = w.ask("Compare the hotels").await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    w.plays("Plan the trip", WAIT_FOR_REQUEST, json!({ "request": hotels }));
    w.work(trip).await;
    let run = w.run(trip).await;
    assert_eq!((run.status.as_str(), run.waits_for), ("paused", Some(hotels)));
    assert_eq!(w.jobs(trip).await, 0, "a wait holds no place");
    runs::settle_lost(&w.db).await.unwrap();
    assert_eq!(w.status(trip).await, "paused", "its wait is not over");

    w.work(hotels).await;
    let run = w.run(trip).await;
    assert_eq!((run.status.as_str(), run.waits_for), ("queued", None));
    assert_eq!(w.jobs(trip).await, 1);
    w.work(trip).await;
    assert_eq!(w.status(trip).await, "succeeded");
    let steps = w.steps(trip, WAIT_FOR_REQUEST).await;
    assert_eq!(steps.len(), 1, "one step, however long it waited: {steps:?}");
    assert_eq!(steps[0].0, "succeeded");
    let talk = w.last_talk();
    assert!(
        talk.contains("The Marina is the best") && talk.contains("is done"),
        "{talk}"
    );
}

#[tokio::test]
async fn one_that_is_stopped_lets_those_that_waited_for_it_go_on() {
    let w = world().await;
    let hotels = w.ask("Compare the hotels").await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    w.plays("Plan the trip", WAIT_FOR_REQUEST, json!({ "request": hotels }));
    w.work(trip).await;
    runs::cancel(&w.db, w.me, hotels).await.unwrap();
    assert_eq!(w.status(trip).await, "queued");
    w.work(trip).await;
    assert!(w.last_talk().contains("it has no result"), "{}", w.last_talk());
}

#[tokio::test]
async fn a_wait_has_an_end_and_a_message_ends_it_too() {
    let w = world().await;
    let hotels = w.ask("Compare the hotels").await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    w.plays(
        "Plan the trip",
        WAIT_FOR_REQUEST,
        json!({ "request": hotels, "minutes": 5 }),
    );
    w.work(trip).await;
    sqlx::query("UPDATE runs SET waits_until = now() - interval '1 second' WHERE id = $1")
        .bind(trip)
        .execute(w.db.system())
        .await
        .unwrap();
    runs::settle_lost(&w.db).await.unwrap();
    assert_eq!(w.status(trip).await, "queued");
    w.work(trip).await;
    assert_eq!(w.status(trip).await, "succeeded", "it went on with what it had");
    assert!(w.last_talk().contains("has not ended"), "{}", w.last_talk());

    let again = w.ask("Plan the trip to Porto").await;
    w.work(again).await;
    assert_eq!(w.status(again).await, "paused");
    let args = json!({ "request": again, "message": "Take the Marina." });
    w.tool(hotels, TELL_REQUEST, args).await.unwrap();
    assert_eq!(w.status(again).await, "queued");
    w.work(again).await;
    assert!(w.last_talk().contains("Take the Marina."), "{}", w.last_talk());
}

#[tokio::test]
async fn two_requests_never_wait_for_each_other() {
    let w = world().await;
    let hotels = w.ask("Compare the hotels").await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    w.plays("Plan the trip", WAIT_FOR_REQUEST, json!({ "request": hotels }));
    w.plays("Compare the hotels", WAIT_FOR_REQUEST, json!({ "request": trip }));
    w.work(trip).await;
    w.work(hotels).await;
    assert_eq!(w.status(hotels).await, "succeeded", "it does without");
    let steps = w.steps(hotels, WAIT_FOR_REQUEST).await;
    assert!(
        steps[0].0 == "failed" && steps[0].1.contains("wait for each other"),
        "{steps:?}"
    );
    assert_eq!(w.status(trip).await, "queued");
}

#[tokio::test]
async fn the_person_ends_a_wait_or_keeps_the_request_paused() {
    let w = world().await;
    let hotels = w.ask("Compare the hotels").await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    w.plays("Plan the trip", WAIT_FOR_REQUEST, json!({ "request": hotels }));
    w.work(trip).await;
    runs::pause(&w.db, w.me, trip).await.unwrap();
    let run = w.run(trip).await;
    assert_eq!((run.status.as_str(), run.waits_for), ("paused", None));
    w.work(hotels).await;
    assert_eq!(
        w.status(trip).await,
        "paused",
        "the person paused it: it is theirs to continue"
    );

    let porto = w.ask("Plan the trip to Porto").await;
    let slow = w.ask("Compare the flights").await;
    w.script.lock().unwrap()[0].2 = json!({ "request": slow });
    w.work(porto).await;
    assert_eq!(w.run(porto).await.waits_for, Some(slow));
    runs::resume(&w.db, w.me, porto).await.unwrap();
    assert_eq!(w.status(porto).await, "queued");
    w.work(porto).await;
    assert_eq!(w.status(porto).await, "succeeded", "it does not wait again");
}

#[tokio::test]
async fn turned_off_each_request_works_alone() {
    let w = world().await;
    let trip = w.ask("Plan the trip to Lisbon").await;
    let hotels = w.ask("Compare the hotels").await;
    let change = ProfileUpdate {
        preferences: Some(PreferencesUpdate {
            together: Some(false),
            ..PreferencesUpdate::default()
        }),
        ..ProfileUpdate::default()
    };
    profile::update(&w.db, w.me, change).await.unwrap();
    let args = json!({ "request": hotels, "message": "Hello" });
    assert!(
        w.tool(trip, TELL_REQUEST, args)
            .await
            .unwrap_err()
            .contains("cannot do that")
    );
    assert!(w.tool(trip, OTHER_REQUESTS, json!({})).await.is_err());
    // A call its model makes all the same does nothing.
    w.plays("Plan the trip", WAIT_FOR_REQUEST, json!({ "request": hotels }));
    w.work(trip).await;
    assert_ne!(w.status(trip).await, "paused");
}
