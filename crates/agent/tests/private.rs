#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Private requests (ADR-0118): what they read, what they never write, and that nothing of them is left.

use bragnan_agent::activity;
use bragnan_agent::board;
use bragnan_agent::erase::erase;
use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::private::{self, Private};
use bragnan_agent::runs::{self, Run, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{claimed, env, run_job, seed};

/// A word that is nowhere else in the database.
const MARK: &str = "waterfall";

async fn work(db: &Db, scope: Scope, run: &Run) {
    claimed(db).await;
    let job = RunJob {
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
}

async fn ask(db: &Db, scope: Scope, text: &str, input: StartRun) -> Run {
    let (run, _) = runs::start(
        db,
        scope,
        StartRun {
            text: text.into(),
            ..input
        },
    )
    .await
    .unwrap();
    work(db, scope, &run).await;
    let mut tx = db.scoped(scope).await.unwrap();
    runs::get(&mut tx, run.id).await.unwrap()
}

fn privately(private: Private) -> StartRun {
    StartRun {
        private: Some(private),
        ..Default::default()
    }
}

/// The tables with a row that holds `word`, read from the schema: one added later is looked at too.
async fn tables_with(db: &Db, word: &str) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT quote_ident(table_name) FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY 1",
    )
    .fetch_all(db.system())
    .await
    .unwrap();
    let mut found = Vec::new();
    for table in tables {
        let there: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM {table} t WHERE t::text LIKE '%' || $1 || '%')"
        )))
        .bind(word)
        .fetch_one(db.system())
        .await
        .unwrap();
        if there {
            found.push(table);
        }
    }
    found
}

async fn events(db: &Db, run: Uuid, kind: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM run_events WHERE run_id = $1 AND type = $2")
        .bind(run)
        .bind(kind)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn nothing_of_one_is_left_once_its_time_is_over() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let text = format!(
        r#"About the {MARK} [[tool:remember {{"content":"The user has a {MARK}","layer":"profile","user_stated":true}}]]"#
    );
    let run = ask(&db, ada, &text, privately(Private::WithMemory)).await;
    assert_eq!(run.status, "succeeded");
    assert_eq!(run.private.as_deref(), Some("with_memory"));
    assert_eq!(run.context_id, None, "it is filed under no topic");
    sqlx::query(
        "INSERT INTO notifications (id, tenant_id, user_id, kind, title, body, subject)
         VALUES ($1, $2, $3, 'run.limit', 'A limit', $4, jsonb_build_object('kind', 'run', 'id', $5::text))",
    )
    .bind(Uuid::now_v7())
    .bind(ada.tenant_id)
    .bind(ada.user_id)
    .bind(MARK)
    .bind(run.id.to_string())
    .execute(db.system())
    .await
    .unwrap();

    let there = tables_with(&db, MARK).await;
    for table in ["conversations", "messages", "run_events", "notifications"] {
        assert!(there.iter().any(|t| t == table), "{table} in {there:?}");
    }
    assert!(!there.iter().any(|t| t == "memory_items"), "{there:?}");

    // In no list.
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(
        board::cards(&mut tx, 72, board::Part::FIRST)
            .await
            .unwrap()
            .is_empty()
    );
    // Only among the cards, for who wants them there: with how it is private and when it was last used.
    let with_private = board::Part {
        private: true,
        ..board::Part::FIRST
    };
    let cards = board::cards(&mut tx, 72, with_private).await.unwrap();
    assert_eq!((cards.len(), cards[0].run_id), (1, run.id));
    assert_eq!(cards[0].private.map(|(how, _)| how), Some(Private::WithMemory));
    assert!(runs::recent(&mut tx, None, 10).await.unwrap().is_empty());
    assert!(runs::conversations(&mut tx, 10).await.unwrap().is_empty());
    assert!(runs::list(&mut tx, None, 10).await.unwrap().is_empty());
    assert_eq!(
        runs::list(&mut tx, Some(run.conversation_id), 10)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        activity::list(&mut tx, &activity::Query::default())
            .await
            .unwrap()
            .is_empty()
    );
    let kept = private::kept(&mut tx).await.unwrap();
    assert_eq!((kept.len(), kept[0].run_id), (1, Some(run.id)));
    drop(tx);

    // Not before its time; then whole.
    assert_eq!(private::sweep(&db, Some(1)).await.unwrap(), 0);
    sqlx::query("UPDATE conversations SET updated_at = now() - interval '61 minutes'")
        .execute(db.system())
        .await
        .unwrap();
    assert_eq!(private::sweep(&db, Some(24)).await.unwrap(), 0);
    assert_eq!(private::sweep(&db, Some(1)).await.unwrap(), 1);
    assert_eq!(tables_with(&db, MARK).await, Vec::<String>::new());
    assert_eq!(tables_with(&db, &run.id.to_string()).await, ["jobs"]);
}

