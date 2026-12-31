#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Conversations of a shared space (ADR-0271): who reads them, who writes in them, what Bragnan works with there, and that nothing
//! else of anybody is opened by it.

use bragnan_agent::executor::execute;
use bragnan_agent::feature_requests::Setup;
use bragnan_agent::runs::{self, Run, RunJob, StartRun};
use bragnan_agent::threads::{self, Said, Thread, Written};
use bragnan_agent::tools::Registry;
use bragnan_agent::{group_space, private};
use bragnan_automations::{Automation, Definition, Status};
use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::features::On;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_tasks::{Actor, Fields, NewTask};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

/// An owner, a member and a viewer of a space, and somebody of the same instance who is not in it.
struct Crew {
    db: Db,
    ada: Scope,
    bob: Scope,
    eve: Scope,
    cyd: Scope,
    space: Uuid,
}

impl Crew {
    async fn new() -> Self {
        let db = fresh_db().await;
        let tenant = Uuid::now_v7();
        let mut people = Vec::new();
        for name in ["ada", "bob", "eve", "cyd"] {
            people.push(seed(&db, tenant, &format!("{name}@example.test"), false).await);
        }
        let [ada, bob, eve, cyd] = people[..] else {
            unreachable!()
        };
        let space = Uuid::now_v7();
        sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'Boat', $3)")
            .bind(space)
            .bind(tenant)
            .bind(ada.user_id)
            .execute(db.system())
            .await
            .unwrap();
        for (who, role) in [(ada, "owner"), (bob, "member"), (eve, "viewer")] {
            sqlx::query(
                "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
            )
            .bind(tenant)
            .bind(space)
            .bind(who.user_id)
            .bind(role)
            .execute(db.system())
            .await
            .unwrap();
        }
        Self {
            db,
            ada,
            bob,
            eve,
            cyd,
            space,
        }
    }

    async fn asks(&self, who: Scope, thread: Written, text: &str) -> Result<Run, Error> {
        let input = StartRun {
            text: text.into(),
            thread: Some(thread),
            ..StartRun::default()
        };
        runs::start(&self.db, who, input).await.map(|(run, _)| run)
    }

    /// Does a request, and gives what its tools answered.
    async fn works(&self, who: Scope, run: &Run) -> String {
        let tools = Registry::builtin().with_setup(Setup {
            switches: On::read(|_| None).unwrap(),
            ..Setup::default()
        });
        let job = RunJob {
            run_id: run.id,
            tenant_id: who.tenant_id,
            user_id: who.user_id,
        };
        let models = std::env::temp_dir().join("bragnan-no-models");
        let embedders = bragnan_agent::memory::Embedders::new(env(), Mode::Test, models);
        let stop = CancellationToken::new();
        execute(&self.db, &env(), Mode::Test, &tools, &embedders, &job, &stop)
            .await
            .unwrap();
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT string_agg(tool_result::text, ' ') FROM run_steps WHERE run_id = $1 AND kind = 'tool'",
        )
        .bind(run.id)
        .fetch_one(self.db.system())
        .await
        .unwrap()
        .unwrap_or_default()
    }

    async fn list(&self, who: Scope) -> Vec<Thread> {
        let mut tx = self.db.scoped(who).await.unwrap();
        threads::list(&mut tx, self.space).await.unwrap()
    }

    async fn said(&self, who: Scope, thread: Uuid) -> Vec<Said> {
        let mut tx = self.db.scoped(who).await.unwrap();
        threads::said(&mut tx, thread, None, 50).await.unwrap()
    }

    /// What somebody sees of requests, messages and conversations, whatever asks the database.
    async fn sees(&self, who: Scope) -> (i64, i64, i64, i64) {
        let mut tx = self.db.scoped(who).await.unwrap();
        sqlx::query_as(
            "SELECT (SELECT count(*) FROM runs), (SELECT count(*) FROM messages), (SELECT count(*) FROM conversations),
                    (SELECT count(*) FROM run_events)",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    }

    async fn task(&self, who: Scope, space: Option<Uuid>, title: &str) {
        let mut tx = self.db.scoped(who).await.unwrap();
        let new = NewTask {
            workspace_id: space,
            title: title.into(),
            fields: Fields::default(),
            proposed: false,
        };
        bragnan_tasks::create(&mut tx, Actor::user(who.user_id), new)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

fn kind<T: std::fmt::Debug>(r: Result<T, Error>) -> ErrorKind {
    r.unwrap_err().kind
}

#[tokio::test]
async fn members_read_a_conversation_of_their_space_and_nobody_else_does() {
    let c = Crew::new().await;
    // Asked with the space open, and private: neither was written for the others.
    let alone = StartRun {
        text: "A present for Bob".into(),
        workspace_id: Some(c.space),
        ..StartRun::default()
    };
    runs::start(&c.db, c.ada, alone).await.unwrap();
    assert!(c.list(c.bob).await.is_empty());

    let first = c
        .asks(
            c.ada,
            Written::New { space: c.space },
            "What is left to do on the boat?",
        )
        .await
        .unwrap();
    c.works(c.ada, &first).await;
    let thread = first.thread_id.unwrap();
    for who in [c.ada, c.bob, c.eve] {
        let said = c.said(who, thread).await;
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].asked, "What is left to do on the boat?");
        assert!(said[0].answer.is_some());
        assert_eq!(said[0].mine, who.user_id == c.ada.user_id);
    }
    assert!(c.list(c.cyd).await.is_empty());
    assert!(c.said(c.cyd, thread).await.is_empty());

    // Nothing else is opened: not one row of hers more, by any other way.
    assert_eq!(c.sees(c.bob).await, (0, 0, 0, 0));
    assert_eq!(c.sees(c.eve).await, (0, 0, 0, 0));

    // Bob goes on in the same conversation, in one of his own; somebody who only reads does not, nor does an outsider.
    let second = c
        .asks(c.bob, Written::In(thread), "And the sails?")
        .await
        .unwrap();
    assert_eq!(second.thread_id, Some(thread));
    assert_ne!(second.conversation_id, first.conversation_id);
    assert_eq!(
        kind(c.asks(c.eve, Written::In(thread), "Me too").await),
        ErrorKind::Forbidden
    );
    assert_eq!(
        kind(c.asks(c.eve, Written::New { space: c.space }, "Me too").await),
        ErrorKind::Forbidden
    );
    assert_eq!(
        kind(c.asks(c.cyd, Written::In(thread), "Me too").await),
        ErrorKind::NotFound
    );
    assert_eq!(
        kind(c.asks(c.cyd, Written::New { space: c.space }, "Me too").await),
        ErrorKind::NotFound
    );

    // The database refuses it too, whatever the program asks.
    let mut tx = c.db.scoped(c.eve).await.unwrap();
    let forced = sqlx::query(
        "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, private, space_id, thread_id)
         SELECT gen_random_uuid(), tenant_id, workspace_id, owner_user_id, id, 'x', 'blank', $1, $2 FROM agents
          WHERE owner_user_id = app_user()",
    )
    .bind(c.space)
    .bind(thread)
    .execute(&mut *tx)
    .await;
    assert!(forced.is_err());
    drop(tx);

    // The model is told what the others said, as words between quotes.
    let mut tx = c.db.scoped(c.bob).await.unwrap();
    let guide = group_space::guide(&c.db, &mut tx, &second)
        .await
        .unwrap()
        .unwrap();
    assert!(
        guide.contains("\"Boat\"") && guide.contains("What is left to do on the boat?"),
        "{guide}"
    );
    assert!(!guide.contains("present"), "{guide}");
    drop(tx);

    // He leaves the space: nothing of it is his to read, and nothing of his is hers.
    sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
        .bind(c.space)
        .bind(c.bob.user_id)
        .execute(c.db.system())
        .await
        .unwrap();
    assert!(c.said(c.bob, thread).await.is_empty());
    assert_eq!(
        kind(c.asks(c.bob, Written::In(thread), "Still there?").await),
        ErrorKind::NotFound
    );
    assert_eq!(c.said(c.ada, thread).await.len(), 2);
}

#[tokio::test]
async fn it_works_with_what_the_space_shares_and_nothing_of_who_asks() {
    let c = Crew::new().await;
    c.task(c.bob, None, "Bob’s dentist").await;
    c.task(c.ada, Some(c.space), "Paint the hull").await;
    let asked = c
        .asks(
            c.bob,
            Written::New { space: c.space },
            "What is left? [[tool:list_tasks {}]]",
        )
        .await
        .unwrap();
    let found = c.works(c.bob, &asked).await;
    assert!(
        found.contains("Paint the hull") && !found.contains("dentist"),
        "{found}"
    );

    let thread = asked.thread_id.unwrap();
    let learns = c
        .asks(
            c.bob,
            Written::In(thread),
            r#"Remember [[tool:remember {"content":"Bob likes tea"}]]"#,
        )
        .await
        .unwrap();
    c.works(c.bob, &learns).await;
    let learned: i64 = sqlx::query_scalar("SELECT count(*) FROM memory_items")
        .fetch_one(c.db.system())
        .await
        .unwrap();
    assert_eq!(learned, 0);

    // A file of his own is not sent with what everybody reads.
    let home: Uuid = sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = $1")
        .bind(c.bob.user_id)
        .fetch_one(c.db.system())
        .await
        .unwrap();
    let file = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO files (id, tenant_id, workspace_id, name, mime, size, sha256)
         VALUES ($1, $2, $3, 'salary.txt', 'text/plain', 1, repeat('a', 64))",
    )
    .bind(file)
    .bind(c.bob.tenant_id)
    .bind(home)
    .execute(c.db.system())
    .await
    .unwrap();
    let sent = StartRun {
        text: "Read this".into(),
        thread: Some(Written::In(thread)),
        attachments: vec![file],
        ..StartRun::default()
    };
    assert_eq!(kind(runs::start(&c.db, c.bob, sent).await), ErrorKind::Validation);

    // A goal is kept by one person: its turns are work done alone, in a conversation of their own.
    let goal = StartRun {
        text: "Plan the whole year".into(),
        thread: Some(Written::In(thread)),
        goal: Some(bragnan_agent::goals::Towards::Said),
        ..StartRun::default()
    };
    assert_eq!(kind(runs::start(&c.db, c.bob, goal).await), ErrorKind::Conflict);

    // Going on with his conversation from elsewhere would be read by all without a word: refused.
    let elsewhere = StartRun {
        text: "And my salary?".into(),
        conversation_id: Some(asked.conversation_id),
        ..StartRun::default()
    };
    assert_eq!(
        kind(runs::start(&c.db, c.bob, elsewhere).await),
        ErrorKind::Validation
    );
    // Nor is what all have read answered another time in its place.
    assert_eq!(
        kind(runs::ask_anew(&c.db, c.bob, asked.id, None, None, false).await),
        ErrorKind::Validation
    );
}

