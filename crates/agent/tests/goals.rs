#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Goals the assistant keeps at (ADR-0193), against a real database: one turn after the other in one conversation,
//! checked after each, until it is reached, the turns are used up or the person is needed; and never without an end.

mod common;

use bragnan_agent::goals::{self, Goal, MAX_OPEN, NewGoal, State, Stats, TRIES, Verdict};
use bragnan_agent::learning::Learner;
use bragnan_agent::memory::Embedders;
use bragnan_agent::private::Private;
use bragnan_agent::runs::{self, Outcome, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_agent::{policy, reliability::Reliability};
use bragnan_core::config::{Learning, Mode};
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use common::{env, seed};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn learner() -> Learner {
    Learner {
        envelope: env(),
        mode: Mode::Test,
        embedders: Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-none")),
        reliability: Reliability::NONE,
        learning: Learning::Off.into(),
    }
}

/// A goal whose checks answer `verdict`: the offline model says what follows `[[say]]`.
fn words(goal: &str, verdict: &str, note: &str) -> String {
    format!("{goal} [[say]] {}", json!({ "verdict": verdict, "note": note }))
}

async fn give(db: &Db, me: Scope, goal: String, turns: i16) -> Uuid {
    let mut tx = db.scoped(me).await.unwrap();
    let new = NewGoal {
        goal,
        done_when: Some("The table is whole.".into()),
        turns: Some(turns),
    };
    let id = goals::create(&mut tx, me, new, None, true).await.unwrap();
    tx.commit().await.unwrap();
    id
}

async fn seen(db: &Db, me: Scope, id: Uuid) -> Goal {
    let mut tx = db.scoped(me).await.unwrap();
    goals::get(&mut tx, id).await.unwrap()
}

/// From now on, its checks answer this.
async fn says(db: &Db, id: Uuid, text: String) {
    sqlx::query("UPDATE goals SET goal = $2 WHERE id = $1")
        .bind(id)
        .bind(text)
        .execute(db.system())
        .await
        .unwrap();
}

fn last(g: &Goal) -> Uuid {
    g.done.last().unwrap().run_id.unwrap()
}

/// Its turn under way ends, and is checked.
async fn turn_ends(db: &Db, me: Scope, id: Uuid) -> Goal {
    let run = last(&seen(db, me, id).await);
    runs::finish(db, me, run, Outcome::Succeeded).await.unwrap();
    goals::after(db, run).await.unwrap();
    assert_eq!(seen(db, me, id).await.state, State::Checking);
    goals::check_now(db, &learner(), me, id, run).await.unwrap();
    seen(db, me, id).await
}

async fn told(db: &Db, me: Scope) -> Vec<(String, String)> {
    let mut tx = db.scoped(me).await.unwrap();
    sqlx::query_as(
        "SELECT kind, coalesce(body, '') FROM notifications WHERE kind LIKE 'goal.%' ORDER BY created_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

async fn begun(db: &Db) -> u64 {
    goals::tick(db, true, now()).await.unwrap().started
}

#[tokio::test]
async fn a_goal_goes_on_in_its_conversation_until_it_is_reached() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let id = give(&db, ada, words("Compare the bikes", "go_on", "Two are left."), 10).await;

    // Turned off for everyone, nothing begins.
    assert_eq!(goals::tick(&db, false, now()).await.unwrap(), Stats::default());
    assert_eq!((begun(&db).await, begun(&db).await), (1, 0));
    let first = seen(&db, ada, id).await;
    assert_eq!((first.state, first.turns), (State::Working, 1));

    let after = turn_ends(&db, ada, id).await;
    assert_eq!(
        (after.state, after.note.as_deref()),
        (State::Waiting, Some("Two are left."))
    );
    assert_eq!(after.done[0].verdict, Some(Verdict::GoOn));
    assert_eq!(begun(&db).await, 1);
    let second = seen(&db, ada, id).await;
    assert_eq!((second.turns, second.conversation_id), (2, first.conversation_id));
    let (asked, trigger): (String, String) = sqlx::query_as(
        "SELECT m.content, r.trigger FROM runs r JOIN messages m ON m.id = r.input_message_id WHERE r.id = $1",
    )
    .bind(last(&second))
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(trigger, goals::TRIGGER);
    assert!(
        asked.starts_with("Go on towards this goal (turn 2 of 10): Compare the bikes"),
        "{asked}"
    );
    assert!(
        asked.ends_with("It is reached when: The table is whole."),
        "{asked}"
    );
    // Its words come from the person alone: what the check said is not among them.
    assert!(told(&db, ada).await.is_empty());

    says(
        &db,
        id,
        words("Compare the bikes", "reached", "The table has ten bikes."),
    )
    .await;
    let over = turn_ends(&db, ada, id).await;
    assert_eq!(over.state, State::Reached);
    assert!(over.finished_at.is_some());
    assert_eq!(
        told(&db, ada).await,
        [("goal.reached".into(), "The table has ten bikes.".into())]
    );
    assert_eq!(begun(&db).await, 0);
}

/// ADR-0127: a goal that is never reached ends by itself.
#[tokio::test]
async fn the_turns_are_counted() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let id = give(&db, ada, words("Find the end of pi", "go_on", "Not yet."), 3).await;
    let mut turns = 0;
    for _ in 0..8 {
        if begun(&db).await == 0 {
            break;
        }
        turns += 1;
        turn_ends(&db, ada, id).await;
    }
    assert_eq!(turns, 3);
    let g = seen(&db, ada, id).await;
    assert_eq!((g.state, g.reason.as_deref()), (State::Paused, Some("turns")));
    assert_eq!(told(&db, ada).await.len(), 1);

    // The person gives it more.
    let mut tx = db.scoped(ada).await.unwrap();
    let g = goals::resume(&mut tx, id, true).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!((g.state, g.max_turns), (State::Waiting, 3 + goals::TURNS));
    assert_eq!(begun(&db).await, 1);
}

#[tokio::test]
async fn it_stops_when_the_person_is_needed_or_something_fails() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let id = give(&db, ada, words("Book the hall", "needs_person", "Which day?"), 5).await;
    begun(&db).await;
    let g = turn_ends(&db, ada, id).await;
    assert_eq!(
        (g.state, g.reason.as_deref()),
        (State::Paused, Some("needs_person"))
    );
    assert_eq!(
        told(&db, ada).await,
        [("goal.paused".into(), "Which day?".into())]
    );

    // A request that fails is not made again by itself.
    let resume = || async {
        let mut tx = db.scoped(ada).await.unwrap();
        goals::resume(&mut tx, id, true).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(begun(&db).await, 1);
        last(&seen(&db, ada, id).await)
    };
    let run = resume().await;
    let failed = Outcome::Failed {
        code: "provider_error".into(),
        message: "No.".into(),
    };
    runs::finish(&db, ada, run, failed).await.unwrap();
    assert_eq!(
        goals::tick(&db, true, now()).await.unwrap(),
        Stats { started: 0, ended: 1 }
    );
    assert_eq!(seen(&db, ada, id).await.reason.as_deref(), Some("failed"));

    // A check that says nothing, or that nobody makes any more, does not go on blindly.
    says(&db, id, "Book the hall [[say]] perhaps".into()).await;
    resume().await;
    let g = turn_ends(&db, ada, id).await;
    assert_eq!((g.state, g.reason.as_deref()), (State::Paused, Some("unchecked")));
    let run = resume().await;
    runs::finish(&db, ada, run, Outcome::Succeeded).await.unwrap();
    goals::after(&db, run).await.unwrap();
    assert_eq!(goals::tick(&db, true, now()).await.unwrap(), Stats::default());
    sqlx::query("UPDATE jobs SET status = 'dead' WHERE kind = $1")
        .bind(goals::CHECK_KIND)
        .execute(db.system())
        .await
        .unwrap();
    assert_eq!(
        goals::tick(&db, true, now()).await.unwrap(),
        Stats { started: 0, ended: 1 }
    );
    assert_eq!(seen(&db, ada, id).await.reason.as_deref(), Some("unchecked"));
    assert_eq!(told(&db, ada).await.len(), 4);
}

