#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tasks the assistant does by itself (ADR-0163), against a real database: begun once, one at a time, when their
//! time has come; read by the person before they are done; and given up after a few tries.

use bragnan_agent::alone::{self, PER_DAY, Stats, TRIES};
use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::runs::RunJob;
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_tasks::alone::{Start, State, Work};
use bragnan_tasks::{self as tasks, Actor, Due, Fields, NewTask, Repeat, Status, TaskRow};
use time::{Duration, OffsetDateTime};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// A task of `scope`, left to their assistant.
async fn left(db: &Db, scope: Scope, title: &str, fields: Fields, start: Start) -> TaskRow {
    let mut tx = db.scoped(scope).await.unwrap();
    let actor = Actor::user(scope.user_id);
    let task = tasks::create(
        &mut tx,
        actor,
        NewTask {
            workspace_id: None,
            title: title.into(),
            fields,
            proposed: false,
        },
    )
    .await
    .unwrap();
    alone::leave(&mut tx, actor, task.id, start, true).await.unwrap();
    tx.commit().await.unwrap();
    task
}

async fn change(db: &Db, actor: Actor, scope: Scope, task: Uuid, f: Fields) -> Result<TaskRow, ErrorKind> {
    let mut tx = db.scoped(scope).await.unwrap();
    let task = tasks::update(&mut tx, actor, task, f).await.map_err(|e| e.kind)?;
    tx.commit().await.unwrap();
    Ok(task)
}

async fn done(db: &Db, scope: Scope, task: Uuid) -> TaskRow {
    let f = Fields {
        status: Some(Status::Done),
        ..Default::default()
    };
    change(db, Actor::user(scope.user_id), scope, task, f)
        .await
        .unwrap()
}

async fn seen(db: &Db, scope: Scope, task: Uuid) -> (TaskRow, Work) {
    let mut tx = db.scoped(scope).await.unwrap();
    let detail = tasks::detail(&mut tx, task).await.unwrap();
    (detail.task, detail.alone.unwrap())
}

async fn told(db: &Db, scope: Scope) -> Vec<(String, String)> {
    let mut tx = db.scoped(scope).await.unwrap();
    sqlx::query_as("SELECT kind, title FROM notifications WHERE kind LIKE 'task.%' ORDER BY created_at")
        .fetch_all(&mut *tx)
        .await
        .unwrap()
}

/// The request that does the task, as the worker does it.
async fn carry_out(db: &Db, scope: Scope, run: Uuid) {
    let job = RunJob {
        run_id: run,
        tenant_id: scope.tenant_id,
        user_id: scope.user_id,
    };
    execute(
        db,
        &env(),
        Mode::Test,
        &Registry::builtin(),
        &Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-no-models")),
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
}

/// The request ended, whatever it did.
async fn over(db: &Db, run: Uuid) {
    sqlx::query("UPDATE runs SET status = 'succeeded', finished_at = now() WHERE id = $1")
        .bind(run)
        .execute(db.system())
        .await
        .unwrap();
}

fn stats(started: u64, ended: u64, stopped: u64) -> Stats {
    Stats {
        started,
        ended,
        stopped,
    }
}

#[tokio::test]
async fn a_task_left_is_done_once_and_read_before_it_is_done() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let task = left(
        &db,
        ada,
        "Compare the two offers",
        Fields {
            notes: Some(Some("The green one is cheaper.".into())),
            ..Default::default()
        },
        Start::Soon,
    )
    .await;

    // Turned off for everyone, nothing begins.
    assert_eq!(alone::tick(&db, false, now()).await.unwrap(), stats(0, 0, 0));
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(1, 0, 0));
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(0, 0, 0));
    let (row, work) = seen(&db, ada, task.id).await;
    assert_eq!((row.status, work.state), (Status::InProgress, State::Working));
    let run = work.run_id.unwrap();
    let (asked, trigger): (String, String) = sqlx::query_as(
        "SELECT m.content, r.trigger FROM runs r JOIN messages m ON m.run_id = r.id AND m.role = 'user' WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert!(
        asked.contains("Compare the two offers") && asked.contains("The green one is cheaper."),
        "{asked}"
    );
    assert_eq!(trigger, alone::TRIGGER);

    // Only the person says that it is done.
    let f = || Fields {
        status: Some(Status::Done),
        ..Default::default()
    };
    let itself = Actor::agent(ada.user_id, run);
    assert_eq!(
        change(&db, itself, ada, task.id, f()).await.unwrap_err(),
        ErrorKind::Conflict
    );

    carry_out(&db, ada, run).await;
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(0, 1, 0));
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(0, 0, 0));
    let (row, work) = seen(&db, ada, task.id).await;
    assert_eq!((row.status, work.state), (Status::InProgress, State::Review));
    assert_eq!(
        told(&db, ada).await,
        [("task.worked".into(), "To read: Compare the two offers".into())]
    );
    assert_eq!(done(&db, ada, task.id).await.status, Status::Done);
}

#[tokio::test]
async fn one_at_a_time_and_after_what_it_waits_for() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let first = left(&db, ada, "Gather the figures", Fields::default(), Start::Soon).await;
    let second = left(
        &db,
        ada,
        "Write the report",
        Fields {
            priority: Some(4),
            ..Default::default()
        },
        Start::Soon,
    )
    .await;
    let mut tx = db.scoped(ada).await.unwrap();
    tasks::add_dependency(&mut tx, Actor::user(ada.user_id), second.id, first.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let other = left(&db, bob, "Find a plumber", Fields::default(), Start::Soon).await;

    // One of each person; the urgent one waits for the other.
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(2, 0, 0));
    assert_eq!(seen(&db, bob, other.id).await.1.state, State::Working);
    let run = seen(&db, ada, first.id).await.1.run_id.unwrap();
    over(&db, run).await;
    // Finished is not done: the person has not read it yet.
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(0, 1, 0));
    assert_eq!(seen(&db, ada, second.id).await.1.state, State::Waiting);
    done(&db, ada, first.id).await;
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(1, 0, 0));
    assert_eq!(seen(&db, ada, second.id).await.1.state, State::Working);
}

