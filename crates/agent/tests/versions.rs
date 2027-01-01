#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Versions of a conversation (ADR-0199): what each one knows, and which one the conversation goes on from.

mod common;

use bragnan_agent::board::{self, Part, Topic};
use bragnan_agent::memory::{self, Refile};
use bragnan_agent::requests::{self, TopicsQuery};
use bragnan_agent::runs::{self, Outcome, Run, StartRun};
use bragnan_agent::versions;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_memory::contexts;
use common::seed;
use uuid::Uuid;

async fn start(db: &Db, scope: Scope, input: StartRun) -> Result<Run, Error> {
    runs::start(db, scope, input).await.map(|(run, _)| run)
}

/// Asked in a topic, and over.
async fn ask(db: &Db, scope: Scope, topic: Uuid, text: &str) -> Run {
    let input = StartRun {
        text: text.into(),
        context_id: Some(topic),
        ..Default::default()
    };
    over(db, scope, start(db, scope, input).await.unwrap()).await
}

/// Asked again in other words, and over.
async fn again(db: &Db, scope: Scope, edits: Uuid, text: &str) -> Run {
    let input = StartRun {
        text: text.into(),
        edits: Some(edits),
        ..Default::default()
    };
    over(db, scope, start(db, scope, input).await.unwrap()).await
}

async fn over(db: &Db, scope: Scope, run: Run) -> Run {
    runs::begin(db, scope, run.id).await.unwrap();
    // What the executor does once it knows the topic.
    let mut tx = db.scoped(scope).await.unwrap();
    sqlx::query(
        "UPDATE messages m SET context_id = r.context_id FROM runs r WHERE r.id = $1 AND m.id = r.input_message_id",
    )
    .bind(run.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    runs::finish(db, scope, run.id, Outcome::Succeeded).await.unwrap();
    run
}

async fn topic(db: &Db, scope: Scope, title: &str) -> Uuid {
    let mut tx = db.scoped(scope).await.unwrap();
    let space: Uuid = sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = app_user()")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let c = contexts::create(&mut tx, scope, space, title, "topic", "english", "user")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    c.id
}

async fn shown(db: &Db, scope: Scope, run: Uuid) -> Topic {
    let mut tx = db.scoped(scope).await.unwrap();
    board::topic(&mut tx, run, None).await.unwrap()
}

/// How many questions the only topic holds: on its card, and in the list of every topic.
async fn counted(db: &Db, scope: Scope) -> (i64, i64) {
    let mut tx = db.scoped(scope).await.unwrap();
    let cards = board::cards(&mut tx, board::FOREVER, Part::FIRST).await.unwrap();
    let query = TopicsQuery {
        limit: 10,
        ..Default::default()
    };
    let topics = requests::topics(&mut tx, &query).await.unwrap().topics;
    assert_eq!((cards.len(), topics.len()), (1, 1));
    (cards[0].requests, topics[0].requests)
}

fn asked(topic: &Topic) -> Vec<&str> {
    topic.requests.iter().map(|r| r.question.as_str()).collect()
}

/// What the model reads of the conversation when it answers this request.
async fn known(db: &Db, scope: Scope, run: Uuid) -> Vec<String> {
    let mut tx = db.scoped(scope).await.unwrap();
    let run = runs::get(&mut tx, run).await.unwrap();
    runs::history(&mut tx, &run, run.context_id, None, 100)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.content)
        .collect()
}

async fn choose(db: &Db, scope: Scope, run: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await.unwrap();
    versions::choose(&mut tx, run).await?;
    tx.commit().await.unwrap();
    Ok(())
}

#[tokio::test]
async fn a_message_asked_again_forgets_what_followed_it() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let trip = topic(&db, alice, "Trip").await;
    let one = ask(&db, alice, trip, "I leave on Monday").await;
    let two = ask(&db, alice, trip, "A hotel in Lisbon").await;
    let three = ask(&db, alice, trip, "With a pool").await;

    let porto = again(&db, alice, two.id, "A hotel in Porto").await;
    assert_eq!(
        known(&db, alice, porto.id).await,
        ["I leave on Monday", "A hotel in Porto"]
    );
    let topic = shown(&db, alice, porto.id).await;
    assert_eq!(asked(&topic), ["I leave on Monday", "A hotel in Porto"]);
    assert_eq!(topic.requests[0].versions, Vec::<Uuid>::new());
    assert_eq!(topic.requests[1].versions, [two.id, porto.id]);
    // Two wordings are one question, beside the sphere and in the list of every topic.
    assert_eq!(counted(&db, alice).await, (3, 3));

    // What is asked now goes on from it.
    let quiet = ask(&db, alice, trip, "Somewhere quiet").await;
    assert_eq!(
        known(&db, alice, quiet.id).await,
        ["I leave on Monday", "A hotel in Porto", "Somewhere quiet"]
    );

    // A request of the other version is still read with what surrounded it.
    let first = shown(&db, alice, three.id).await;
    assert_eq!(
        asked(&first),
        ["I leave on Monday", "A hotel in Lisbon", "With a pool"]
    );

    // The person goes back to it, and goes on from there.
    choose(&db, alice, two.id).await.unwrap();
    let back = shown(&db, alice, one.id).await;
    assert_eq!(
        asked(&back),
        ["I leave on Monday", "A hotel in Lisbon", "With a pool"]
    );
    let price = ask(&db, alice, trip, "Under 100 euros").await;
    assert_eq!(
        known(&db, alice, price.id).await,
        [
            "I leave on Monday",
            "A hotel in Lisbon",
            "With a pool",
            "Under 100 euros"
        ]
    );

    // A message with one wording has no version to choose.
    let refused = choose(&db, alice, one.id).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn a_message_asked_anew_is_there_once_with_two_answers() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", true).await;
    let trip = topic(&db, alice, "Trip").await;
    ask(&db, alice, trip, "I leave on Monday").await;
    let input = StartRun {
        text: "A hotel in Lisbon".into(),
        context_id: Some(trip),
        budget_micros: Some(50_000),
        time_limit_min: Some(5),
        research: true,
        ..Default::default()
    };
    let first = start(&db, alice, input).await.unwrap();
    let refused = runs::ask_anew(&db, alice, first.id, None, None, true)
        .await
        .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict, "it is not over");
    let first = over(&db, alice, first).await;
    let refused = runs::ask_anew(&db, bob, first.id, None, None, true)
        .await
        .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound, "it is not theirs");

    let anew = runs::ask_anew(&db, alice, first.id, None, None, true)
        .await
        .unwrap();
    assert_ne!(anew.id, first.id);
    assert_eq!(anew.conversation_id, first.conversation_id);
    // It has what the person gave the first one.
    assert_eq!(
        (anew.budget_micros, anew.time_limit_min, anew.research.as_deref()),
        (Some(50_000), Some(5), Some("person"))
    );
    let anew = over(&db, alice, anew).await;
    assert_eq!(
        known(&db, alice, anew.id).await,
        ["I leave on Monday", "A hotel in Lisbon"]
    );
    let topic = shown(&db, alice, anew.id).await;
    assert_eq!(asked(&topic), ["I leave on Monday", "A hotel in Lisbon"]);
    assert_eq!(topic.requests[1].versions, [first.id, anew.id]);
    // One question for whoever counts them.
    assert_eq!(counted(&db, alice).await, (2, 2));
}

