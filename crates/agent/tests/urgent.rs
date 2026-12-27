#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A request that cannot wait (ADR-0172): the person's other requests let it go first, and go on by themselves.

use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::private::Private;
use bragnan_agent::protocol::RunStatus;
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_agent::urgent;
use bragnan_core::config::Mode;
use bragnan_core::error::Error;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_identity::profile::{self, ProfileUpdate};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

struct World {
    db: Db,
    me: Scope,
}

async fn world() -> World {
    let db = fresh_db().await;
    let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    World { db, me }
}

impl World {
    async fn ask(&self, text: &str) -> RunJob {
        run_job(&self.db, self.me, text).await
    }

    async fn urgent(&self, text: &str) -> Result<RunJob, Error> {
        let input = StartRun {
            text: text.into(),
            urgent: true,
            ..StartRun::default()
        };
        let (run, _) = runs::start(&self.db, self.me, input).await?;
        Ok(RunJob {
            run_id: run.id,
            tenant_id: self.me.tenant_id,
            user_id: self.me.user_id,
        })
    }

    async fn run(&self, job: &RunJob) -> runs::Run {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        runs::get(&mut tx, job.run_id).await.unwrap()
    }

    /// Its state, and the request it lets go first.
    async fn state(&self, job: &RunJob) -> (String, Option<Uuid>) {
        let run = self.run(job).await;
        (run.status, run.gives_way_to)
    }

    async fn work(&self, job: &RunJob) {
        execute(
            &self.db,
            &env(),
            Mode::Demo,
            &Registry::builtin(),
            &Embedders::new(env(), Mode::Demo, std::env::temp_dir().join("bragnan-no-models")),
            job,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    }

    async fn begin(&self, job: &RunJob) {
        runs::begin(&self.db, self.me, job.run_id).await.unwrap().unwrap();
    }

    async fn prefers(&self, urgent: &str) {
        let change = ProfileUpdate {
            preferences: Some(PreferencesUpdate {
                urgent: Some(urgent.into()),
                ..PreferencesUpdate::default()
            }),
            ..ProfileUpdate::default()
        };
        profile::update(&self.db, self.me, change).await.unwrap();
    }

    async fn jobs(&self, job: &RunJob) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM jobs WHERE status = 'queued' AND kind = 'agent.run' AND payload->>'run_id' = $1",
        )
        .bind(job.run_id.to_string())
        .fetch_one(self.db.system())
        .await
        .unwrap()
    }
}

fn queued() -> (String, Option<Uuid>) {
    ("queued".into(), None)
}

fn lets(first: &RunJob) -> (String, Option<Uuid>) {
    ("paused".into(), Some(first.run_id))
}

#[tokio::test]
async fn the_others_stop_and_go_on_by_themselves() {
    let w = world().await;
    let waiting = w.ask("Compare the trains to Rome").await;
    let working = w.ask("Read the long report").await;
    w.begin(&working).await;
    let kept = w.ask("Something for later").await;
    runs::pause(&w.db, w.me, kept.run_id).await.unwrap();

    let now = w.urgent("Where is my passport?").await.unwrap();
    assert_eq!(w.state(&waiting).await, lets(&now), "it had not begun");
    let run = w.run(&working).await;
    assert!(
        run.status == "running" && run.pause_requested,
        "it ends its step first"
    );
    assert_eq!(run.gives_way_to_request.as_deref(), Some("Where is my passport?"));
    w.work(&working).await;
    assert_eq!(w.state(&working).await, lets(&now));

    w.work(&now).await;
    assert_eq!(w.run(&now).await.status, "succeeded");
    assert_eq!(w.state(&waiting).await, queued());
    assert_eq!(w.state(&working).await, queued());
    assert_eq!(
        (w.jobs(&waiting).await, w.jobs(&working).await),
        (1, 1),
        "one job each, whatever was left of the first one"
    );
    assert_eq!(
        w.state(&kept).await,
        ("paused".into(), None),
        "the person paused it: it is theirs to continue"
    );
}

#[tokio::test]
async fn one_that_did_not_stop_in_time_goes_on_as_if_nothing_was_asked() {
    let w = world().await;
    let working = w.ask("Read the long report").await;
    w.begin(&working).await;
    let now = w.urgent("Where is my passport?").await.unwrap();
    w.work(&now).await;
    let run = w.run(&working).await;
    assert_eq!(
        (run.status.as_str(), run.pause_requested, run.gives_way_to),
        ("running", false, None)
    );
    // It had read that it must stop just before that.
    runs::park_paused(&w.db, w.me, working.run_id).await.unwrap();
    assert_eq!(
        w.state(&working).await,
        queued(),
        "never left waiting for nothing"
    );
}

#[tokio::test]
async fn only_as_many_as_needed_stop_when_the_person_prefers_so() {
    let w = world().await;
    w.prefers("needed").await;
    let mut others = vec![w.ask("One").await, w.ask("Two").await];
    let first = w.urgent("Quick one").await.unwrap();
    for o in &others {
        assert_eq!(w.state(o).await, queued(), "there was room");
    }
    w.work(&first).await;

    others.push(w.ask("Three").await);
    others.push(w.ask("Four").await);
    others.push(w.ask("Five").await);
    // The third is an automation: it leaves before what the person asked.
    sqlx::query("UPDATE runs SET trigger = 'automation' WHERE id = $1")
        .bind(others[2].run_id)
        .execute(w.db.system())
        .await
        .unwrap();
    let refused = runs::start(
        &w.db,
        w.me,
        StartRun {
            text: "Six".into(),
            ..StartRun::default()
        },
    )
    .await;
    assert!(refused.is_err(), "as many as they may are in progress");
    let now = w.urgent("This one cannot wait").await.unwrap();
    let mut stopped = Vec::new();
    for (n, o) in others.iter().enumerate() {
        if w.state(o).await == lets(&now) {
            stopped.push(n);
        }
    }
    assert_eq!(stopped.len(), 2, "four work at once: five and this one, less two");
    assert!(stopped.contains(&2), "{stopped:?}");
}

