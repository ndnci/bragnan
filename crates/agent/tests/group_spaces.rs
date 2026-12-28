#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A group of a chat app tied to a shared space (ADR-0221): who is answered, with what, and what is never reached.

use bragnan_agent::executor::execute;
use bragnan_agent::feature_requests::Setup;
use bragnan_agent::runs::{self, RunJob};
use bragnan_agent::tools::Registry;
use bragnan_agent::{chat, group_space, private};
use bragnan_channels::places::{self, At, Group, Named};
use bragnan_channels::testing::FakeChats;
use bragnan_channels::{Channel, Clients, Inbound, Kind, links};
use bragnan_core::config::Mode;
use bragnan_core::features::On;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_tasks::{Actor, Fields, NewTask};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

const GROUP: &str = "-100500";

/// Two members of a shared space, somebody who is in the group and not in the space, and the group.
struct Party {
    db: Db,
    calls: FakeChats,
    clients: Clients,
    ada: Scope,
    bob: Scope,
    cyd: Scope,
    space: Uuid,
}

fn message(id: u32, sender: &str, mentioned: Option<bool>, words: &str) -> Inbound {
    Inbound {
        at: At {
            sender: Some(sender.into()),
            group: mentioned.map(|_| Named {
                title: Some("The boat".into()),
            }),
            mentioned: mentioned.unwrap_or_default(),
            ..At::default()
        },
        update_id: id.to_string(),
        from: mentioned.map_or(sender, |_| GROUP).into(),
        lang: None,
        kind: Kind::Text {
            name: sender.into(),
            text: words.into(),
        },
    }
}

async fn member(db: &Db, who: Scope, space: Uuid, role: &str) {
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
    )
    .bind(who.tenant_id)
    .bind(space)
    .bind(who.user_id)
    .bind(role)
    .execute(db.system())
    .await
    .unwrap();
}

