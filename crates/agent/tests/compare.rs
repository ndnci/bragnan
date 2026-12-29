#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Several models answer one message (ADR-0200): beside the conversation until the person keeps an answer.

mod common;

use bragnan_agent::board;
use bragnan_agent::compare::{self, Answer};
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::runs::{self, Outcome, Run, StartRun};
use bragnan_agent::tools::{Effect, Registry, Risk};
use bragnan_agent::versions;
use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use common::{env, seed};
use uuid::Uuid;

async fn over(db: &Db, scope: Scope, run: Run) -> Run {
    runs::begin(db, scope, run.id).await.unwrap();
    runs::finish(db, scope, run.id, Outcome::Succeeded).await.unwrap();
    run
}

async fn start(db: &Db, scope: Scope, text: &str, conversation: Option<Uuid>) -> Run {
    let input = StartRun {
        text: text.into(),
        conversation_id: conversation,
        ..Default::default()
    };
    runs::start(db, scope, input).await.unwrap().0
}

/// A server of this computer for each model, that the person may choose. Nothing answers there: nothing is asked.
async fn models(db: &Db, admin: Scope, names: &[&str]) -> Vec<(Uuid, String)> {
    let mut all = Vec::new();
    for name in names {
        let mut tx = db.scoped(admin).await.unwrap();
        let new = NewProvider {
            kind: "openai_compatible".into(),
            label: Some((*name).into()),
            base_url: Some(format!("http://127.0.0.1:9/{name}/v1")),
            api_key: None,
            default_model: Some((*name).into()),
            shared: true,
            allow_private: true,
            names_app: None,
        };
        let row = providers::create(&mut tx, &env(), admin, Mode::Production, new)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        all.push((row.id, (*name).to_owned()));
    }
    all
}

async fn answers(db: &Db, scope: Scope, run: Uuid) -> Vec<Answer> {
    let mut tx = db.scoped(scope).await.unwrap();
    compare::answers(&mut tx, run).await.unwrap()
}

async fn ask(db: &Db, scope: Scope, run: Uuid, models: &[(Uuid, String)]) -> Result<Vec<Run>, Error> {
    compare::ask(db, scope, run, models.to_vec(), None).await
}

#[tokio::test]
async fn the_answers_wait_beside_the_conversation_until_one_is_kept() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let known = models(&db, alice, &["small", "large"]).await;
    let first = over(&db, alice, start(&db, alice, "Explain tides", None).await).await;
    let talk = Some(first.conversation_id);

    let asked = ask(&db, alice, first.id, &known).await.unwrap();
    assert_eq!(asked.len(), 2);
    assert!(asked.iter().all(|r| r.compared));
    let there = answers(&db, alice, first.id).await;
    assert_eq!(there.len(), 3);
    assert_eq!(there[1].model.as_deref(), Some("small"));
    assert_eq!(
        there.iter().map(|a| a.waits).collect::<Vec<_>>(),
        [false, true, true]
    );

    // Nothing of the home screen speaks of them, and what is asked now does not go on from them.
    let mut tx = db.scoped(alice).await.unwrap();
    let cards = board::cards(&mut tx, 24, board::Part::FIRST).await.unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!((cards[0].run_id, cards[0].requests), (first.id, 1));
    drop(tx);
    let large = over(&db, alice, asked[1].clone()).await;
    over(&db, alice, asked[0].clone()).await;
    let then = over(&db, alice, start(&db, alice, "And the moon?", talk).await).await;
    assert_eq!(then.branch_id, None);

    // Kept: the conversation goes on from it.
    let mut tx = db.scoped(alice).await.unwrap();
    versions::choose(&mut tx, large.id).await.unwrap();
    tx.commit().await.unwrap();
    let there = answers(&db, alice, large.id).await;
    assert!(!there[2].waits);
    let next = start(&db, alice, "And the sun?", talk).await;
    let mut tx = db.scoped(alice).await.unwrap();
    let said: Vec<String> = runs::history(&mut tx, &next, None, None, 50)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.content)
        .collect();
    assert_eq!(said, ["Explain tides", "And the sun?"]);
}

#[tokio::test]
async fn three_at_once_that_the_person_may_choose_once_the_first_is_over() {
    let db = fresh_db().await;
    let alice = seed(&db, Uuid::now_v7(), "alice@example.test", true).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", true).await;
    let known = models(&db, alice, &["a", "b", "c", "d"]).await;
    let run = start(&db, alice, "Explain tides", None).await;
    let refused = |r: Result<Vec<Run>, Error>| r.unwrap_err().kind;
    assert_eq!(
        refused(ask(&db, alice, run.id, &known[..1]).await),
        ErrorKind::Conflict
    );
    let run = over(&db, alice, run).await;
    let twice = vec![known[0].clone(), known[0].clone()];
    let unknown = vec![known[0].clone(), (known[1].0, "unheard of".to_owned())];
    for wrong in [vec![], twice, known.clone(), unknown] {
        assert_eq!(
            refused(ask(&db, alice, run.id, &wrong).await),
            ErrorKind::Validation
        );
    }
    assert_eq!(
        refused(ask(&db, bob, run.id, &known[..1]).await),
        ErrorKind::NotFound
    );
    // Nothing was asked by those that were refused.
    assert_eq!(answers(&db, alice, run.id).await.len(), 1);

    ask(&db, alice, run.id, &known[..2]).await.unwrap();
    assert_eq!(
        refused(ask(&db, alice, run.id, &known[2..]).await),
        ErrorKind::Conflict
    );
    ask(&db, alice, run.id, &known[2..3]).await.unwrap();
    assert_eq!(answers(&db, alice, run.id).await.len(), 4);

    let compared: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE compared")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(compared, 3);
}

#[test]
fn a_compared_answer_only_reads() {
    let all = Registry::builtin();
    let reading = all.only_reading();
    assert!(reading.get("recall").is_some());
    assert!(reading.get("create_task").is_none());
    for name in reading.names() {
        let def = reading.get(name).unwrap().def();
        assert_eq!((def.effect, def.risk), (Effect::Read, Risk::Low), "{name}");
    }
}