#[tokio::test]
async fn versions_of_one_message_are_beside_each_other_and_others_inside_them() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let trip = topic(&db, alice, "Trip").await;
    let first = ask(&db, alice, trip, "Paris").await;
    let second = again(&db, alice, first.id, "Rome").await;
    let food = ask(&db, alice, trip, "Where to eat?").await;
    // The second wording is changed in its turn: three wordings of one message.
    let third = again(&db, alice, second.id, "Oslo").await;
    let topic = shown(&db, alice, third.id).await;
    assert_eq!(asked(&topic), ["Oslo"]);
    assert_eq!(topic.requests[0].versions, [first.id, second.id, third.id]);

    // A later message is changed inside the second one.
    choose(&db, alice, second.id).await.unwrap();
    let drink = again(&db, alice, food.id, "Where to drink?").await;
    assert_eq!(known(&db, alice, drink.id).await, ["Rome", "Where to drink?"]);
    let topic = shown(&db, alice, drink.id).await;
    assert_eq!(asked(&topic), ["Rome", "Where to drink?"]);
    assert_eq!(topic.requests[0].versions, [first.id, second.id, third.id]);
    assert_eq!(topic.requests[1].versions, [food.id, drink.id]);
}

#[tokio::test]
async fn only_a_message_of_theirs_that_was_answered_is_changed() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", true).await;
    let trip = topic(&db, alice, "Trip").await;
    let input = |edits: Uuid| StartRun {
        text: "Other words".into(),
        edits: Some(edits),
        ..Default::default()
    };
    let going = start(
        &db,
        alice,
        StartRun {
            text: "Slow".into(),
            context_id: Some(trip),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let refused = start(&db, alice, input(going.id)).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict, "it is not over");

    let done = over(&db, alice, going).await;
    let refused = start(&db, bob, input(done.id)).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound, "it is not theirs");

    sqlx::query("UPDATE runs SET trigger = 'automation' WHERE id = $1")
        .bind(done.id)
        .execute(db.system())
        .await
        .unwrap();
    let refused = start(&db, alice, input(done.id)).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict, "nobody wrote it");
}

#[tokio::test]
async fn a_version_that_is_deleted_or_moved_leaves_the_others_as_they_are() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let trip = topic(&db, alice, "Trip").await;
    ask(&db, alice, trip, "I leave on Monday").await;
    let first = ask(&db, alice, trip, "Paris").await;
    let second = again(&db, alice, first.id, "Rome").await;
    let third = again(&db, alice, first.id, "Oslo").await;
    let then = ask(&db, alice, trip, "By train").await;

    // Moved to another topic, it is a request like any other.
    let garden = topic(&db, alice, "Garden").await;
    let mut tx = db.scoped(alice).await.unwrap();
    memory::refile(&mut tx, alice, second.id, Refile::Existing(garden))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(asked(&shown(&db, alice, second.id).await), ["Rome"]);
    let topic = shown(&db, alice, then.id).await;
    assert_eq!(asked(&topic), ["I leave on Monday", "Oslo", "By train"]);
    assert_eq!(topic.requests[1].versions, [first.id, third.id]);

    // Deleted, what was asked after it stays in its version.
    bragnan_agent::erase::erase(&db, alice, &[third.id])
        .await
        .unwrap();
    assert_eq!(
        asked(&shown(&db, alice, then.id).await),
        ["I leave on Monday", "By train"]
    );
    let left = shown(&db, alice, first.id).await;
    assert_eq!(asked(&left), ["I leave on Monday", "Paris"]);
    assert_eq!(left.requests[1].versions, Vec::<Uuid>::new());
}
