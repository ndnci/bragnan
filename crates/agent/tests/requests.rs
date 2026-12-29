#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Every request in one place (ADR-0119): the topics in a list, a request found by its words or by the
//! assistant, and the cards that stay for good.

mod common;

use bragnan_agent::arranging::Screen;
use bragnan_agent::board::{self, CardState, Part};
use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::private::{self, Private};
use bragnan_agent::requests::{self, FIND_REQUESTS, Search, Sort, TopicsQuery};
use bragnan_agent::runs::{self, Outcome, Run, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_memory::contexts;
use common::{claimed, env, seed};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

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

async fn ask(db: &Db, scope: Scope, text: &str, input: StartRun) -> Run {
    let input = StartRun {
        text: text.into(),
        ..input
    };
    runs::start(db, scope, input).await.unwrap().0
}

fn about(topic: Uuid) -> StartRun {
    StartRun {
        context_id: Some(topic),
        ..Default::default()
    }
}

/// The request ends with this answer, `days` ago.
async fn answered(db: &Db, run: &Run, answer: &str, days: i32) {
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id)
         SELECT $2, tenant_id, conversation_id, user_id, 'agent', $3, id FROM runs WHERE id = $1",
    )
    .bind(run.id)
    .bind(Uuid::now_v7())
    .bind(answer)
    .execute(db.system())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE runs SET status = 'succeeded', seen_at = now() - make_interval(days => $2),
                finished_at = now() - make_interval(days => $2),
                created_at = created_at - make_interval(days => $2) WHERE id = $1",
    )
    .bind(run.id)
    .bind(days)
    .execute(db.system())
    .await
    .unwrap();
}

async fn list(db: &Db, scope: Scope, q: TopicsQuery) -> (i64, Vec<String>) {
    let mut tx = db.scoped(scope).await.unwrap();
    let limit = if q.limit == 0 { 50 } else { q.limit };
    let found = requests::topics(&mut tx, &TopicsQuery { limit, ..q })
        .await
        .unwrap();
    (found.total, found.topics.into_iter().map(|t| t.title).collect())
}

async fn found(db: &Db, scope: Scope, words: &str) -> Vec<Uuid> {
    let mut tx = db.scoped(scope).await.unwrap();
    let s = Search {
        words: words.into(),
        limit: 20,
        ..Default::default()
    };
    let found = requests::search(&mut tx, &s).await.unwrap();
    found.into_iter().map(|f| f.run_id).collect()
}

#[tokio::test]
async fn every_topic_is_in_one_list_sorted_and_searched() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", true).await;
    let (trip, car) = (
        topic(&db, ada, "Trip to Lisbon").await,
        topic(&db, ada, "Car").await,
    );
    let old = ask(&db, ada, "Where do I sleep in Alfama?", about(trip)).await;
    answered(&db, &old, "In a guest house.", 400).await;
    let last = ask(&db, ada, "And 100% of the trams?", about(trip)).await;
    answered(&db, &last, "Line 28.", 2).await;
    let tyres = ask(&db, ada, "Which tyres for snow?", about(car)).await;
    answered(&db, &tyres, "Four of the same.", 1).await;
    let alone = StartRun {
        new_topic: true,
        ..Default::default()
    };
    let queued = ask(&db, ada, "Compare two\nphones", alone).await;
    let hidden = StartRun {
        private: Some(Private::WithMemory),
        ..Default::default()
    };
    ask(&db, ada, "Nobody sees tyres here", hidden).await;
    ask(&db, bob, "Tyres of somebody else", StartRun::default()).await;

    let all = list(&db, ada, TopicsQuery::default()).await;
    assert_eq!(
        all,
        (
            3,
            vec!["Compare two phones".into(), "Car".into(), "Trip to Lisbon".into()]
        )
    );
    let by = |sort, ascending| TopicsQuery {
        sort,
        ascending,
        ..Default::default()
    };
    assert_eq!(
        list(&db, ada, by(Sort::Title, true)).await.1,
        ["Car", "Compare two phones", "Trip to Lisbon"]
    );
    assert_eq!(
        list(&db, ada, by(Sort::Requests, false)).await.1[0],
        "Trip to Lisbon"
    );
    assert_eq!(
        list(&db, ada, by(Sort::FirstAsked, true)).await.1[0],
        "Trip to Lisbon"
    );

    // A page, and past the last one: how many there are is said each time.
    let page = |offset| TopicsQuery {
        offset,
        limit: 2,
        ..Default::default()
    };
    assert_eq!(list(&db, ada, page(2)).await, (3, vec!["Trip to Lisbon".into()]));
    assert_eq!(list(&db, ada, page(8)).await, (3, vec![]));

    // By a word of the title or of any of its questions, whatever signs it has.
    let of = |search: &str| TopicsQuery {
        search: Some(search.into()),
        ..Default::default()
    };
    assert_eq!(list(&db, ada, of("lisbon alfama")).await.1, ["Trip to Lisbon"]);
    assert_eq!(list(&db, ada, of("100%")).await.1, ["Trip to Lisbon"]);
    assert_eq!(list(&db, ada, of("tyres")).await.1, ["Car"]);
    assert_eq!(list(&db, ada, of("lisbon tyres")).await, (0, vec![]));
    let at = |states: &[CardState]| TopicsQuery {
        states: states.to_vec(),
        ..Default::default()
    };
    assert_eq!(
        list(&db, ada, at(&[CardState::Queued])).await.1,
        ["Compare two phones"]
    );
    assert_eq!(list(&db, ada, at(&[CardState::Done])).await.0, 2);

    // A request, by the words of its question, its answer and its topic.
    assert_eq!(found(&db, ada, "tyres").await, [tyres.id]);
    assert_eq!(found(&db, ada, "LISBON guest").await, [old.id]);
    assert_eq!(found(&db, ada, "lisbon").await, [last.id, old.id]);
    assert_eq!(found(&db, ada, "phones").await, [queued.id]);
    assert!(found(&db, ada, " ").await.is_empty());
}