/// ADR-0127: with something that always fails, the tries are counted, and they end.
#[tokio::test]
async fn a_turn_that_cannot_begin_is_given_up() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let id = give(&db, ada, "Sort the photos".into(), 5).await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN IF NEW.trigger = 'goal' THEN RAISE EXCEPTION 'no'; END IF; RETURN NEW; END $$;
         CREATE TRIGGER refuse BEFORE INSERT ON runs FOR EACH ROW EXECUTE FUNCTION refuse();",
    )
    .execute(db.system())
    .await
    .unwrap();
    let mut tries = 0;
    for hour in 1..12 {
        let before = seen(&db, ada, id).await.state;
        let s = goals::tick(&db, true, now() + Duration::hours(hour))
            .await
            .unwrap();
        assert_eq!(s.started, 0);
        tries += i16::from(before == State::Waiting);
    }
    assert_eq!(tries, TRIES);
    let g = seen(&db, ada, id).await;
    assert_eq!((g.state, g.reason.as_deref()), (State::Paused, Some("failed")));
}

#[tokio::test]
async fn paused_it_ends_its_turn_and_given_up_it_stops_at_once() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    let id = give(&db, ada, words("Read the archive", "go_on", "More."), 5).await;
    begun(&db).await;
    let run = last(&seen(&db, ada, id).await);
    let mut tx = db.scoped(ada).await.unwrap();
    goals::pause(&mut tx, id).await.unwrap();
    assert_eq!(
        goals::delete(&mut tx, id).await.unwrap_err().kind,
        ErrorKind::Conflict
    );
    tx.commit().await.unwrap();
    runs::finish(&db, ada, run, Outcome::Succeeded).await.unwrap();
    goals::after(&db, run).await.unwrap();
    assert_eq!(goals::tick(&db, true, now()).await.unwrap(), Stats::default());
    let g = seen(&db, ada, id).await;
    assert_eq!((g.state, g.reason.as_deref()), (State::Paused, Some("you")));

    let mut tx = db.scoped(ada).await.unwrap();
    goals::resume(&mut tx, id, true).await.unwrap();
    tx.commit().await.unwrap();
    begun(&db).await;
    let run = last(&seen(&db, ada, id).await);
    // Nobody else sees it, nor stops it.
    assert_eq!(
        goals::stop(&db, bob, id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert_eq!(goals::stop(&db, ada, id).await.unwrap().state, State::Stopped);
    let stopping: bool =
        sqlx::query_scalar("SELECT cancel_requested OR status = 'cancelled' FROM runs WHERE id = $1")
            .bind(run)
            .fetch_one(db.system())
            .await
            .unwrap();
    assert!(stopping);
    assert_eq!(begun(&db).await, 0);
    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(
        goals::resume(&mut tx, id, true).await.unwrap_err().kind,
        ErrorKind::Conflict
    );
    goals::delete(&mut tx, id).await.unwrap();
    assert!(goals::list(&mut tx).await.unwrap().is_empty());
}

/// Nobody looked at it in between: what one turn read outside still counts for the next.
#[tokio::test]
async fn what_an_earlier_turn_read_outside_still_counts() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let id = give(&db, ada, words("Follow the news", "go_on", "More."), 5).await;
    begun(&db).await;
    let first = last(&seen(&db, ada, id).await);
    sqlx::query(
        "INSERT INTO run_steps (id, tenant_id, run_id, kind, status, title, tool, started_at)
         VALUES ($1, $2, $3, 'tool', 'succeeded', 'Read a page', 'web_read', now())",
    )
    .bind(Uuid::now_v7())
    .bind(ada.tenant_id)
    .bind(first)
    .execute(db.system())
    .await
    .unwrap();
    turn_ends(&db, ada, id).await;
    begun(&db).await;
    let second = last(&seen(&db, ada, id).await);
    assert_ne!(first, second);
    let mut tx = db.scoped(ada).await.unwrap();
    let outside = policy::read_outside_content(&mut tx, second, &["web_read".into()])
        .await
        .unwrap();
    let other = policy::read_outside_content(&mut tx, second, &["mail_read".into()])
        .await
        .unwrap();
    assert_eq!((outside, other), (true, false));
}