#[tokio::test]
async fn it_stays_until_it_is_deleted_and_says_what_is_new() {
    let c = Crew::new().await;
    let asked = c
        .asks(c.ada, Written::New { space: c.space }, "The harbour")
        .await
        .unwrap();
    c.works(c.ada, &asked).await;
    let thread = asked.thread_id.unwrap();

    assert!(!c.list(c.ada).await[0].unread);
    assert!(c.list(c.bob).await[0].unread);
    let mut tx = c.db.scoped(c.bob).await.unwrap();
    let marked = threads::mark(&mut tx, c.bob, thread, true, Some(true))
        .await
        .unwrap();
    assert!(!marked.unread && marked.told);
    tx.commit().await.unwrap();
    assert_eq!(threads::listeners(&c.db, asked.id).await.unwrap().len(), 1);

    // Older than any private request is kept: it stays, and it is not among them.
    sqlx::query("UPDATE conversations SET updated_at = now() - interval '90 days'")
        .execute(c.db.system())
        .await
        .unwrap();
    sqlx::query("UPDATE messages SET created_at = now() - interval '90 days'")
        .execute(c.db.system())
        .await
        .unwrap();
    private::sweep(&c.db, Some(1)).await.unwrap();
    private::sweep_mode(&c.db, 1).await.unwrap();
    assert_eq!(c.said(c.bob, thread).await.len(), 1);
    let mut tx = c.db.scoped(c.ada).await.unwrap();
    assert!(private::kept(&mut tx).await.unwrap().is_empty());
    drop(tx);

    // Whoever writes names it; only who began it, or who looks after the space, deletes it.
    let mut tx = c.db.scoped(c.bob).await.unwrap();
    assert_eq!(
        threads::rename(&mut tx, thread, " The  port ")
            .await
            .unwrap()
            .title,
        "The port"
    );
    assert_eq!(
        kind(threads::delete(&mut tx, c.bob, thread).await),
        ErrorKind::Forbidden
    );
    drop(tx);
    let mut tx = c.db.scoped(c.eve).await.unwrap();
    assert_eq!(
        kind(threads::rename(&mut tx, thread, "Mine").await),
        ErrorKind::Forbidden
    );
    drop(tx);
    let mut tx = c.db.scoped(c.ada).await.unwrap();
    threads::delete(&mut tx, c.ada, thread).await.unwrap();
    tx.commit().await.unwrap();
    assert!(c.list(c.bob).await.is_empty());
    // What was written in it goes like any private request.
    private::sweep(&c.db, Some(1)).await.unwrap();
    assert_eq!(c.sees(c.ada).await, (0, 0, 0, 0));
}