async fn task(db: &Db, scope: Scope, space: Option<Uuid>, title: &str) {
    let mut tx = db.scoped(scope).await.unwrap();
    let new = NewTask {
        workspace_id: space,
        title: title.into(),
        fields: Fields::default(),
        proposed: false,
    };
    bragnan_tasks::create(&mut tx, Actor::user(scope.user_id), new)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

impl Party {
    async fn new() -> Self {
        let db = fresh_db().await;
        let calls = FakeChats::start().await;
        let clients = calls.clients().with_spaces(true);
        let tenant = Uuid::now_v7();
        let mut people = Vec::new();
        for (i, name) in ["ada", "bob", "cyd"].into_iter().enumerate() {
            let scope = seed(&db, tenant, &format!("{name}@example.test"), false).await;
            let mut tx = db.scoped(scope).await.unwrap();
            let (code, _) = links::create_code(&mut tx, scope, Channel::TELEGRAM)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let start = message(i as u32 + 1, name, None, &format!("/start {code}"));
            chat::handle(&db, &clients, Channel::TELEGRAM, start)
                .await
                .unwrap();
            people.push(scope);
        }
        let (ada, bob, cyd) = (people[0], people[1], people[2]);
        let space = Uuid::now_v7();
        sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'Boat', $3)")
            .bind(space)
            .bind(tenant)
            .bind(ada.user_id)
            .execute(db.system())
            .await
            .unwrap();
        member(&db, ada, space, "owner").await;
        member(&db, bob, space, "member").await;
        Self {
            db,
            calls,
            clients,
            ada,
            bob,
            cyd,
            space,
        }
    }

    /// One message in the group, and what was answered at once.
    async fn hears(&self, id: u32, sender: &str, mentioned: bool, words: &str) -> String {
        let before = self.calls.sent("sendMessage").len();
        let said = message(id, sender, Some(mentioned), words);
        chat::handle(&self.db, &self.clients, Channel::TELEGRAM, said)
            .await
            .unwrap();
        self.said(before)
    }

    fn said(&self, before: usize) -> String {
        let said = self.calls.sent("sendMessage").split_off(before);
        let texts: Vec<&str> = said.iter().filter_map(|m| m["text"].as_str()).collect();
        texts.join("\n")
    }

    async fn requests(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM runs")
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }

    async fn last(&self) -> Uuid {
        sqlx::query_scalar("SELECT run_id FROM chat_runs ORDER BY created_at DESC LIMIT 1")
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }

    /// Does the last request, and gives what its tools answered.
    async fn works(&self, who: Scope) -> (runs::Run, String) {
        let run_id = self.last().await;
        let switches = On::read(|v| (v == "BRAGNAN_FEATURE_GROUP_SPACES").then(|| "on".into())).unwrap();
        let tools = Registry::builtin().with_setup(Setup {
            switches,
            ..Setup::default()
        });
        let job = RunJob {
            run_id,
            tenant_id: who.tenant_id,
            user_id: who.user_id,
        };
        let models = std::env::temp_dir().join("bragnan-no-models");
        let embedders = bragnan_agent::memory::Embedders::new(env(), Mode::Test, models);
        let stop = CancellationToken::new();
        execute(&self.db, &env(), Mode::Test, &tools, &embedders, &job, &stop)
            .await
            .unwrap();
        chat::relay(&self.db, &self.clients).await.unwrap();
        let mut tx = self.db.scoped(who).await.unwrap();
        let run = runs::get(&mut tx, run_id).await.unwrap();
        let results: Option<String> = sqlx::query_scalar(
            "SELECT string_agg(s.tool_result::text, ' ') FROM run_steps s WHERE s.run_id = $1 AND s.kind = 'tool'",
        )
        .bind(run_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        (run, results.unwrap_or_default())
    }

    async fn group(&self) -> Group {
        places::find(&self.db, Channel::TELEGRAM, GROUP)
            .await
            .unwrap()
            .unwrap()
    }

    async fn tie(&self, who: Scope, space: Option<Uuid>) -> Result<Group, bragnan_core::Error> {
        let id = self.group().await.id;
        let mut tx = self.db.scoped(who).await.unwrap();
        let group = places::set_space(&mut tx, who, id, space).await?;
        tx.commit().await.unwrap();
        Ok(group)
    }
}

#[tokio::test]
async fn a_group_tied_to_a_space_answers_its_members_about_that_space_only() {
    let p = Party::new().await;
    task(&p.db, p.ada, None, "Ada’s present").await;
    task(&p.db, p.bob, None, "Bob’s dentist").await;
    task(&p.db, p.ada, Some(p.space), "Paint the hull").await;

    // Connected for herself first: everything she writes, with what is hers.
    p.hears(10, "ada", false, "/here all").await;
    p.hears(11, "ada", false, "What now? [[tool:list_tasks {}]]")
        .await;
    let (alone, found) = p.works(p.ada).await;
    assert!(found.contains("present"), "{found}");
    assert_eq!((alone.space_id, alone.private), (None, None));

    // Only who connected it ties it, to a space they look after.
    assert!(p.tie(p.bob, Some(p.space)).await.is_err());
    let elsewhere = Uuid::now_v7();
    assert!(p.tie(p.ada, Some(elsewhere)).await.is_err());
    let tied = p.tie(p.ada, Some(p.space)).await.unwrap();
    assert_eq!((tied.space_id, tied.every_message), (Some(p.space), false));

    // Bob is answered when he calls the assistant, with the tasks of the space and none of his own.
    let before = p.requests().await;
    assert_eq!(p.hears(20, "bob", false, "Lunch?").await, "");
    assert_eq!(p.requests().await, before);
    assert_eq!(
        p.hears(21, "bob", true, "What is left? [[tool:list_tasks {}]]")
            .await,
        ""
    );
    let (asked, found) = p.works(p.bob).await;
    assert!(found.contains("Paint the hull"), "{found}");
    assert!(
        !found.contains("dentist") && !found.contains("present"),
        "{found}"
    );
    assert_eq!(asked.private.as_deref(), Some("blank"));
    assert_eq!(asked.space_id, Some(p.space));

    // What he has made goes into the space, though he named none.
    p.hears(
        22,
        "bob",
        true,
        r#"Note it [[tool:create_task {"title":"Buy ropes","user_requested":true}]]"#,
    )
    .await;
    let (second, _) = p.works(p.bob).await;
    assert_eq!(second.conversation_id, asked.conversation_id);
    let kept: Uuid = sqlx::query_scalar("SELECT workspace_id FROM tasks WHERE title = 'Buy ropes'")
        .fetch_one(p.db.system())
        .await
        .unwrap();
    assert_eq!(kept, p.space);

    // Nothing else of him is offered.
    p.hears(
        23,
        "bob",
        true,
        r#"Remember [[tool:remember {"content":"Bob likes tea"}]]"#,
    )
    .await;
    p.works(p.bob).await;
    let learned: i64 = sqlx::query_scalar("SELECT count(*) FROM memory_items")
        .fetch_one(p.db.system())
        .await
        .unwrap();
    assert_eq!(learned, 0);

    // Ada goes on in a conversation of the space, not in the one about her own things, and is told what Bob asked.
    p.hears(24, "ada", true, "And the sails?").await;
    let (hers, _) = p.works(p.ada).await;
    assert_ne!(hers.conversation_id, alone.conversation_id);
    let mut tx = p.db.scoped(p.ada).await.unwrap();
    let guide = group_space::guide(&p.db, &mut tx, &hers).await.unwrap().unwrap();
    assert!(
        guide.contains("\"Boat\"") && guide.contains("What is left?"),
        "{guide}"
    );
    assert!(!guide.contains("What now?"), "{guide}");
    // None of it is among her private requests: it is in the group.
    assert!(private::kept(&mut tx).await.unwrap().is_empty());
    drop(tx);

    // Who is not in the space gets silence, and so does everybody once the instance turned it off.
    let before = p.requests().await;
    assert_eq!(p.hears(30, "cyd", true, "And me?").await, "");
    let off = p.clients.clone().with_spaces(false);
    for (id, who) in [(31, "ada"), (32, "bob")] {
        let said = message(id, who, Some(true), "Hello");
        chat::handle(&p.db, &off, Channel::TELEGRAM, said).await.unwrap();
    }
    assert_eq!(p.requests().await, before);
}

#[tokio::test]
async fn commands_in_the_group_of_a_space_are_about_the_conversation() {
    let p = Party::new().await;
    p.hears(10, "ada", false, "/here").await;
    p.tie(p.ada, Some(p.space)).await.unwrap();

    let own = p.hears(11, "bob", false, "/tasks").await;
    assert!(own.contains("private chat"), "{own}");
    let help = p.hears(12, "bob", false, "/help").await;
    assert!(help.contains("/new") && !help.contains("/agenda"), "{help}");
    let here = p.hears(13, "bob", false, "/here all").await;
    assert!(here.contains("“Boat”"), "{here}");
    assert!(!p.group().await.every_message);
    // Ada cannot ask for every message either: a space answers who calls the assistant.
    p.hears(14, "ada", false, "/here all").await;
    assert!(!p.group().await.every_message);

    let refused = p.hears(15, "bob", false, "/unlink").await;
    assert!(refused.contains("someone else"), "{refused}");
    p.group().await;

    // Bob leaves the space: nothing more for him, nor for anybody once Ada has left it too.
    let leaves = async |who: Scope| {
        sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
            .bind(p.space)
            .bind(who.user_id)
            .execute(p.db.system())
            .await
            .unwrap();
    };
    leaves(p.bob).await;
    let before = p.requests().await;
    assert_eq!(p.hears(20, "bob", true, "Hello").await, "");
    member(&p.db, p.bob, p.space, "member").await;
    leaves(p.ada).await;
    assert_eq!(p.hears(21, "bob", true, "Hello").await, "");
    assert_eq!(p.hears(22, "ada", true, "Hello").await, "");
    assert_eq!(p.requests().await, before);

    // She can still take the assistant out of the group.
    p.hears(23, "ada", false, "/unlink").await;
    assert!(
        places::find(&p.db, Channel::TELEGRAM, GROUP)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(p.cyd.tenant_id, p.ada.tenant_id);
}

#[tokio::test]
async fn a_database_within_a_space_gives_that_space_alone() {
    let p = Party::new().await;
    task(&p.db, p.bob, None, "Bob’s dentist").await;
    task(&p.db, p.ada, Some(p.space), "Paint the hull").await;
    let titles = async |db: &Db, who: Scope| -> Vec<String> {
        let mut tx = db.scoped(who).await.unwrap();
        sqlx::query_scalar("SELECT title FROM tasks ORDER BY title")
            .fetch_all(&mut *tx)
            .await
            .unwrap()
    };
    assert_eq!(titles(&p.db, p.bob).await.len(), 2);
    let within = p.db.within(Some(p.space));
    assert_eq!(titles(&within, p.bob).await, ["Paint the hull"]);
    // It takes away and never gives: somebody who is not in the space sees nothing.
    assert!(titles(&within, p.cyd).await.is_empty());
    let mut tx = within.scoped(p.bob).await.unwrap();
    assert_eq!(
        bragnan_files::writable_workspace(&mut tx, None).await.unwrap(),
        p.space
    );
    assert_eq!(bragnan_tasks::personal_workspace(&mut tx).await.unwrap(), p.space);
}