async fn call(db: &Db, me: Scope, run: Uuid, tool: &str, args: Value) -> Result<String, String> {
    let ctx = ToolCtx {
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
    };
    let tools = Registry::builtin();
    let out = tools.get(tool).unwrap().call(ctx, args).await;
    out.map(|o| o.content).map_err(|e| format!("{e:?}"))
}

#[tokio::test]
async fn given_in_a_conversation_the_request_is_its_first_turn() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let input = StartRun {
        text: "Go on until the table is whole".into(),
        ..Default::default()
    };
    let run = runs::start(&db, ada, input).await.unwrap().0;
    let goal = json!({ "goal": words("Make the table", "go_on", "One row is left."), "turns": 4 });
    let said = call(&db, ada, run.id, "set_goal", goal.clone()).await.unwrap();
    assert!(said.contains("turn 1 of 4"), "{said}");
    // One at a time in a conversation.
    call(&db, ada, run.id, "set_goal", goal.clone())
        .await
        .unwrap_err();
    let id: Uuid = sqlx::query_scalar("SELECT id FROM goals")
        .fetch_one(db.system())
        .await
        .unwrap();
    let g = seen(&db, ada, id).await;
    assert_eq!(
        (g.state, g.turns, g.conversation_id, last(&g)),
        (State::Working, 1, Some(run.conversation_id), run.id)
    );
    turn_ends(&db, ada, id).await;
    assert_eq!(begun(&db).await, 1);
    let second = last(&seen(&db, ada, id).await);
    // What runs without the person gives itself nothing more to do.
    let refused = call(&db, ada, second, "set_goal", goal).await.unwrap_err();
    assert!(refused.contains("without the user"), "{refused}");
    let resumed = json!({ "id": id, "action": "turns", "turns": 50 });
    call(&db, ada, second, "change_goal", resumed.clone())
        .await
        .unwrap_err();
    // The person asks for it in another request.
    let input = StartRun {
        text: "Fifty turns for the table".into(),
        ..Default::default()
    };
    let other = runs::start(&db, ada, input).await.unwrap().0.id;
    call(&db, ada, other, "change_goal", resumed).await.unwrap();
    assert_eq!(seen(&db, ada, id).await.max_turns, 50);
    let list = call(&db, ada, other, "list_goals", json!({})).await.unwrap();
    assert!(
        list.contains("turn 2 of 50") && list.contains("One row is left."),
        "{list}"
    );
}

