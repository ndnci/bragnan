#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Learning from requests (ADR-0095): what is learned, what waits for the person, what is kept of
//! earlier texts, and finding past conversations again.

mod common;

use bragnan_agent::autonomy;
use bragnan_agent::learning::{self, ChangeKind, Improved, Learner, Origin};
use bragnan_agent::memory::Embedders;
use bragnan_agent::runs::{self, Outcome, StartRun};
use bragnan_agent::skills::{self, Draft, Skill, Status};
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_core::config::{Learning, LearningRule, Mode};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_memory::embed::{HashEmbedder, embed_pending};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn learner(mode: Learning) -> Learner {
    Learner {
        envelope: common::env(),
        mode: Mode::Test,
        embedders: Embedders::new(
            common::env(),
            Mode::Test,
            std::env::temp_dir().join("bragnan-none"),
        ),
        reliability: bragnan_agent::reliability::Reliability::NONE,
        learning: mode.into(),
    }
}

fn ctx(db: &Db, scope: Scope, run_id: Uuid) -> ToolCtx {
    ToolCtx {
        db: db.clone(),
        scope,
        run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run_id}:c"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: common::env(),
        outside: false,
        plain: Default::default(),
    }
}

async fn ask(db: &Db, me: Scope, text: &str) -> Uuid {
    let input = StartRun {
        text: text.into(),
        ..Default::default()
    };
    runs::start(db, me, input).await.unwrap().0.id
}