#[tokio::test]
async fn the_list_and_the_cards_say_the_same_state() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let cases = [
        ("queued", None, false),
        ("running", None, false),
        ("waiting_user", None, false),
        ("paused", None, false),
        ("paused", Some("time_limit"), false),
        ("succeeded", None, false),
        ("succeeded", None, true),
        ("succeeded", Some("max_steps"), true),
        ("failed", None, true),
        ("cancelled", None, false),
    ];
    for (status, reason, seen) in cases {
        let alone = StartRun {
            new_topic: true,
            ..Default::default()
        };
        let run = ask(&db, ada, &format!("{status} {reason:?} {seen}"), alone).await;
        sqlx::query(
            "UPDATE runs SET status = $2::run_status, stop_reason = $3, finished_at = now(),
                    seen_at = CASE WHEN $4 THEN now() END WHERE id = $1",
        )
        .bind(run.id)
        .bind(status)
        .bind(reason)
        .bind(seen)
        .execute(db.system())
        .await
        .unwrap();
    }
    let mut tx = db.scoped(ada).await.unwrap();
    let cards = board::cards(&mut tx, board::FOREVER, Part::FIRST).await.unwrap();
    let q = TopicsQuery {
        limit: 50,
        ..Default::default()
    };
    let topics = requests::topics(&mut tx, &q).await.unwrap().topics;
    assert_eq!((cards.len(), topics.len()), (cases.len(), cases.len()));
    for card in cards {
        let topic = topics.iter().find(|t| t.run_id == card.run_id).unwrap();
        assert_eq!(topic.state, card.state.as_str(), "{}", card.question);
    }
}

#[tokio::test]
async fn cards_kept_for_good_are_given_part_by_part() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let mut asked = Vec::new();
    for (name, days) in [("One", 500), ("Two", 200), ("Three", 80), ("Four", 3)] {
        let t = topic(&db, ada, name).await;
        let run = ask(&db, ada, name, about(t)).await;
        answered(&db, &run, "Done.", days).await;
        asked.push((t, run));
    }
    // At work, and asked before all the others.
    let t = topic(&db, ada, "Long").await;
    let long = ask(&db, ada, "Long", about(t)).await;
    sqlx::query("UPDATE runs SET created_at = now() - interval '900 days' WHERE id = $1")
        .bind(long.id)
        .execute(db.system())
        .await
        .unwrap();
    let cards = async |keep, before, limit| {
        let mut tx = db.scoped(ada).await.unwrap();
        board::cards(
            &mut tx,
            keep,
            Part {
                before,
                limit,
                private: false,
            },
        )
        .await
        .unwrap()
    };
    let titles = |cards: &[board::Card]| cards.iter().map(|c| c.title.clone()).collect::<Vec<_>>();
    let first = cards(board::FOREVER, None, 3).await;
    assert_eq!(
        titles(&first),
        ["Four", "Three", "Long"],
        "what is at work is always among the first"
    );
    let rest = cards(board::FOREVER, Some(first[1].asked_at), 3).await;
    assert_eq!(titles(&rest), ["Two", "One"]);
    // Three months, and a day.
    assert_eq!(titles(&cards(2160, None, 40).await), ["Four", "Three", "Long"]);
    assert_eq!(titles(&cards(24, None, 40).await), ["Long"]);
    // Put away, a card is gone whatever the time chosen.
    let mut tx = db.scoped(ada).await.unwrap();
    board::put_away(&mut tx, asked[0].0).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(cards(board::FOREVER, None, 40).await.len(), 4);
}

