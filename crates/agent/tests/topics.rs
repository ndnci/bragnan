#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Requests that find their topic by themselves (ADR-0116): what they are given of it, and what undoing
//! moves. Which topic is chosen: `bragnan_memory` (tests/memory_flow.rs).

mod common;

use bragnan_agent::executor::execute;
use bragnan_agent::memory::{self, Embedders, Refile};
use bragnan_agent::runs::{self, Run, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_memory::contexts;
use common::{env, seed};
use serde_json::json;
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn start(db: &Db, scope: Scope, text: &str, with: StartRun) -> Run {
    let input = StartRun {
        text: text.into(),
        ..with
    };
    runs::start(db, scope, input).await.unwrap().0
}

async fn work(db: &Db, scope: Scope, run: &Run) -> Run {
    let job = runs::RunJob {
        run_id: run.id,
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
    let mut tx = db.scoped(scope).await.unwrap();
    runs::get(&mut tx, run.id).await.unwrap()
}

#[tokio::test]
async fn a_request_sent_alone_has_what_was_said_in_the_topic_it_joins() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let first = start(&db, ada, "Plan the garden of the cabin", StartRun::default()).await;
    let first = work(&db, ada, &first).await;
    let garden = first.context_id.expect("filed");

    // Nothing is on screen: a conversation of its own, not the last one.
    let alone = start(&db, ada, "Which roses grow in the shade?", StartRun::default()).await;
    assert_ne!(alone.conversation_id, first.conversation_id);
    let mut tx = db.scoped(ada).await.unwrap();
    let contents = |all: Vec<runs::Message>| all.into_iter().map(|m| m.content).collect::<Vec<_>>();
    let without = contents(runs::history(&mut tx, &alone, None, None, 20).await.unwrap());
    assert_eq!(without, ["Which roses grow in the shade?"]);
    let with = contents(
        runs::history(&mut tx, &alone, Some(garden), None, 20)
            .await
            .unwrap(),
    );
    assert_eq!(
        with.first().map(String::as_str),
        Some("Plan the garden of the cabin")
    );
    assert_eq!(
        with.last().map(String::as_str),
        Some("Which roses grow in the shade?")
    );

    // Words read in from another assistant are never given as the person's.
    sqlx::query("UPDATE conversations SET imported_from = 'chatgpt', import_key = 'k' WHERE id = $1")
        .bind(first.conversation_id)
        .execute(db.system())
        .await
        .unwrap();
    let with = contents(
        runs::history(&mut tx, &alone, Some(garden), None, 20)
            .await
            .unwrap(),
    );
    assert_eq!(with, ["Which roses grow in the shade?"]);
}

#[tokio::test]
async fn undoing_moves_what_was_learned_and_drops_the_topic_opened_for_it() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let first = start(&db, ada, "Plan the garden of the cabin", StartRun::default()).await;
    let garden = work(&db, ada, &first).await.context_id.unwrap();
    let second = start(
        &db,
        ada,
        r#"Fences last ten years. [[tool:remember {"content":"The fence of the cabin is from 2020","layer":"semantic","user_stated":true}]]"#,
        StartRun {
            new_topic: true,
            ..Default::default()
        },
    )
    .await;
    let opened = work(&db, ada, &second).await.context_id.unwrap();
    assert_ne!(opened, garden);

    let mut tx = db.scoped(ada).await.unwrap();
    let learned =
        "SELECT context_id FROM memory_items WHERE content LIKE 'The fence%' AND superseded_at IS NULL";
    let at: Option<Uuid> = sqlx::query_scalar(learned).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(at, Some(opened));
    memory::refile(&mut tx, ada, second.id, Refile::Existing(garden))
        .await
        .unwrap();
    let at: Option<Uuid> = sqlx::query_scalar(learned).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(at, Some(garden), "what was learned follows the request");
    assert!(
        contexts::get(&mut tx, opened).await.is_err(),
        "nothing was left in it"
    );

    // A topic with something else in it stays.
    let moved = memory::refile(&mut tx, ada, second.id, Refile::New("Fences".into()))
        .await
        .unwrap();
    assert!(moved.created);
    assert!(contexts::get(&mut tx, garden).await.is_ok());
}

#[tokio::test]
async fn each_person_says_whether_requests_move() {
    use bragnan_core::config::Filing;
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let mut tx = db.scoped(ada).await.unwrap();
    for instance in [Filing::Auto, Filing::Propose, Filing::Off] {
        assert_eq!(memory::filing(&mut tx, instance).await.unwrap(), instance);
    }
    sqlx::query("UPDATE users SET preferences = preferences || '{\"topics\":\"propose\"}' WHERE id = $1")
        .bind(ada.user_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        memory::filing(&mut tx, Filing::Off).await.unwrap(),
        Filing::Propose
    );
    let wrong = PreferencesUpdate {
        topics: Some("sometimes".into()),
        ..Default::default()
    };
    assert!(wrong.check().is_err());
}