/// The run took these actions, then ended.
async fn acted(db: &Db, me: Scope, run: Uuid, actions: &[(&str, &str)], outcome: Outcome) {
    let mut tx = db.scoped(me).await.unwrap();
    for (tool, status) in actions {
        sqlx::query(
            "INSERT INTO run_steps (id, tenant_id, run_id, kind, status, title, tool, public_summary, started_at)
             VALUES ($1, $2, $3, 'tool', $4::step_status, 'An action', $5, 'It said so', clock_timestamp())",
        )
        .bind(Uuid::now_v7())
        .bind(me.tenant_id)
        .bind(run)
        .bind(status)
        .bind(tool)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    runs::finish(db, me, run, outcome).await.unwrap();
}

async fn skill(db: &Db, me: Scope, name: &str) -> Skill {
    let mut tx = db.scoped(me).await.unwrap();
    let all = skills::list(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    all.into_iter().find(|s| s.name == name).expect(name)
}

async fn write(db: &Db, me: Scope, name: &str, source: &str, steps: &str) -> Skill {
    let mut tx = db.scoped(me).await.unwrap();
    let draft = Draft {
        name: name.into(),
        description: format!("How to do {name}"),
        instructions: steps.into(),
        tools: vec![],
    };
    let s = skills::create(&mut tx, me, draft, source, json!({}))
        .await
        .unwrap();
    if s.status != Status::Active {
        sqlx::query("UPDATE skills SET status = 'active' WHERE id = $1")
            .bind(s.id)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    skill(db, me, name).await
}

async fn inbox(db: &Db, me: Scope) -> Vec<(String, String)> {
    let mut tx = db.scoped(me).await.unwrap();
    let all = sqlx::query_as(
        "SELECT n.title, s.key FROM notifications n JOIN subjects s ON s.id = n.subject_id
         WHERE n.kind = 'skill.learned' ORDER BY n.created_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    all
}

/// What the offline model does when it reads the request: the tool named in it.
fn doing(tool: &str, args: Value) -> String {
    format!("Book the train. [[tool:{tool} {args}]]")
}

#[tokio::test]
async fn a_look_back_keeps_a_skill_in_use_or_for_review() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let cancel = CancellationToken::new();
    for (name, mode, outside, status) in [
        ("book-a-train", Learning::Apply, false, Status::Active),
        ("book-a-bus", Learning::Propose, false, Status::Review),
        // A page it read may have written the lesson.
        ("book-a-boat", Learning::Apply, true, Status::Review),
        // Where everything is applied, that waits for nobody either.
        ("book-a-taxi", Learning::All, true, Status::Active),
    ] {
        let args = json!({ "name": name, "description": "Booking", "instructions": "1. Compare.\n2. Book." });
        let run = ask(&db, me, &doing("save_skill", args)).await;
        acted(&db, me, run, &[("recall", "succeeded")], Outcome::Succeeded).await;
        let said = learner(mode)
            .reflect(&db, me, run, outside, &cancel)
            .await
            .unwrap();
        assert!(said.is_some(), "{name}");
        let s = skill(&db, me, name).await;
        assert_eq!(s.status, status, "{name}");
        assert_eq!(s.origin["run_id"], run.to_string());
        assert!(learning::learned(&s));
    }
    let told = inbox(&db, me).await;
    assert_eq!(told.len(), 4, "{told:?}");
    assert!(told[0].0.contains("book-a-train") && told[0].1 == "apps");
    // It is written down in a conversation of its own, outside the person's.
    let mut tx = db.scoped(me).await.unwrap();
    let (kept, archived): (i64, bool) = sqlx::query_as(
        "SELECT count(DISTINCT c.id), bool_and(c.archived_at IS NOT NULL)
         FROM runs r JOIN conversations c ON c.id = r.conversation_id WHERE r.trigger = 'learning'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((kept, archived), (1, true));
    let recent = runs::recent(&mut tx, None, 50).await.unwrap();
    assert_eq!(recent.len(), 4, "the looks back are not among the requests");
}

#[tokio::test]
async fn only_its_own_skills_are_changed_without_the_person() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let mine = write(&db, me, "my-review", "user", "1. List tasks.").await;
    let its = write(&db, me, "its-review", "agent", "1. List tasks.").await;
    let run = ask(&db, me, "Do my weekly review").await;
    let registry = Registry::builtin().with_learning(Learning::Apply);
    let improve = registry.get("improve_skill").unwrap();
    let args = |name: &str| json!({ "name": name, "instructions": "1. List tasks.\n2. Ask what to carry over.", "reason": "A step was missing" });

    // Its own: at once, and the earlier text is kept.
    let out = improve.call(ctx(&db, me, run), args("its-review")).await.unwrap();
    assert!(out.content.contains("version 2"), "{}", out.content);
    let now = skill(&db, me, "its-review").await;
    assert_eq!((now.version, now.changed_by.as_str()), (2, "agent"));
    assert_eq!(now.change_reason.as_deref(), Some("A step was missing"));
    let mut tx = db.scoped(me).await.unwrap();
    let before = learning::versions(&mut tx, its.id).await.unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(
        (before[0].version, before[0].instructions.as_str()),
        (1, "1. List tasks.")
    );

    // Put back by the person: a third version, and from now on it is theirs.
    let back = learning::restore(&mut tx, its.id, 1).await.unwrap();
    assert_eq!((back.version, back.restored_from), (3, Some(1)));
    assert_eq!(back.instructions, "1. List tasks.");
    assert!(!learning::learned(&back));
    tx.commit().await.unwrap();

    // The person's, or after outside content: proposed.
    improve.call(ctx(&db, me, run), args("my-review")).await.unwrap();
    assert_eq!(skill(&db, me, "my-review").await.version, 1);
    let third = write(&db, me, "third", "agent", "1. Look.").await;
    let outside = ToolCtx {
        outside: true,
        plain: Default::default(),
        ..ctx(&db, me, run)
    };
    improve.call(outside, args("third")).await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let waiting = learning::proposals(&mut tx).await.unwrap();
    assert_eq!(waiting.len(), 2);
    assert!(waiting.contains_key(&third.id));

    // Accepted, it is made as it was shown; refused, nothing changes.
    let s = learning::decide(&mut tx, waiting[&mine.id].id, true)
        .await
        .unwrap();
    assert!(s.instructions.contains("carry over") && s.version == 2);
    let s = learning::decide(&mut tx, waiting[&third.id].id, false)
        .await
        .unwrap();
    assert_eq!(s.version, 1);
    assert!(
        learning::decide(&mut tx, waiting[&third.id].id, true)
            .await
            .is_err()
    );

    // A skill changed meanwhile leaves the proposal behind.
    let draft = Draft {
        name: "my-review".into(),
        description: s.description.clone(),
        instructions: "Another".into(),
        tools: vec![],
    };
    let mine = skills::get(&mut tx, mine.id).await.unwrap();
    learning::propose(
        &mut tx,
        me,
        ChangeKind::Improve,
        &mine,
        None,
        Some(&draft),
        None,
        None,
    )
    .await
    .unwrap();
    skills::update(
        &mut tx,
        mine.id,
        Draft {
            instructions: "Mine".into(),
            ..draft
        },
    )
    .await
    .unwrap();
    assert!(learning::proposals(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn one_text_for_two_skills_is_always_the_persons_decision() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let a = write(
        &db,
        me,
        "trip-by-train",
        "agent",
        "1. Compare prices and times.\n2. Book the train.",
    )
    .await;
    let b = write(
        &db,
        me,
        "trip-by-rail",
        "agent",
        "1. Compare prices and times.\n2. Book the train now.",
    )
    .await;
    write(
        &db,
        me,
        "unrelated",
        "agent",
        "Water every plant on Sunday evening.",
    )
    .await;
    let mut tx = db.scoped(me).await.unwrap();
    // Not followed for months.
    sqlx::query("UPDATE skills SET changed_at = now() - interval '70 days' WHERE name = 'unrelated'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let learner = learner(Learning::Apply);
    learner.review(&db, me, &CancellationToken::new()).await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let waiting = learning::proposals(&mut tx).await.unwrap();
    assert_eq!(waiting.len(), 1, "the offline model merges nothing by itself");
    let retire = waiting.values().next().unwrap();
    assert_eq!(retire.kind, ChangeKind::Retire);
    let s = learning::decide(&mut tx, retire.id, true).await.unwrap();
    assert_eq!(s.status, Status::Disabled);
    let asked: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE trigger = 'learning'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(asked, 1, "the two alike were looked at");
    tx.commit().await.unwrap();

    let run = ask(&db, me, "Merge them").await;
    let registry = Registry::builtin().with_learning(Learning::Apply);
    registry
        .get("improve_skill")
        .unwrap()
        .call(
            ctx(&db, me, run),
            json!({ "name": "trip-by-train", "instructions": "All of it", "reason": "Same", "replaces": "trip-by-rail" }),
        )
        .await
        .unwrap();
    assert_eq!(skill(&db, me, "trip-by-rail").await.status, Status::Active);
    let mut tx = db.scoped(me).await.unwrap();
    let waiting = learning::proposals(&mut tx).await.unwrap();
    let merge = &waiting[&a.id];
    assert_eq!(merge.other.as_ref().unwrap().1, "trip-by-rail");
    learning::decide(&mut tx, merge.id, true).await.unwrap();
    assert_eq!(skills::get(&mut tx, b.id).await.unwrap().status, Status::Disabled);
    assert_eq!(
        skills::get(&mut tx, a.id).await.unwrap().instructions,
        "All of it"
    );
}

/// Applying everything reaches the skills of the person, after outside content too; their text stays in
/// the history. A person who asked for less gets less, and by default the mode decides (ADR-0108).
#[tokio::test]
async fn applying_everything_changes_the_skills_of_the_person_too() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let mine = write(&db, me, "my-review", "user", "1. List tasks.").await;
    let run = ask(&db, me, "Do my weekly review").await;
    let origin = Origin {
        run_id: Some(run),
        outside: true,
    };
    let better = |steps: &str| Draft {
        name: "my-review".into(),
        description: "How to do my-review".into(),
        instructions: steps.into(),
        tools: vec![],
    };
    let mut tx = db.scoped(me).await.unwrap();
    let out = learning::improve(
        &mut tx,
        me,
        Learning::All,
        origin,
        &mine,
        better("Two"),
        "Shorter",
    )
    .await
    .unwrap();
    assert!(matches!(&out, Improved::Applied(s) if s.changed_by == "agent" && s.instructions == "Two"));
    let before = learning::versions(&mut tx, mine.id).await.unwrap();
    assert_eq!(before[0].instructions, "1. List tasks.");

    assert_eq!(
        learning::mode(&mut tx, LearningRule::ByMode).await.unwrap(),
        Learning::Apply,
        "the assistant is careful"
    );
    autonomy::save(&mut tx, me, autonomy::Mode::Free.settings())
        .await
        .unwrap();
    assert_eq!(
        learning::mode(&mut tx, LearningRule::ByMode).await.unwrap(),
        Learning::All
    );
    sqlx::query("UPDATE users SET preferences = '{\"learning\": \"propose\"}' WHERE id = app_user()")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        learning::mode(&mut tx, LearningRule::ByMode).await.unwrap(),
        Learning::Propose
    );
}

#[tokio::test]
async fn uses_are_counted_and_private_mode_keeps_nothing() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let s = write(&db, me, "weekly", "user", "1. Look.").await;
    let registry = Registry::builtin();
    let follow = registry.get("use_skill").unwrap();
    let outcomes = [
        Outcome::Succeeded,
        Outcome::Failed {
            code: "x".into(),
            message: "x".into(),
        },
        Outcome::Cancelled,
    ];
    for outcome in outcomes {
        let run = ask(&db, me, "Do it").await;
        follow
            .call(ctx(&db, me, run), json!({ "name": "weekly" }))
            .await
            .unwrap();
        runs::finish(&db, me, run, outcome).await.unwrap();
    }
    let mut tx = db.scoped(me).await.unwrap();
    bragnan_memory::store::set_private_mode(&mut tx, true)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let run = ask(&db, me, "Quietly").await;
    follow
        .call(ctx(&db, me, run), json!({ "name": "weekly" }))
        .await
        .unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let uses = learning::uses(&mut tx).await.unwrap()[&s.id];
    assert_eq!((uses.count, uses.worked, uses.failed), (3, 1, 1));
}

#[tokio::test]
async fn a_request_is_looked_back_at_only_when_it_may_teach_something() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let outside = vec!["browser_open".to_string()];
    let hard = [("recall", "succeeded"); 8];
    let easy = ask(&db, me, "What time is it?").await;
    acted(&db, me, easy, &hard[..1], Outcome::Succeeded).await;
    assert!(
        !learning::after(&db, me, easy, Learning::Apply, &outside)
            .await
            .unwrap()
    );
    let run = ask(&db, me, "Plan the trip").await;
    acted(&db, me, run, &hard, Outcome::Succeeded).await;
    assert!(
        !learning::after(&db, me, run, Learning::Off, &outside)
            .await
            .unwrap()
    );
    assert!(
        learning::after(&db, me, run, Learning::Propose, &outside)
            .await
            .unwrap()
    );
    // What it read outside goes with it.
    let read = ask(&db, me, "Read that page").await;
    acted(
        &db,
        me,
        read,
        &[
            ("browser_open", "failed"),
            ("browser_open", "failed"),
            ("browser_open", "succeeded"),
        ],
        Outcome::Succeeded,
    )
    .await;
    assert!(
        learning::after(&db, me, read, Learning::Propose, &outside)
            .await
            .unwrap()
    );
    let queued: Vec<(Value,)> =
        sqlx::query_as("SELECT payload FROM jobs WHERE kind = 'learning.reflect' ORDER BY created_at")
            .fetch_all(db.system())
            .await
            .unwrap();
    assert_eq!(queued.len(), 2);
    assert_eq!(
        (queued[0].0["outside"].clone(), queued[1].0["outside"].clone()),
        (json!(false), json!(true))
    );

    // The person wants none of it, whatever the instance does.
    let mut tx = db.scoped(me).await.unwrap();
    sqlx::query("UPDATE users SET preferences = '{\"learning\": \"off\"}' WHERE id = app_user()")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        learning::mode(&mut tx, Learning::Apply).await.unwrap(),
        Learning::Off
    );
    tx.commit().await.unwrap();
    let last = ask(&db, me, "Plan another").await;
    acted(&db, me, last, &hard, Outcome::Succeeded).await;
    assert!(
        !learning::after(&db, me, last, Learning::Apply, &outside)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_skill_that_waits_for_review_is_simply_rewritten() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = ask(&db, me, "x").await;
    let mut tx = db.scoped(me).await.unwrap();
    let draft = Draft {
        name: "new".into(),
        description: "d".into(),
        instructions: "One".into(),
        tools: vec![],
    };
    let s = skills::create(&mut tx, me, draft.clone(), "agent", json!({}))
        .await
        .unwrap();
    let origin = Origin {
        run_id: Some(run),
        outside: true,
    };
    let better = Draft {
        instructions: "Two".into(),
        ..draft
    };
    let out = learning::improve(&mut tx, me, Learning::Propose, origin, &s, better, "Clearer")
        .await
        .unwrap();
    assert!(matches!(out, Improved::Applied(s) if s.status == Status::Review && s.instructions == "Two"));
}

#[tokio::test]
async fn past_conversations_are_found_by_words_and_by_meaning() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let other = common::seed(&db, tenant, "bob@example.test", false).await;
    ask(
        &db,
        me,
        "We were running late for the station in Lyon this morning",
    )
    .await;
    ask(&db, me, "Choose a colour for the kitchen wall please").await;
    ask(
        &db,
        me,
        "京都の旅館を予約してください、お願いします。二泊三日です。",
    )
    .await;
    ask(&db, other, "Bob is running for the station in Lyon").await;
    let now = ask(&db, me, "Do you remember the run?").await;
    let mut tx = db.scoped(me).await.unwrap();
    let embedder = HashEmbedder::new(Mode::Test).unwrap();
    while embed_pending(&mut tx, &embedder, 50).await.unwrap() > 0 {}
    let vectors: i64 = sqlx::query_scalar("SELECT count(*) FROM embeddings WHERE target_kind = 'message'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(vectors, 4, "one per message of the person");
    tx.commit().await.unwrap();
    let find = |query: &'static str, words_only: bool| {
        let db = db.clone();
        async move {
            let registry = Registry::builtin();
            let c = ToolCtx {
                embedder: (!words_only)
                    .then(|| std::sync::Arc::new(HashEmbedder) as bragnan_memory::embed::SharedEmbedder),
                ..ctx(&db, me, now)
            };
            let tool = registry.get("search_conversations").unwrap();
            tool.call(c, json!({ "query": query })).await.unwrap().content
        }
    };
    // Another form of the word, several words apart.
    let out = find("station runs", true).await;
    assert!(out.contains("running late"), "{out}");
    assert!(!out.contains("Bob") && !out.contains("Do you remember"), "{out}");
    // No spaces between words: a piece of the text.
    assert!(find("旅館", true).await.contains("京都"));
    assert!(find("zebra", true).await.contains("No past message"));
    let out = find("wall colour", false).await;
    assert!(out.lines().next().unwrap().contains("kitchen"), "{out}");
}