impl Crew {
    /// An automation of somebody that answers everybody in the space.
    async fn automation(&self, who: Scope, space: Option<Uuid>, config: Value) -> Result<Automation, Error> {
        let mut tx = self.db.scoped(who).await?;
        let new: Definition = serde_json::from_value(json!({
            "name": "The weather at sea", "workspace_id": space, "trigger": "schedule", "schedule_kind": "cron",
            "schedule": "0 7 * * *", "action": "agent_run", "action_config": config,
        }))
        .unwrap();
        let made = bragnan_automations::create(&mut tx, &new, false, OffsetDateTime::now_utc()).await?;
        tx.commit().await.unwrap();
        Ok(made)
    }

    /// Its request, as the worker starts it.
    async fn comes(&self, who: Scope, automation: Uuid) -> Result<Run, Error> {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, dedup_key, status)
             VALUES ($1, $2, $3, $4, 'schedule', now(), 'schedule:' || $1::text, 'running')",
        )
        .bind(id)
        .bind(who.tenant_id)
        .bind(automation)
        .bind(who.user_id)
        .execute(self.db.system())
        .await
        .unwrap();
        let input = StartRun {
            text: "The automation \"The weather at sea\": say the wind".into(),
            new_topic: true,
            automation: Some((automation, id)),
            thread: Some(Written::Automation(automation)),
            ..StartRun::default()
        };
        let run = runs::start(&self.db, who, input).await.map(|(run, _)| run)?;
        sqlx::query("UPDATE automation_runs SET run_id = $2 WHERE id = $1")
            .bind(id)
            .bind(run.id)
            .execute(self.db.system())
            .await
            .unwrap();
        Ok(run)
    }
}