#[tokio::test]
async fn moving_a_request_by_hand_is_remembered_unless_it_is_turned_off() {
    use bragnan_memory::corrections;
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let first = start(&db, ada, "Plan the garden of the cabin", StartRun::default()).await;
    let garden = work(&db, ada, &first).await.context_id.unwrap();
    let alone = |text: &'static str| {
        let with = StartRun {
            new_topic: true,
            ..Default::default()
        };
        start(&db, ada, text, with)
    };
    let second = alone("Fences last ten years").await;
    let opened = work(&db, ada, &second).await.context_id.unwrap();
    assert_ne!(opened, garden);

    // Put back where it belongs: a topic of its own was refused.
    let mut tx = db.scoped(ada).await.unwrap();
    memory::refile(&mut tx, ada, second.id, Refile::Existing(garden))
        .await
        .unwrap();
    let all = corrections::list(&mut tx).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].context_id, garden);
    assert!(all[0].refused_new && all[0].refused_title.is_none());
    // Said again: nothing new to learn.
    memory::refile(&mut tx, ada, second.id, Refile::Existing(garden))
        .await
        .unwrap();
    assert_eq!(corrections::list(&mut tx).await.unwrap()[0].id, all[0].id);
    tx.commit().await.unwrap();

    // Another topic is proposed, and the person leaves the request where it is: that counts too.
    let third = alone("Stones for the path").await;
    work(&db, ada, &third).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let here = runs::get(&mut tx, third.id).await.unwrap().context_id.unwrap();
    bragnan_agent::events::append(
        &mut tx,
        ada.tenant_id,
        third.id,
        None,
        bragnan_agent::protocol::EventType::ContextRouted,
        serde_json::json!({
            "context_id": here, "title": "Path", "decision": "arbitrated", "created": false,
            "proposed": { "context_id": garden, "title": "Garden" },
        }),
    )
    .await
    .unwrap();
    memory::refile(&mut tx, ada, third.id, Refile::Existing(here))
        .await
        .unwrap();
    let kept = &corrections::list(&mut tx).await.unwrap()[0];
    assert_eq!(kept.context_id, here);
    assert!(kept.refused_title.is_some() && !kept.refused_new);
    tx.commit().await.unwrap();

    // One switch for all, one for the topics: either is enough. What was learned stays on the list, but
    // for what this very request had taught: it is elsewhere now.
    for off in ["corrections", "corrections_topics"] {
        let mut tx = db.scoped(ada).await.unwrap();
        assert!(memory::learns(&mut tx).await.unwrap(), "on for who chose nothing");
        sqlx::query(
            "UPDATE users SET preferences = preferences || jsonb_build_object($2, false) WHERE id = $1",
        )
        .bind(ada.user_id)
        .bind(off)
        .execute(&mut *tx)
        .await
        .unwrap();
        assert!(!memory::learns(&mut tx).await.unwrap(), "{off}");
        memory::refile(&mut tx, ada, third.id, Refile::Existing(garden))
            .await
            .unwrap();
        let all = corrections::list(&mut tx).await.unwrap();
        assert_eq!(all.len(), 1, "{off}");
        assert_eq!(all[0].context_id, garden);
        assert!(all[0].refused_new, "the first one, not a new one");
    }
}

/// What the program of an automation found says what one of its runs is about, not what the automation is for.
#[tokio::test]
async fn the_runs_of_an_automation_share_a_topic_named_after_it() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let create = async |name: &str, goal: &str| {
        let d = serde_json::from_value(json!({
            "name": name, "goal": goal, "trigger": "manual", "action": "agent_run",
            "action_config": { "prompt": "Say what is new." },
        }))
        .unwrap();
        let mut tx = db.scoped(ada).await.unwrap();
        let a = bragnan_automations::create(&mut tx, &d, false, OffsetDateTime::now_utc())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        a.id
    };
    // A run of it, which found `text`.
    let run = async |automation: Uuid, text: &str| {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, dedup_key, status)
             VALUES ($1, $2, $3, $4, 'manual', now(), 'manual:' || $1::text, 'running')",
        )
        .bind(id)
        .bind(ada.tenant_id)
        .bind(automation)
        .bind(ada.user_id)
        .execute(db.system())
        .await
        .unwrap();
        let with = StartRun {
            automation: Some((automation, id)),
            new_topic: true,
            ..StartRun::default()
        };
        let r = start(&db, ada, text, with).await;
        work(&db, ada, &r).await
    };
    let title = async |id: Uuid| {
        let mut tx = db.scoped(ada).await.unwrap();
        contexts::get(&mut tx, id).await.unwrap().title
    };
    let news = create("News of the choir", "Tell me what the choir published").await;
    let first = run(news, "The colours of the home page are brighter now").await;
    let choir = first.context_id.expect("filed");
    assert_eq!(title(choir).await, "News of the choir");
    let second = run(news, "Plant tomatoes along the south fence in April").await;
    assert_eq!(second.context_id, Some(choir));

    // Another one that found the same thing is not about the same thing.
    let garden = create("Frost alert", "Warn me before a frosty night").await;
    let cold = run(garden, "The colours of the home page are brighter now").await;
    let frost = cold.context_id.expect("filed");
    assert_eq!(title(frost).await, "Frost alert");

    // Moved by hand, the next ones follow.
    let mut tx = db.scoped(ada).await.unwrap();
    sqlx::query("UPDATE runs SET context_id = $2 WHERE id = $1")
        .bind(second.id)
        .bind(frost)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let third = run(news, "A concert on Sunday").await;
    assert_eq!(third.context_id, Some(frost));
}