#[tokio::test]
async fn blank_gets_nothing_of_the_person() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let remember = r#"I live in Lyon. [[tool:remember {"content":"The user lives in Lyon","layer":"profile","user_stated":true}]]"#;
    ask(&db, ada, remember, StartRun::default()).await;

    let known = ask(&db, ada, "Where do I live, Lyon?", privately(Private::WithMemory)).await;
    assert_eq!(events(&db, known.id, "memory.used").await, 1);
    let used: Option<time::OffsetDateTime> = sqlx::query_scalar("SELECT last_used_at FROM memory_items")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(used, None, "reading it for a private request is not written down");

    let blank = ask(
        &db,
        ada,
        r#"Where do I live, Lyon? [[tool:recall {"query":"Lyon"}]]"#,
        privately(Private::Blank),
    )
    .await;
    assert_eq!(events(&db, blank.id, "memory.used").await, 0);
    assert_eq!(events(&db, blank.id, "context.routed").await, 0);
    let recalled: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM run_steps WHERE run_id = $1 AND tool = 'recall' AND status = 'succeeded'",
    )
    .bind(blank.id)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(recalled, 0);
}

#[tokio::test]
async fn what_follows_is_private_too_and_goes_when_asked() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let ben = seed(&db, ada.tenant_id, "ben@example.test", false).await;
    let first = ask(&db, ada, "One", privately(Private::Blank)).await;
    let next = StartRun {
        conversation_id: Some(first.conversation_id),
        ..Default::default()
    };
    let second = ask(&db, ada, "Two", next.clone()).await;
    assert_eq!(second.conversation_id, first.conversation_id);
    assert_eq!(second.private.as_deref(), Some("blank"));
    // Private in the other way, or a new topic: a conversation of its own.
    let other = ask(
        &db,
        ada,
        "Three",
        StartRun {
            private: Some(Private::WithMemory),
            ..next.clone()
        },
    )
    .await;
    assert_ne!(other.conversation_id, first.conversation_id);
    let plain = ask(
        &db,
        ada,
        "Four",
        StartRun {
            new_topic: true,
            ..next.clone()
        },
    )
    .await;
    assert_eq!(plain.private, None);

    // Nobody else deletes it, and one that is not private is not deleted this way.
    for (who, what) in [(ben, first.conversation_id), (ada, plain.conversation_id)] {
        let refused = private::forget(&db, who, Some(what)).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound);
    }
    private::forget(&db, ada, Some(first.conversation_id))
        .await
        .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(runs::get(&mut tx, first.id).await.is_err());
    assert!(runs::get(&mut tx, other.id).await.is_ok());
    drop(tx);
    assert!(
        runs::start(
            &db,
            ada,
            StartRun {
                text: "Five".into(),
                ..next
            }
        )
        .await
        .is_err()
    );
    assert_eq!(private::forget(&db, ada, None).await.unwrap(), 1);
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(runs::get(&mut tx, plain.id).await.is_ok());
}