#[tokio::test]
async fn an_automation_answers_everybody_in_its_space() {
    let c = Crew::new().await;
    let wind = json!({ "prompt": "Say the wind", "for_space": true });
    // For oneself there is nobody to answer; who only reads the space does not write in it.
    assert_eq!(
        kind(c.automation(c.bob, None, wind.clone()).await),
        ErrorKind::Validation
    );
    assert_eq!(
        kind(c.automation(c.eve, Some(c.space), wind.clone()).await),
        ErrorKind::Validation
    );
    let made = c.automation(c.bob, Some(c.space), wind).await.unwrap();
    // One of his for himself alone is not the affair of the others.
    c.automation(c.bob, Some(c.space), json!({ "prompt": "My salary" }))
        .await
        .unwrap();

    // Chosen before it ever answered; somebody outside the space chooses nothing there.
    let choose = |who, told| {
        let (c, id) = (&c, made.id);
        async move {
            let mut tx = c.db.scoped(who).await?;
            threads::tell_of_automation(&mut tx, who, c.space, id, told).await?;
            tx.commit().await.map_err(bragnan_db::db_err)
        }
    };
    assert_eq!(kind(choose(c.cyd, false).await), ErrorKind::NotFound);
    choose(c.ada, false).await.unwrap();

    let first = c.comes(c.bob, made.id).await.unwrap();
    c.works(c.bob, &first).await;
    let again = c.comes(c.bob, made.id).await.unwrap();
    c.works(c.bob, &again).await;
    assert_eq!(first.thread_id, again.thread_id);
    let thread = first.thread_id.unwrap();
    let said = c.said(c.ada, thread).await;
    assert_eq!(said.len(), 2);
    assert_eq!(said[0].automation.as_deref(), Some("The weather at sea"));
    assert_eq!(said[0].asked, "Say the wind");

    let still: Vec<Uuid> = threads::listeners(&c.db, first.id)
        .await
        .unwrap()
        .into_iter()
        .map(|l| l.user_id)
        .collect();
    assert_eq!(still, [c.eve.user_id]);
    choose(c.ada, true).await.unwrap();

    // All the others are told, but who said no; never whoever it belongs to, whom the automation tells itself.
    let told = |found: Vec<threads::Listener>| {
        let mut ids: Vec<Uuid> = found.into_iter().map(|l| l.user_id).collect();
        ids.sort();
        ids
    };
    let mut both = vec![c.ada.user_id, c.eve.user_id];
    both.sort();
    assert_eq!(told(threads::listeners(&c.db, again.id).await.unwrap()), both);
    let mut tx = c.db.scoped(c.eve).await.unwrap();
    assert!(threads::get(&mut tx, thread).await.unwrap().told);
    threads::mark(&mut tx, c.eve, thread, true, None).await.unwrap();
    assert!(threads::get(&mut tx, thread).await.unwrap().told);
    threads::mark(&mut tx, c.eve, thread, false, Some(false))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let only = vec![c.ada.user_id];
    // The same choice, in the list of the automations and in the conversation: hers alone.
    let told_of = |who| {
        let c = &c;
        async move {
            let mut tx = c.db.scoped(who).await.unwrap();
            threads::automations(&mut tx, c.space).await.unwrap()[0].told
        }
    };
    assert!(!told_of(c.eve).await && told_of(c.ada).await);
    assert_eq!(told(threads::listeners(&c.db, again.id).await.unwrap()), only);

    // Nothing new: nobody hears of it.
    sqlx::query("UPDATE automation_runs SET ending = 'nothing' WHERE run_id = $1")
        .bind(again.id)
        .execute(c.db.system())
        .await
        .unwrap();
    assert!(threads::listeners(&c.db, again.id).await.unwrap().is_empty());
    assert_eq!(c.said(c.ada, thread).await.len(), 1);

    // The members see it, and not what it is given; an outsider sees none.
    let seen = |who| {
        let c = &c;
        async move {
            let mut tx = c.db.scoped(who).await.unwrap();
            threads::automations(&mut tx, c.space).await.unwrap()
        }
    };
    let shown = seen(c.eve).await;
    assert_eq!(shown.len(), 1);
    assert_eq!((shown[0].id, shown[0].thread_id), (made.id, Some(thread)));
    assert!(!shown[0].mine && seen(c.bob).await[0].mine);
    assert!(seen(c.cyd).await.is_empty());

    // Who runs the space pauses it, and its owner is told; a member does not.
    let mut tx = c.db.scoped(c.eve).await.unwrap();
    let refused = threads::pause_automation(&mut tx, c.eve, c.space, made.id).await;
    assert_eq!(kind(refused), ErrorKind::Forbidden);
    drop(tx);
    let mut tx = c.db.scoped(c.ada).await.unwrap();
    threads::pause_automation(&mut tx, c.ada, c.space, made.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(seen(c.ada).await[0].status, Status::Paused);
    let heard: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = 'automation.paused'",
    )
    .bind(c.bob.user_id)
    .fetch_one(c.db.system())
    .await
    .unwrap();
    assert_eq!(heard, 1);

    // Out of the space, it answers there no more.
    sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
        .bind(c.space)
        .bind(c.bob.user_id)
        .execute(c.db.system())
        .await
        .unwrap();
    assert!(c.comes(c.bob, made.id).await.is_err());
}
