#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Links that show an answer to someone without an account (ADR-0158): what they hold, whose they are, when they end.

mod common;

use bragnan_agent::answer_links::{self, Link, NewLink, Shown};
use bragnan_agent::erase::erase;
use bragnan_agent::private::Private;
use bragnan_agent::runs::{self, Outcome, Run, StartRun};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_notify::text::texts;
use common::seed;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const DAY: i64 = 24;

/// A request that was answered.
async fn answered(db: &Db, scope: Scope, input: StartRun, answer: &str) -> Run {
    let run = runs::start(db, scope, input).await.unwrap().0;
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, user_id, conversation_id, run_id, role, content)
         VALUES ($1, $2, $6, $3, $4, 'agent', $5)",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(run.conversation_id)
    .bind(run.id)
    .bind(answer)
    .bind(scope.user_id)
    .execute(db.system())
    .await
    .unwrap();
    runs::finish(db, scope, run.id, Outcome::Succeeded).await.unwrap();
    run
}

fn asks(text: &str, after: Option<&Run>) -> StartRun {
    StartRun {
        text: text.into(),
        conversation_id: after.map(|r| r.conversation_id),
        ..Default::default()
    }
}

async fn share(db: &Db, scope: Scope, run: Uuid, whole: bool, hours: i64) -> Result<(Link, String), Error> {
    let mut tx = db.scoped(scope).await.unwrap();
    let new = NewLink {
        whole,
        expires_in_hours: hours,
    };
    let made = answer_links::create(&mut tx, run, new, &texts("en").views, OffsetDateTime::now_utc()).await;
    if made.is_ok() {
        tx.commit().await.unwrap();
    }
    made
}

async fn open(db: &Db, token: &str, now: OffsetDateTime) -> Option<Shown> {
    match answer_links::open(db.system(), token, now).await {
        Ok(shown) => Some(shown),
        Err(e) => {
            assert_eq!(e.kind, ErrorKind::NotFound);
            None
        }
    }
}

async fn mine(db: &Db, scope: Scope) -> Vec<Link> {
    let mut tx = db.scoped(scope).await.unwrap();
    answer_links::list(&mut tx, None, OffsetDateTime::now_utc())
        .await
        .unwrap()
}

fn questions(shown: &Shown) -> Vec<&str> {
    shown.exchanges.0.iter().map(|e| e.question.as_str()).collect()
}

#[tokio::test]
async fn a_link_shows_a_copy_until_it_is_stopped() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let live = "Here.\n\n```view:table\n{\"title\":\"Orders\",\"source\":{\"api\":\"shop\",\"path\":\"/orders\"},\
                \"columns\":[{\"key\":\"n\",\"label\":\"N\"}],\"rows\":{\"each\":\"/orders\",\"give\":{\"n\":\"{{/n}}\"}}}\n```";
    let first = answered(&db, alice, asks("What should I pack?", None), "A coat.").await;
    let second = answered(&db, alice, asks("And my orders?", Some(&first)), live).await;

    let (one, token) = share(&db, alice, second.id, false, DAY).await.unwrap();
    assert_eq!((one.exchanges, one.opened), (1, 0));
    let (all, whole) = share(&db, alice, second.id, true, DAY).await.unwrap();
    assert_eq!(all.exchanges, 2);

    // What is asked after is not behind it, and what an API of the person answers never is.
    answered(&db, alice, asks("My secret plan?", Some(&second)), "Hush.").await;
    let now = OffsetDateTime::now_utc();
    let shown = open(&db, &whole, now).await.unwrap();
    assert_eq!(questions(&shown), ["What should I pack?", "And my orders?"]);
    let orders = &shown.exchanges.0[1].answer;
    assert!(
        orders.contains("**Orders**") && !orders.contains("shop"),
        "{orders}"
    );
    assert_eq!(
        questions(&open(&db, &token, now).await.unwrap()),
        ["And my orders?"]
    );

    // Its words are nowhere: only what finds it.
    let hashes: Vec<Vec<u8>> = sqlx::query_scalar("SELECT token_hash FROM answer_links")
        .fetch_all(db.system())
        .await
        .unwrap();
    assert!(hashes.iter().all(|h| h.as_slice() != token.as_bytes()));
    assert!(open(&db, "bal_nothing", now).await.is_none());

    // Each opening counts; a link that is stopped opens nothing, and its copy is gone.
    let opened = mine(&db, alice).await.iter().map(|l| l.opened).sum::<i32>();
    assert_eq!(opened, 2);
    let mut tx = db.scoped(alice).await.unwrap();
    answer_links::stop(&mut tx, one.id).await.unwrap();
    tx.commit().await.unwrap();
    assert!(open(&db, &token, now).await.is_none());
    assert_eq!(mine(&db, alice).await.len(), 1);

    // Over, it opens nothing either, and is deleted.
    assert!(open(&db, &whole, now + Duration::days(2)).await.is_none());
    sqlx::query("UPDATE answer_links SET expires_at = now() - interval '1 minute'")
        .execute(db.system())
        .await
        .unwrap();
    assert_eq!(answer_links::sweep(db.system()).await.unwrap(), 1);
}