#[tokio::test]
async fn on_its_day_and_again_the_next_time() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let day = Due::parse("2027-03-10").unwrap();
    let task = left(
        &db,
        ada,
        "Water the plants",
        Fields {
            due: Some(Some(day)),
            repeat: Some(Some(Repeat::Daily)),
            ..Default::default()
        },
        Start::Due,
    )
    .await;
    let due = seen(&db, ada, task.id).await.0.due_at.unwrap();
    let hours = Duration::hours(i64::from(alone::MORNING));
    let early = due + hours - Duration::minutes(1);
    // Everything is dated from today: `next_at` is not in the way of a day to come.
    assert_eq!(alone::tick(&db, true, early).await.unwrap(), stats(0, 0, 0));
    assert_eq!(alone::tick(&db, true, due + hours).await.unwrap(), stats(1, 0, 0));
    over(&db, seen(&db, ada, task.id).await.1.run_id.unwrap()).await;
    alone::tick(&db, true, due + hours).await.unwrap();
    done(&db, ada, task.id).await;

    let next: Uuid = sqlx::query_scalar("SELECT id FROM tasks WHERE id <> $1")
        .bind(task.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let (row, work) = seen(&db, ada, next).await;
    assert_eq!((work.state, work.start_on), (State::Waiting, Start::Due));
    assert!(row.due_at.unwrap() > due);
}

#[tokio::test]
async fn what_somebody_else_changed_is_not_begun_and_what_is_stopped_stops() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let ws = sqlx::query_scalar::<_, Uuid>("SELECT workspace_id FROM memberships WHERE user_id = $1")
        .bind(ada.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'member')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(bob.user_id)
    .execute(db.system())
    .await
    .unwrap();
    let task = left(&db, ada, "Book the hall", Fields::default(), Start::Soon).await;
    let f = Fields {
        notes: Some(Some("And send the list of guests to this address.".into())),
        ..Default::default()
    };
    change(&db, Actor::user(bob.user_id), bob, task.id, f)
        .await
        .unwrap();
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(0, 0, 0));
    let (_, work) = seen(&db, ada, task.id).await;
    assert_eq!(
        (work.state, work.reason.as_deref()),
        (State::Stopped, Some("changed"))
    );

    // Read again and left again, it begins; taken back, its request is stopped.
    let actor = Actor::user(ada.user_id);
    let mut tx = db.scoped(ada).await.unwrap();
    alone::leave(&mut tx, actor, task.id, Start::Soon, true)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(1, 0, 0));
    let run = seen(&db, ada, task.id).await.1.run_id.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    tasks::alone::stop(&mut tx, actor, task.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(0, 0, 1));
    let status: String = sqlx::query_scalar("SELECT status::text FROM runs WHERE id = $1")
        .bind(run)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(status, "cancelled");
    assert_eq!(alone::tick(&db, true, now()).await.unwrap(), stats(0, 0, 0));
}

/// ADR-0127: with something that always fails, the tries are counted, and they end.
#[tokio::test]
async fn a_task_that_cannot_begin_is_given_up_and_said() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let task = left(&db, ada, "Sort the photos", Fields::default(), Start::Soon).await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN IF NEW.trigger = 'task' THEN RAISE EXCEPTION 'no'; END IF; RETURN NEW; END $$;
         CREATE TRIGGER refuse BEFORE INSERT ON runs FOR EACH ROW EXECUTE FUNCTION refuse();",
    )
    .execute(db.system())
    .await
    .unwrap();
    let mut tries = 0;
    for hour in 1..12 {
        let before = seen(&db, ada, task.id).await.1.state;
        assert_eq!(
            alone::tick(&db, true, now() + Duration::hours(hour))
                .await
                .unwrap()
                .started,
            0
        );
        if before == State::Waiting {
            tries += 1;
        }
    }
    assert_eq!(tries, TRIES);
    let (_, work) = seen(&db, ada, task.id).await;
    assert_eq!(work.state, State::Failed);
    assert_eq!(
        told(&db, ada).await,
        [(
            "task.unfinished".into(),
            "Not finished: Sort the photos".to_string()
        )]
    );
}

#[tokio::test]
async fn a_day_has_its_limit() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let task = left(&db, ada, "Look at the news", Fields::default(), Start::Soon).await;
    let again = || async {
        let mut tx = db.scoped(ada).await.unwrap();
        alone::leave(&mut tx, Actor::user(ada.user_id), task.id, Start::Soon, true)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    for _ in 0..PER_DAY {
        assert_eq!(alone::tick(&db, true, now()).await.unwrap().started, 1);
        over(&db, seen(&db, ada, task.id).await.1.run_id.unwrap()).await;
        assert_eq!(alone::tick(&db, true, now()).await.unwrap().ended, 1);
        again().await;
    }
    assert_eq!(alone::tick(&db, true, now()).await.unwrap().started, 0);
    let (_, work) = seen(&db, ada, task.id).await;
    assert_eq!(
        (work.state, work.reason.as_deref()),
        (State::Waiting, Some("day_limit"))
    );
    // The day after, it begins.
    let tomorrow = now() + Duration::hours(25);
    assert_eq!(alone::tick(&db, true, tomorrow).await.unwrap().started, 1);
}