#[tokio::test]
async fn the_assistant_looks_for_a_request_and_leaves_nothing() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let car = topic(&db, ada, "Car").await;
    let tyres = ask(&db, ada, "Which tyres for snow?", about(car)).await;
    answered(&db, &tyres, "Four of the same.", 1).await;
    runs::finish(&db, ada, tyres.id, Outcome::Succeeded).await.ok();

    // The offline model calls the tools the message names; one that is not for searching is not there.
    let call = |tool: &str, args: serde_json::Value| format!("[[tool:{tool} {args}]]");
    let text = [
        call(FIND_REQUESTS, json!({ "query": "tyres" })),
        call("create_task", json!({ "title": "Not for this" })),
    ]
    .join(" ");
    let finding = StartRun {
        private: Some(Private::WithMemory),
        finding: Some(bragnan_agent::requests::Finding::Requests),
        ..Default::default()
    };
    let run = ask(&db, ada, &text, finding).await;
    assert_eq!(run.purpose.as_deref(), Some("find"));
    claimed(&db).await;
    let job = RunJob {
        run_id: run.id,
        tenant_id: ada.tenant_id,
        user_id: ada.user_id,
    };
    execute(
        &db,
        &env(),
        Mode::Test,
        &Registry::builtin(),
        &Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-no-models")),
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let steps: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT tool, status::text, coalesce(tool_result::text, '') FROM run_steps
         WHERE run_id = $1 AND kind = 'tool' ORDER BY created_at, id",
    )
    .bind(run.id)
    .fetch_all(db.system())
    .await
    .unwrap();
    let looked = steps.iter().find(|s| s.0 == FIND_REQUESTS).expect("it looked");
    assert_eq!(looked.1, "succeeded", "{looked:?}");
    assert!(
        looked.2.contains(&format!("/requests/{}", tyres.id)),
        "{looked:?}"
    );
    assert!(
        !steps.iter().any(|s| s.0 == "create_task" && s.1 == "succeeded"),
        "{steps:?}"
    );

    // In no list, not even that of the private conversations still there.
    assert_eq!(
        list(&db, ada, TopicsQuery::default()).await,
        (1, vec!["Car".into()])
    );
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(private::kept(&mut tx).await.unwrap().is_empty());
}

#[test]
fn a_search_of_everything_has_tools_that_exist_and_only_read() {
    use bragnan_agent::requests::Finding;
    use bragnan_agent::tools::{Effect, Risk};
    let all = Registry::builtin();
    for finding in [Finding::Requests, Finding::Everywhere] {
        assert_eq!(Finding::of(Some(finding.purpose())), Some(finding));
        for name in finding.tools() {
            let tool = all.get(name).unwrap_or_else(|| panic!("no tool {name}"));
            assert_eq!(
                (tool.def().effect, tool.def().risk),
                (Effect::Read, Risk::Low),
                "{name}"
            );
        }
    }
    assert_eq!(Finding::of(None), None);
}

#[tokio::test]
async fn the_assistant_suggests_arrangements_without_a_tool_and_leaves_nothing() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    // The offline model calls the tools the message names: none is there, neither to change a setting nor to search.
    let text = "Like a messenger [[tool:change_setting {\"id\":\"layout\",\"value\":\"classic\"}]] \
                [[tool:web_search {\"query\":\"layouts\"}]]";
    for (screen, purpose) in [(Screen::Wide, "layout"), (Screen::Phone, "layout_phone")] {
        let arranging = StartRun {
            private: Some(Private::Blank),
            arranging: Some(screen),
            ..Default::default()
        };
        let run = ask(&db, ada, text, arranging).await;
        assert_eq!(run.purpose.as_deref(), Some(purpose));
        claimed(&db).await;
        let job = RunJob {
            run_id: run.id,
            tenant_id: ada.tenant_id,
            user_id: ada.user_id,
        };
        execute(
            &db,
            &env(),
            Mode::Test,
            &Registry::builtin(),
            &Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-no-models")),
            &job,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        let (status, done): (String, i64) = sqlx::query_as(
            "SELECT status::text, (SELECT count(*) FROM run_steps s
                                   WHERE s.run_id = r.id AND s.kind = 'tool' AND s.status = 'succeeded')
             FROM runs r WHERE id = $1",
        )
        .bind(run.id)
        .fetch_one(db.system())
        .await
        .unwrap();
        assert_eq!((status.as_str(), done), ("succeeded", 0));
    }
    assert_eq!(list(&db, ada, TopicsQuery::default()).await, (0, Vec::new()));
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(private::kept(&mut tx).await.unwrap().is_empty());
    let (layout,): (Option<String>,) =
        sqlx::query_as("SELECT preferences->>'layout' FROM users WHERE id = $1")
            .bind(ada.user_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(layout, None, "the person chooses, not the model");
}
