#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Texts kept up to date on a page, against a real database: written at once and at their time, for their owner alone, who is sent
//! no message; never past their cap, nor for nobody.

use bragnan_agent::runs::{self, StartRun};
use bragnan_automations::brief::Day;
use bragnan_automations::engine::{self, RunStarter, StartFuture};
use bragnan_automations::kept::{self, Kept, NewKept, State, UNSEEN};
use bragnan_automations::{self as automations, RunStatus};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

struct Starter {
    db: Db,
    on: bool,
}

impl RunStarter for Starter {
    fn start<'a>(&'a self, scope: Scope, text: String, automation: (Uuid, Uuid)) -> StartFuture<'a> {
        Box::pin(async move {
            let asked = StartRun {
                text,
                new_topic: true,
                automation: Some(automation),
                ..Default::default()
            };
            Ok(runs::start(&self.db, scope, asked).await?.0.id)
        })
    }

    fn kept_texts(&self) -> bool {
        self.on
    }
}

async fn person(db: &Db, name: &str) -> Scope {
    let (tenant, user, ws) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    for (sql, ids, named) in [
        (
            "INSERT INTO tenants (id, name) VALUES ($1, 't')",
            vec![tenant],
            false,
        ),
        (
            "INSERT INTO users (id, tenant_id, email, display_name, timezone)
             VALUES ($1, $2, $3 || '@example.test', $3, 'Europe/Paris')",
            vec![user, tenant],
            true,
        ),
        (
            "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
            vec![ws, tenant, user],
            false,
        ),
        (
            "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
            vec![tenant, ws, user],
            false,
        ),
        (
            "INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)",
            vec![Uuid::now_v7(), tenant, ws, user],
            false,
        ),
    ] {
        let mut q = sqlx::query(sql);
        for id in ids {
            q = q.bind(id);
        }
        if named {
            q = q.bind(name);
        }
        q.execute(db.system()).await.unwrap();
    }
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

fn new(asks: &str) -> NewKept {
    NewKept {
        name: None,
        asks: asks.into(),
        hours: Some(2),
        time: None,
        days: Vec::new(),
        monthly_budget_micros: 1_000_000,
    }
}

async fn make(db: &Db, who: Scope, k: &NewKept) -> Kept {
    let mut tx = db.scoped(who).await.unwrap();
    let made = kept::create(&mut tx, k, false, OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    made
}

async fn look(db: &Db, who: Scope, id: Uuid) -> Result<Kept, Error> {
    let mut tx = db.scoped(who).await.unwrap();
    let seen = kept::look(&mut tx, id, OffsetDateTime::now_utc()).await?;
    tx.commit().await.unwrap();
    Ok(seen)
}

/// Puts it on a page of its owner.
async fn show(db: &Db, who: Scope, id: Uuid) {
    let page = Uuid::now_v7();
    sqlx::query("INSERT INTO pages (id, tenant_id, user_id, name) VALUES ($1, $2, $3, 'The town')")
        .bind(page)
        .bind(who.tenant_id)
        .bind(who.user_id)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO page_tiles (page_id, tenant_id, user_id, kind, config, x, y, w, h)
         VALUES ($1, $2, $3, 'written', jsonb_build_object('automation_id', $4::text), 0, 0, 6, 6)",
    )
    .bind(page)
    .bind(who.tenant_id)
    .bind(who.user_id)
    .bind(id)
    .execute(db.system())
    .await
    .unwrap();
}

/// Its time has come, once more. There is one run for each time, to the second, and the tests go faster than that: the
/// times of the runs so far are forgotten.
async fn due(db: &Db, id: Uuid) {
    sqlx::query("UPDATE automation_runs SET dedup_key = id::text WHERE automation_id = $1")
        .bind(id)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query("UPDATE automations SET next_run_at = $2 WHERE id = $1")
        .bind(id)
        .bind(OffsetDateTime::now_utc() - Duration::seconds(5))
        .execute(db.system())
        .await
        .unwrap();
}

/// What is under way is answered: what was asked.
async fn answer(db: &Db, text: &str, cost: i64) -> String {
    let pool = db.system();
    let here = Starter {
        db: db.clone(),
        on: true,
    };
    engine::tick(db, &here).await.unwrap();
    let run: Uuid = sqlx::query_scalar("SELECT run_id FROM automation_runs WHERE status = 'running'")
        .fetch_one(pool)
        .await
        .unwrap();
    let asked: String =
        sqlx::query_scalar("SELECT content FROM messages WHERE run_id = $1 AND role = 'user'")
            .bind(run)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id)
         SELECT gen_random_uuid(), tenant_id, conversation_id, user_id, 'agent', $2, id FROM runs WHERE id = $1",
    )
    .bind(run)
    .bind(text)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE runs SET status = 'succeeded', cost_micros = $2 WHERE id = $1")
        .bind(run)
        .bind(cost)
        .execute(pool)
        .await
        .unwrap();
    engine::reconcile(pool, OffsetDateTime::now_utc()).await.unwrap();
    asked
}

/// How the last of its runs ended, and how many there are.
async fn ended(db: &Db, who: Scope, id: Uuid) -> (RunStatus, Option<String>, usize) {
    let mut tx = db.scoped(who).await.unwrap();
    let all = automations::runs(&mut tx, id, 50).await.unwrap();
    (all[0].status, all[0].error_code.clone(), all.len())
}

