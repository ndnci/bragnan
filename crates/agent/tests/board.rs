#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The cards of the requests (ADR-0094): one per topic, which request each shows, when they leave.

mod common;

use bragnan_agent::board::{self, Card, CardState};
use bragnan_agent::protocol::RunStatus;
use bragnan_agent::runs::{self, Outcome, Run, StartRun};
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_memory::contexts;
use common::seed;
use serde_json::json;
use uuid::Uuid;

const DAY: i32 = 24;

async fn ask(db: &Db, scope: Scope, text: &str, topic: Option<Uuid>) -> Run {
    let input = StartRun {
        text: text.into(),
        context_id: topic,
        new_topic: topic.is_none(),
        ..Default::default()
    };
    runs::start(db, scope, input).await.unwrap().0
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

async fn cards(db: &Db, scope: Scope) -> Vec<Card> {
    let mut tx = db.scoped(scope).await.unwrap();
    board::cards(&mut tx, DAY, board::Part::FIRST).await.unwrap()
}

async fn states(db: &Db, scope: Scope) -> Vec<(String, CardState)> {
    cards(db, scope)
        .await
        .into_iter()
        .map(|c| (c.title, c.state))
        .collect()
}

async fn seen(db: &Db, scope: Scope, run: Uuid) {
    let mut tx = db.scoped(scope).await.unwrap();
    board::seen(&mut tx, run).await.unwrap();
    tx.commit().await.unwrap();
}

async fn put_away(db: &Db, scope: Scope, card: Uuid) -> Result<(), bragnan_core::Error> {
    let mut tx = db.scoped(scope).await.unwrap();
    let done = board::put_away(&mut tx, card).await;
    tx.commit().await.unwrap();
    done
}

/// Moves everything that happened to a run into the past.
async fn age(db: &Db, run: Uuid, hours: i32) {
    sqlx::query(
        "UPDATE runs SET created_at = created_at - make_interval(hours => $2),
                finished_at = finished_at - make_interval(hours => $2),
                seen_at = seen_at - make_interval(hours => $2) WHERE id = $1",
    )
    .bind(run)
    .bind(hours)
    .execute(db.system())
    .await
    .unwrap();
}

#[tokio::test]
async fn one_card_per_topic_showing_the_request_that_matters() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", true).await;
    let (trip, garden) = (
        topic(&db, alice, "Trip to Lisbon").await,
        topic(&db, alice, "Garden").await,
    );
    let first = ask(&db, alice, "What should I pack?", Some(trip)).await;
    ask(&db, alice, "When do I sow the tomatoes?", Some(garden)).await;
    let second = ask(&db, alice, "And for the rain?", Some(trip)).await;
    ask(&db, bob, "Mine alone", None).await;

    // The follow-up joins the card of its topic, which comes first again.
    let all = cards(&db, alice).await;
    let shown: Vec<_> = all
        .iter()
        .map(|c| (c.title.as_str(), c.run_id, c.requests))
        .collect();
    assert_eq!(all.len(), 2);
    assert_eq!(shown[0], ("Trip to Lisbon", second.id, 2));
    assert_eq!((shown[1].0, shown[1].2), ("Garden", 1));
    assert_eq!(all[0].id, trip);
    assert_eq!(all[0].state, CardState::Queued);

    // The older request waits for the person: it is the one to show.
    runs::begin(&db, alice, first.id).await.unwrap();
    runs::park(&db, alice, first.id, RunStatus::WaitingUser, json!({}))
        .await
        .unwrap();
    runs::finish(&db, alice, second.id, Outcome::Succeeded)
        .await
        .unwrap();
    let trip_card = cards(&db, alice).await.remove(0);
    assert_eq!(
        (trip_card.run_id, trip_card.state),
        (first.id, CardState::Waiting)
    );

    // Going from one request of the topic to the next, oldest first.
    let mut tx = db.scoped(alice).await.unwrap();
    let t = board::topic(&mut tx, second.id, None).await.unwrap();
    assert_eq!(t.title, "Trip to Lisbon");
    assert_eq!(
        t.requests.iter().map(|r| r.run_id).collect::<Vec<_>>(),
        [first.id, second.id]
    );
    assert!(!t.more);
    // Going back up: what was asked before one of them.
    let t = board::topic(&mut tx, second.id, Some(second.id)).await.unwrap();
    assert_eq!(
        t.requests.iter().map(|r| r.run_id).collect::<Vec<_>>(),
        [first.id]
    );
    let t = board::topic(&mut tx, second.id, Some(first.id)).await.unwrap();
    assert!(t.requests.is_empty() && !t.more);
    // Nobody else's.
    let mut tx = db.scoped(bob).await.unwrap();
    let e = board::topic(&mut tx, second.id, None).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
    let e = board::put_away(&mut tx, trip).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn a_request_in_no_topic_has_a_card_named_after_its_words() {
    let db = fresh_db().await;
    let scope = seed(&db, Uuid::now_v7(), "private@example.test", true).await;
    let run = ask(
        &db,
        scope,
        "what is the weather like in Porto tomorrow morning?",
        None,
    )
    .await;
    let card = cards(&db, scope).await.remove(0);
    assert_eq!(card.id, run.conversation_id);
    assert_eq!(card.context_id, None);
    assert_eq!(card.title, "What is the weather like in Porto");
    let mut tx = db.scoped(scope).await.unwrap();
    let t = board::topic(&mut tx, run.id, None).await.unwrap();
    assert_eq!((t.title, t.requests.len()), (card.title, 1));
}

#[tokio::test]
async fn a_card_leaves_once_read_or_put_away_never_while_at_work() {
    let db = fresh_db().await;
    let scope = seed(&db, Uuid::now_v7(), "cards@example.test", true).await;
    let trip = topic(&db, scope, "Trip").await;
    let run = ask(&db, scope, "Plan it", Some(trip)).await;

    // At work: it stays however old it is, and cannot be put away nor be read.
    age(&db, run.id, 24 * 60).await;
    seen(&db, scope, run.id).await;
    assert_eq!(states(&db, scope).await, [("Trip".into(), CardState::Queued)]);
    let e = put_away(&db, scope, trip).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);

    let run = {
        runs::finish(&db, scope, run.id, Outcome::Cancelled)
            .await
            .unwrap();
        ask(&db, scope, "Plan it again", Some(trip)).await
    };
    runs::finish(&db, scope, run.id, Outcome::Succeeded)
        .await
        .unwrap();
    // Not read: there days later.
    age(&db, run.id, 5 * 24).await;
    assert_eq!(states(&db, scope).await, [("Trip".into(), CardState::Unread)]);
    // Read: it stays the time chosen, from then on, then leaves.
    seen(&db, scope, run.id).await;
    assert_eq!(states(&db, scope).await, [("Trip".into(), CardState::Done)]);
    age(&db, run.id, 25).await;
    assert_eq!(states(&db, scope).await, []);
    let mut tx = db.scoped(scope).await.unwrap();
    assert_eq!(
        board::cards(&mut tx, 72, board::Part::FIRST).await.unwrap().len(),
        1,
        "kept longer"
    );
    tx.commit().await.unwrap();

    // A new question brings the card back; put away, it leaves at once.
    let run = ask(&db, scope, "One more thing", Some(trip)).await;
    assert_eq!(states(&db, scope).await, [("Trip".into(), CardState::Queued)]);
    runs::finish(
        &db,
        scope,
        run.id,
        Outcome::Failed {
            code: "x".into(),
            message: "y".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(states(&db, scope).await, [("Trip".into(), CardState::Blocked)]);
    put_away(&db, scope, trip).await.unwrap();
    assert_eq!(states(&db, scope).await, []);
    // Nothing is lost.
    let mut tx = db.scoped(scope).await.unwrap();
    assert_eq!(runs::recent(&mut tx, None, 10).await.unwrap().len(), 3);
}