#[tokio::test]
async fn one_at_work_is_stopped_first() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let job = run_job(&db, ada, "Not private").await;
    let (run, _) = runs::start(
        &db,
        ada,
        StartRun {
            text: "At work".into(),
            ..privately(Private::Blank)
        },
    )
    .await
    .unwrap();
    sqlx::query("UPDATE runs SET status = 'running' WHERE id = $1")
        .bind(run.id)
        .execute(db.system())
        .await
        .unwrap();
    // A worker has it: without one, stopping ends it at once.
    let held = sqlx::query(
        "UPDATE jobs SET status = 'running', lease_expires_at = now() + interval '1 minute'
         WHERE payload->>'run_id' = $1::text",
    )
    .bind(run.id)
    .execute(db.system())
    .await
    .unwrap();
    assert_eq!(held.rows_affected(), 1);
    private::forget(&db, ada, Some(run.conversation_id))
        .await
        .unwrap();
    let (asked, kept): (bool, i64) = sqlx::query_as(
        "SELECT cancel_requested, (SELECT count(*) FROM conversations WHERE private IS NOT NULL) FROM runs WHERE id = $1",
    )
    .bind(run.id)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!((asked, kept), (true, 1), "it goes once it has stopped");
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(
        private::kept(&mut tx).await.unwrap().is_empty(),
        "and it is shown no more"
    );
    drop(tx);
    sqlx::query("UPDATE runs SET status = 'cancelled', finished_at = now() WHERE id = $1")
        .bind(run.id)
        .execute(db.system())
        .await
        .unwrap();
    assert_eq!(private::sweep(&db, Some(24)).await.unwrap(), 1);
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(runs::get(&mut tx, job.run_id).await.is_ok());
}

#[tokio::test]
async fn private_mode_leaves_no_words_in_the_log_either() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let mut tx = db.scoped(ada).await.unwrap();
    bragnan_memory::store::set_private_mode(&mut tx, true)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let text = format!("Tell me about the {MARK}");
    ask(&db, ada, &text, StartRun::default()).await;
    assert_eq!(private::sweep_mode(&db, 1).await.unwrap(), 0);
    sqlx::query("UPDATE messages SET created_at = created_at - interval '25 hours'")
        .execute(db.system())
        .await
        .unwrap();
    private::sweep_mode(&db, 1).await.unwrap();
    assert_eq!(tables_with(&db, MARK).await, Vec::<String>::new());
}

#[tokio::test]
async fn a_request_deleted_leaves_no_words_and_its_neighbours_stay() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    let first = ask(&db, ada, "Three menus for the week", StartRun::default()).await;
    let after = || StartRun {
        conversation_id: Some(first.conversation_id),
        ..Default::default()
    };
    let copy = ask(&db, ada, MARK, after()).await;
    let last = ask(&db, ada, "And a list", after()).await;
    sqlx::query(
        "INSERT INTO notifications (id, tenant_id, user_id, kind, title, body, subject)
         VALUES ($1, $2, $3, 'run.limit', 'Paused', $4, jsonb_build_object('kind', 'run', 'id', $5::uuid))",
    )
    .bind(Uuid::now_v7())
    .bind(ada.tenant_id)
    .bind(ada.user_id)
    .bind(MARK)
    .bind(copy.id)
    .execute(db.system())
    .await
    .unwrap();

    // Not somebody else's, and all of them or none.
    let refused = erase(&db, bob, &[copy.id]).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound);
    let refused = erase(&db, ada, &[copy.id, Uuid::now_v7()]).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound);
    assert!(!tables_with(&db, MARK).await.is_empty());

    // Said twice is once.
    assert_eq!(erase(&db, ada, &[copy.id, copy.id]).await.unwrap(), 1);
    assert_eq!(tables_with(&db, MARK).await, Vec::<String>::new());
    let mut tx = db.scoped(ada).await.unwrap();
    let kept: Vec<Uuid> = board::topic(&mut tx, last.id, None)
        .await
        .unwrap()
        .requests
        .iter()
        .map(|r| r.run_id)
        .collect();
    assert_eq!(kept, [first.id, last.id]);
    drop(tx);

    // With nothing left, their conversation and their topic go too.
    assert_eq!(erase(&db, ada, &[first.id, last.id]).await.unwrap(), 2);
    let left: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM conversations), (SELECT count(*) FROM messages),
                (SELECT count(*) FROM contexts)",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(left, (0, 0, 0));
}

#[tokio::test]
async fn a_request_at_work_is_not_deleted() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let over = ask(&db, ada, "Over", StartRun::default()).await;
    let (busy, _) = runs::start(
        &db,
        ada,
        StartRun {
            text: "At work".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let refused = erase(&db, ada, &[over.id, busy.id]).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict);
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(runs::get(&mut tx, over.id).await.is_ok(), "all of them, or none");
}