#[tokio::test]
async fn it_is_written_at_once_and_read_by_its_owner_who_is_sent_nothing() {
    let db = fresh_db().await;
    let (ada, bea) = (person(&db, "ada").await, person(&db, "bea").await);
    let k = make(&db, ada, &new("What is on in town this week")).await;
    assert_eq!(
        (k.name.as_str(), k.state),
        ("What is on in town this week", State::On)
    );
    assert!(k.own && k.writing && k.last.is_none() && k.hours == Some(2) && k.next_at.is_some());
    show(&db, ada, k.automation_id).await;

    let asked = answer(&db, "A market on Sunday", 20_000).await;
    assert!(
        asked.starts_with("What is on in town this week\n") && asked.contains("replaces the one before"),
        "{asked}"
    );
    let k = look(&db, ada, k.automation_id).await.unwrap();
    assert_eq!(
        k.last.as_ref().map(|l| l.text.as_str()),
        Some("A market on Sunday")
    );
    assert_eq!((k.writing, k.spent_micros, k.failed), (false, 20_000, None));
    assert_eq!(k.pages.len(), 1);
    let told: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(told, 0, "it is on the page");

    // Nobody else reads it, nor changes it.
    let refused = look(&db, bea, k.automation_id).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound);
    let mut tx = db.scoped(bea).await.unwrap();
    assert!(
        kept::change(
            &mut tx,
            k.automation_id,
            &new("Something"),
            OffsetDateTime::now_utc()
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn it_is_changed_on_its_page_and_always_has_a_cap() {
    let db = fresh_db().await;
    let ada = person(&db, "ada").await;
    let k = make(&db, ada, &new("What is on in town this week")).await;
    show(&db, ada, k.automation_id).await;
    answer(&db, "A market on Sunday", 20_000).await;

    // Another rhythm: the text that is there stays.
    let mut other = new("What is on in town this week");
    (other.hours, other.time, other.days) = (None, Some("08:00".into()), vec![Day::Mo]);
    let mut tx = db.scoped(ada).await.unwrap();
    let now = OffsetDateTime::now_utc();
    let changed = kept::change(&mut tx, k.automation_id, &other, now).await.unwrap();
    assert!(!changed.writing && changed.time.as_deref() == Some("08:00") && changed.days == [Day::Mo]);
    // Something else to write: at once.
    other.asks = "The films of the week".into();
    let changed = kept::change(&mut tx, k.automation_id, &other, now).await.unwrap();
    assert!(changed.writing && changed.last.is_some());

    // The screen of automations would lose its rhythm, and could take the cap away.
    let a = automations::get(&mut tx, k.automation_id).await.unwrap();
    let mut d = automations::definition_of(&a);
    d.monthly_budget_micros = None;
    assert!(
        automations::update(&mut tx, k.automation_id, &d, now)
            .await
            .is_err()
    );
    tx.commit().await.unwrap();

    // What it may cost is spent: it waits for the next month, and its owner is told once.
    answer(&db, "Two films", 990_000).await;
    assert_eq!(look(&db, ada, k.automation_id).await.unwrap().state, State::Spent);
    due(&db, k.automation_id).await;
    let here = Starter {
        db: db.clone(),
        on: true,
    };
    engine::tick(&db, &here).await.unwrap();
    let (status, why, _) = ended(&db, ada, k.automation_id).await;
    assert_eq!((status, why.as_deref()), (RunStatus::Skipped, Some("budget")));
}

#[tokio::test]
async fn nothing_is_written_for_nobody() {
    let db = fresh_db().await;
    let ada = person(&db, "ada").await;
    let id = make(&db, ada, &new("The news of the town")).await.automation_id;
    show(&db, ada, id).await;
    for n in 0..UNSEEN {
        if n > 0 {
            due(&db, id).await;
        }
        answer(&db, &format!("Text {n}"), 1).await;
    }
    // Nobody looked: it stops there, and fills no history meanwhile.
    due(&db, id).await;
    let here = Starter {
        db: db.clone(),
        on: true,
    };
    for _ in 0..3 {
        engine::tick(&db, &here).await.unwrap();
    }
    let (status, why, runs) = ended(&db, ada, id).await;
    assert_eq!(
        (status, why.as_deref(), runs),
        (RunStatus::Skipped, Some("not_looked_at"), UNSEEN as usize + 1)
    );

    // A window in the background is nobody; its owner who looks has the last one, and a new one on its way.
    let mut tx = db.scoped(ada).await.unwrap();
    let unseen = kept::get(&mut tx, id).await.unwrap();
    assert!(!unseen.writing && unseen.next_at.is_none());
    drop(tx);
    let seen = look(&db, ada, id).await.unwrap();
    assert!(seen.writing && seen.next_at.is_some());
    assert_eq!(seen.last.map(|l| l.text), Some(format!("Text {}", UNSEEN - 1)));
    answer(&db, "Fresh", 1).await;
    assert!(
        !look(&db, ada, id).await.unwrap().writing,
        "looking asks for nothing more"
    );

    // Turned off on the instance: it waits.
    due(&db, id).await;
    let off = Starter {
        db: db.clone(),
        on: false,
    };
    engine::tick(&db, &off).await.unwrap();
    assert_eq!(ended(&db, ada, id).await.1.as_deref(), Some("kept_texts_off"));

    // Taken off its page: paused, at its next time.
    sqlx::query("DELETE FROM page_tiles")
        .execute(db.system())
        .await
        .unwrap();
    due(&db, id).await;
    engine::tick(&db, &here).await.unwrap();
    assert_eq!(ended(&db, ada, id).await.1.as_deref(), Some("no_page"));
    let gone = look(&db, ada, id).await.unwrap();
    assert!(gone.state == State::Paused && gone.pages.is_empty() && !gone.writing);
}