#[tokio::test]
async fn made_to_go_on_by_hand_it_does_not_give_way_again() {
    let w = world().await;
    let other = w.ask("Read the long report").await;
    let now = w.urgent("Where is my passport?").await.unwrap();
    assert_eq!(w.state(&other).await, lets(&now));
    runs::resume(&w.db, w.me, other.run_id).await.unwrap();
    assert_eq!(w.state(&other).await, queued());
    let again = w.urgent("And my ticket?").await.unwrap();
    assert_eq!(w.state(&other).await, queued());
    assert_eq!(w.state(&again).await, queued());
}

#[tokio::test]
async fn paused_by_hand_it_stays_paused() {
    let w = world().await;
    let other = w.ask("Read the long report").await;
    let now = w.urgent("Where is my passport?").await.unwrap();
    runs::pause(&w.db, w.me, other.run_id).await.unwrap();
    w.work(&now).await;
    assert_eq!(w.state(&other).await, ("paused".into(), None));
}

#[tokio::test]
async fn an_urgent_one_that_waits_or_stops_lets_the_others_go_on() {
    let w = world().await;
    let other = w.ask("Read the long report").await;
    let now = w.urgent("Book the train").await.unwrap();
    w.begin(&now).await;
    runs::park(&w.db, w.me, now.run_id, RunStatus::WaitingUser, json!({}))
        .await
        .unwrap();
    assert_eq!(w.state(&other).await, queued(), "it waits for the person");

    let stopped = w.urgent("Find a hotel").await.unwrap();
    assert_eq!(w.state(&other).await, lets(&stopped));
    runs::cancel(&w.db, w.me, stopped.run_id).await.unwrap();
    assert_eq!(w.state(&other).await, queued());
}

#[tokio::test]
async fn two_urgent_requests_work_side_by_side() {
    let w = world().await;
    let other = w.ask("Read the long report").await;
    let first = w.urgent("Where is my passport?").await.unwrap();
    let second = w.urgent("Where is my ticket?").await.unwrap();
    assert_eq!(w.state(&first).await, queued());
    w.work(&first).await;
    assert_eq!(w.state(&other).await, lets(&second), "the second one is not done");
    w.work(&second).await;
    assert_eq!(w.state(&other).await, queued());
}

#[tokio::test]
async fn what_waits_for_a_request_that_is_gone_is_found_again() {
    let w = world().await;
    let other = w.ask("Read the long report").await;
    let now = w.urgent("Where is my passport?").await.unwrap();
    // The server stopped before it could tell the others.
    sqlx::query("UPDATE runs SET status = 'failed', finished_at = now() WHERE id = $1")
        .bind(now.run_id)
        .execute(w.db.system())
        .await
        .unwrap();
    assert_eq!(w.state(&other).await, lets(&now));
    runs::settle_lost(&w.db).await.unwrap();
    assert_eq!(w.state(&other).await, queued());
}

#[tokio::test]
async fn a_request_already_sent_becomes_urgent_or_not_any_more() {
    let w = world().await;
    let other = w.ask("Read the long report").await;
    let now = w.ask("Where is my passport?").await;
    assert!(
        urgent::set(&w.db, w.me, now.run_id, true).await.unwrap().urgent,
        "marked"
    );
    assert_eq!(w.state(&other).await, lets(&now));
    // The one that gave way is the one that cannot wait, after all.
    urgent::set(&w.db, w.me, other.run_id, true).await.unwrap();
    assert_eq!(w.state(&other).await, queued());
    assert_eq!(w.state(&now).await, queued());
    urgent::set(&w.db, w.me, now.run_id, false).await.unwrap();
    assert!(!w.run(&now).await.urgent);
    w.work(&other).await;
    assert!(
        urgent::set(&w.db, w.me, other.run_id, true).await.is_err(),
        "it is over"
    );
}

#[tokio::test]
async fn what_a_private_request_was_asked_is_written_nowhere_else() {
    let w = world().await;
    let other = w.ask("Read the long report").await;
    let input = StartRun {
        text: "My secret illness".into(),
        urgent: true,
        private: Some(Private::Blank),
        ..StartRun::default()
    };
    let (now, _) = runs::start(&w.db, w.me, input).await.unwrap();
    let run = w.run(&other).await;
    assert_eq!((run.gives_way_to, run.gives_way_to_request), (Some(now.id), None));
    let said: String =
        sqlx::query_scalar("SELECT string_agg(payload::text, ' ') FROM run_events WHERE run_id = $1")
            .bind(other.run_id)
            .fetch_one(w.db.system())
            .await
            .unwrap();
    assert!(
        said.contains("gives_way_to") && !said.contains("secret"),
        "{said}"
    );
}

#[tokio::test]
async fn turned_off_nothing_is_urgent() {
    let w = world().await;
    w.prefers("off").await;
    let other = w.ask("Read the long report").await;
    let e = w.urgent("Where is my passport?").await.unwrap_err();
    assert_eq!(
        (e.fields[0].field.as_str(), e.fields[0].code.as_str()),
        ("urgent", "urgent_off")
    );
    assert_eq!(w.state(&other).await, queued());
}