#[tokio::test]
async fn only_what_is_mine_and_kept_is_shared() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let bob = Scope {
        user_id: seed(&db, alice.tenant_id, "bob@example.test", false)
            .await
            .user_id,
        ..alice
    };
    let run = answered(&db, alice, asks("What should I pack?", None), "A coat.").await;
    let other = share(&db, bob, run.id, false, DAY).await.unwrap_err();
    assert_eq!(other.kind, ErrorKind::NotFound);

    let hidden = StartRun {
        private: Some(Private::WithMemory),
        ..asks("Something private", None)
    };
    let hidden = answered(&db, alice, hidden, "Quietly.").await;
    let refused = share(&db, alice, hidden.id, false, DAY).await.unwrap_err();
    assert_eq!(
        (refused.kind, refused.fields[0].code.as_str()),
        (ErrorKind::Conflict, "private")
    );
    let waiting = runs::start(&db, alice, asks("Not answered yet", None))
        .await
        .unwrap()
        .0;
    let refused = share(&db, alice, waiting.id, false, DAY).await.unwrap_err();
    assert_eq!(refused.fields[0].code.as_str(), "no_answer");
    for hours in [0, answer_links::MAX_DAYS * 24 + 1] {
        assert!(share(&db, alice, run.id, false, hours).await.is_err());
    }

    // The links of others are neither seen nor stopped.
    let (link, token) = share(&db, alice, run.id, false, DAY).await.unwrap();
    assert!(mine(&db, bob).await.is_empty());
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(answer_links::stop(&mut tx, link.id).await.is_err());
    drop(tx);

    // They open while the person is here and may share.
    let now = OffsetDateTime::now_utc();
    assert!(open(&db, &token, now).await.is_some());
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(alice.user_id)
        .execute(db.system())
        .await
        .unwrap();
    assert!(open(&db, &token, now).await.is_none());
}

#[tokio::test]
async fn a_deleted_request_leaves_the_copies_of_its_conversation() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let first = answered(&db, alice, asks("What should I pack?", None), "A coat.").await;
    let second = answered(&db, alice, asks("My code is 1234", Some(&first)), "Noted.").await;
    let third = answered(&db, alice, asks("And for the beach?", Some(&second)), "A towel.").await;
    let (_, whole) = share(&db, alice, third.id, true, DAY).await.unwrap();
    let (_, alone) = share(&db, alice, second.id, false, DAY).await.unwrap();
    let now = OffsetDateTime::now_utc();

    erase(&db, alice, &[second.id]).await.unwrap();
    let shown = open(&db, &whole, now).await.unwrap();
    assert_eq!(questions(&shown), ["What should I pack?", "And for the beach?"]);
    assert_eq!(shown.exchanges.0[1].answer, "A towel.");
    assert!(open(&db, &alone, now).await.is_none());

    // The one the link was made from takes it away.
    erase(&db, alice, &[third.id]).await.unwrap();
    assert!(open(&db, &whole, now).await.is_none());
    assert!(mine(&db, alice).await.is_empty());
}