#[tokio::test]
async fn a_message_can_be_the_goal_and_its_request_the_first_turn() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let ask = |text: String, conversation_id: Option<Uuid>, private: Option<Private>| {
        let input = StartRun {
            text,
            conversation_id,
            private,
            goal: Some(goals::Towards::Said),
            ..Default::default()
        };
        runs::start(&db, ada, input)
    };
    let why = |e: bragnan_core::Error| (e.kind, e.fields[0].code.clone());
    let conflict = |code: &str| (ErrorKind::Conflict, code.to_owned());

    let wanted = words("Compare ten bikes", "go_on", "Nine are left.");
    let run = ask(wanted.clone(), None, None).await.unwrap().0;
    // The person's own request: what they choose for it holds, as for any other.
    assert_eq!(run.trigger, "user");
    let id: Uuid = sqlx::query_scalar("SELECT id FROM goals")
        .fetch_one(db.system())
        .await
        .unwrap();
    let g = seen(&db, ada, id).await;
    assert_eq!(
        (g.goal.as_str(), g.state, g.turns),
        (wanted.as_str(), State::Working, 1)
    );
    assert_eq!((g.max_turns, last(&g)), (goals::TURNS, run.id));

    let here = Some(run.conversation_id);
    let again = ask("And ten cars".into(), here, None).await.unwrap_err();
    assert_eq!(why(again), conflict("goal_under_way"));
    // Refused, nothing of the message is kept.
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM runs")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(runs, 1);
    let private = ask("Ten cars".into(), None, Some(Private::Blank))
        .await
        .unwrap_err();
    assert_eq!(why(private), conflict("goal_private"));

    turn_ends(&db, ada, id).await;
    assert_eq!(begun(&db).await, 1);
    assert_eq!(seen(&db, ada, id).await.turns, 2);

    // A long message is whole in its conversation; the goal is its beginning.
    let long = ask("a ".repeat(3000), None, None).await.unwrap().0;
    let kept: String = sqlx::query_scalar(
        "SELECT g.goal FROM goals g JOIN goal_turns t ON t.goal_id = g.id WHERE t.run_id = $1",
    )
    .bind(long.id)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert!(kept.ends_with('…') && kept.chars().count() <= goals::MAX_WORDS);
}

#[tokio::test]
async fn what_is_refused_says_why() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let refused = |goal: &str, turns: i16, on: bool| {
        let (db, goal) = (db.clone(), goal.to_owned());
        async move {
            let mut tx = db.scoped(ada).await.unwrap();
            let new = NewGoal {
                goal,
                done_when: None,
                turns: Some(turns),
            };
            let e = goals::create(&mut tx, ada, new, None, on).await.unwrap_err();
            (e.kind, e.fields.first().map(|f| f.code.clone()))
        }
    };
    let code = |c: &str| (ErrorKind::Validation, Some(c.to_owned()));
    assert_eq!(refused("  ", 5, true).await, code("required"));
    assert_eq!(refused(&"a".repeat(2001), 5, true).await, code("too_long"));
    assert_eq!(refused("Read", 0, true).await, code("out_of_range"));
    assert_eq!(refused("Read", 51, true).await, code("out_of_range"));
    assert_eq!(refused("Read", 5, false).await, (ErrorKind::Forbidden, None));
    for n in 0..MAX_OPEN {
        give(&db, ada, format!("Goal {n}"), 5).await;
    }
    assert_eq!(refused("One more", 5, true).await, code("too_many"));
    // One turn at a time for a person, whatever they gave.
    assert_eq!((begun(&db).await, begun(&db).await), (1, 0));
}
