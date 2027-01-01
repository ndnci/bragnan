//! What the automations of a shared space answer, told in the brief of each member (ADR-0274): done once for everybody, quoted at the
//! time of each, and never lost when a brief does not come.
#![allow(clippy::unwrap_used)]

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::threads::Written;
use bragnan_automations::brief::{self, Brief, Day, NewBrief, Source};
use bragnan_automations::engine::{self, RunStarter, StartFuture};
use bragnan_automations::gather::Gathers;
use bragnan_automations::of_spaces::{self, FromSpace, Spaces};
use bragnan_automations::{self as automations, Definition};
use bragnan_core::error::Error;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify::{New, Priority};
use serde_json::json;
use time::OffsetDateTime;
use time::macros::datetime;
use uuid::Uuid;

/// Starts what comes in the conversation of the space, as the worker does.
struct Starter(Db);

impl RunStarter for Starter {
    fn start<'a>(&'a self, scope: Scope, text: String, automation: (Uuid, Uuid)) -> StartFuture<'a> {
        Box::pin(async move {
            let for_space: bool = sqlx::query_scalar(
                "SELECT coalesce((action_config ->> 'for_space')::boolean, false) FROM automations WHERE id = $1",
            )
            .bind(automation.0)
            .fetch_one(self.0.system())
            .await
            .unwrap();
            let input = StartRun {
                text,
                new_topic: true,
                automation: Some(automation),
                thread: for_space.then_some(Written::Automation(automation.0)),
                ..StartRun::default()
            };
            runs::start(&self.0, scope, input).await.map(|(run, _)| run.id)
        })
    }
}

/// A club: Ada made its calendar, Bob reads it, Eve has no brief.
struct Club {
    db: Db,
    ada: Scope,
    bob: Scope,
    eve: Scope,
    space: Uuid,
}

const MADE: OffsetDateTime = datetime!(2027-03-01 12:00 UTC);

impl Club {
    async fn new() -> Self {
        let db = fresh_db().await;
        let pool = db.system();
        let (tenant, space) = (Uuid::now_v7(), Uuid::now_v7());
        sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
            .bind(tenant)
            .execute(pool)
            .await
            .unwrap();
        let mut people = Vec::new();
        for name in ["ada", "bob", "eve"] {
            let (user, own) = (Uuid::now_v7(), Uuid::now_v7());
            sqlx::query("INSERT INTO users (id, tenant_id, email, display_name, timezone) VALUES ($1, $2, $3, $4, 'Europe/Paris')")
                .bind(user)
                .bind(tenant)
                .bind(format!("{name}@example.test"))
                .bind(name)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)")
                .bind(own)
                .bind(tenant)
                .bind(user)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')")
                .bind(tenant)
                .bind(own)
                .bind(user)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)",
            )
            .bind(Uuid::now_v7())
            .bind(tenant)
            .bind(own)
            .bind(user)
            .execute(pool)
            .await
            .unwrap();
            people.push(Scope {
                tenant_id: tenant,
                user_id: user,
            });
        }
        let [ada, bob, eve] = people[..] else {
            unreachable!()
        };
        sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'The club', $3)")
            .bind(space)
            .bind(tenant)
            .bind(ada.user_id)
            .execute(pool)
            .await
            .unwrap();
        for (who, role) in [(ada, "owner"), (bob, "member"), (eve, "viewer")] {
            sqlx::query("INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)")
                .bind(tenant)
                .bind(space)
                .bind(who.user_id)
                .bind(role)
                .execute(pool)
                .await
                .unwrap();
        }
        Self {
            db,
            ada,
            bob,
            eve,
            space,
        }
    }

    /// Ada's, which answers everybody in the club each day at that hour, in Paris.
    async fn calendar(&self, cron: &str) -> Uuid {
        let new: Definition = serde_json::from_value(json!({
            "name": "Club calendar", "workspace_id": self.space, "trigger": "schedule", "schedule_kind": "cron", "schedule": cron,
            "action": "agent_run", "action_config": { "prompt": "What is on today?", "for_space": true },
        }))
        .unwrap();
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let made = automations::create(&mut tx, &new, false, MADE).await.unwrap();
        tx.commit().await.unwrap();
        made.id
    }

    async fn brief(
        &self,
        who: Scope,
        time: &str,
        spaces: Option<Spaces>,
        ids: Vec<Uuid>,
    ) -> Result<Brief, Error> {
        let mut tx = self.db.scoped(who).await?;
        let wanted = NewBrief {
            time: time.into(),
            days: Day::ALL.to_vec(),
            reads: vec![Source::Tasks],
            words: None,
            past_limits: None,
            gathers: Some(Gathers::OneHour),
            spaces,
            space_ids: Some(ids),
        };
        let made = brief::set(&mut tx, &wanted, false, MADE).await?;
        tx.commit().await.unwrap();
        Ok(made)
    }

    async fn pass(&self, now: OffsetDateTime) {
        let pool = self.db.system();
        engine::schedule_due(pool, now).await.unwrap();
        engine::execute(&self.db, &Starter(self.db.clone()), now)
            .await
            .unwrap();
        engine::reconcile(pool, now).await.unwrap();
        of_spaces::release(pool, true, now).await.unwrap();
    }

    /// The requests under way end, with this answer.
    async fn end(&self, answer: &str, status: &str) -> Vec<Uuid> {
        let pool = self.db.system();
        sqlx::query(
            "INSERT INTO messages (id, tenant_id, conversation_id, user_id, run_id, role, content)
             SELECT gen_random_uuid(), tenant_id, conversation_id, user_id, id, 'agent', $1 FROM runs WHERE status = 'queued'",
        )
        .bind(answer)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query_scalar("UPDATE runs SET status = $1::run_status WHERE status = 'queued' RETURNING id")
            .bind(status)
            .fetch_all(pool)
            .await
            .unwrap()
    }

    /// What telling a member of an answer does: kept for their brief, or not.
    async fn kept(&self, who: Scope, run: Uuid, now: OffsetDateTime) -> bool {
        let notice = New {
            user_id: who.user_id,
            kind: "space.answered",
            title: "Club calendar".into(),
            body: Some("Training is at 18:00.".into()),
            subject: json!({ "kind": "thread", "id": Uuid::nil() }),
            priority: Priority::Normal,
            group_key: None,
            dedup_key: Some(format!("space.answered:{run}")),
        };
        of_spaces::hold(self.db.system(), run, &notice, now)
            .await
            .unwrap()
    }

    /// The last thing asked for somebody.
    async fn asked(&self, who: Scope) -> Option<String> {
        sqlx::query_scalar(
            "SELECT content FROM messages WHERE role = 'user' AND user_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1",
        )
        .bind(who.user_id)
        .fetch_optional(self.db.system())
        .await
        .unwrap()
    }

    /// The notices somebody got, by kind.
    async fn told(&self, who: Scope) -> Vec<String> {
        sqlx::query_scalar("SELECT kind FROM notifications WHERE user_id = $1 ORDER BY created_at, id")
            .bind(who.user_id)
            .fetch_all(self.db.system())
            .await
            .unwrap()
    }

    async fn waiting(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM brief_answers")
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn one_answer_is_told_in_the_brief_of_each_member() {
    let c = Club::new().await;
    let calendar = c.calendar("0 7 * * *").await;
    let hers = c.brief(c.ada, "07:30", None, vec![]).await.unwrap();
    assert_eq!(hers.spaces, Spaces::All, "at first");
    assert_eq!(hers.from_spaces.len(), 1);
    assert_eq!(
        (hers.from_spaces[0].space.as_str(), hers.from_spaces[0].stands),
        ("The club", FromSpace::Told)
    );
    c.brief(c.bob, "08:00", None, vec![]).await.unwrap();

    // 07:00 in Paris: it works, once.
    let seven = datetime!(2027-03-02 06:00 UTC);
    c.pass(seven).await;
    let run = c.end("Training is at 18:00.", "succeeded").await[0];
    let minute = datetime!(2027-03-02 06:01 UTC);
    assert!(c.kept(c.bob, run, minute).await);
    assert!(
        !c.kept(c.eve, run, minute).await,
        "without a brief, she is told at once"
    );
    c.pass(minute).await;
    assert!(c.told(c.ada).await.is_empty() && c.told(c.bob).await.is_empty());
    assert_eq!(c.waiting().await, 2);

    // Each hears of it at their own time, and it was not done again.
    c.pass(datetime!(2027-03-02 06:30 UTC)).await;
    let asked = c.asked(c.ada).await.unwrap();
    assert!(
        asked.contains("Training is at 18:00.") && asked.contains("The club"),
        "{asked}"
    );
    assert!(!asked.contains("What is on today?"));
    assert!(c.asked(c.bob).await.is_none());
    let outside: bool =
        sqlx::query_scalar("SELECT outside_content FROM automation_runs WHERE automation_id = $1")
            .bind(hers.automation_id)
            .fetch_one(c.db.system())
            .await
            .unwrap();
    assert!(outside, "others may have written what it quotes");
    c.end("Your day.", "succeeded").await;
    c.pass(datetime!(2027-03-02 07:00 UTC)).await;
    assert!(c.asked(c.bob).await.unwrap().contains("Training is at 18:00."));
    c.end("His day.", "succeeded").await;
    c.pass(datetime!(2027-03-02 07:01 UTC)).await;
    assert_eq!(
        c.told(c.ada).await,
        ["automation.result"],
        "one message: the brief"
    );
    assert_eq!(c.told(c.bob).await, ["automation.result"]);
    assert_eq!(c.waiting().await, 0);
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM automation_runs WHERE automation_id = $1")
        .bind(calendar)
        .fetch_one(c.db.system())
        .await
        .unwrap();
    assert_eq!(runs, 1);
}

#[tokio::test]
async fn a_brief_waits_a_few_minutes_for_what_comes_at_its_time() {
    let c = Club::new().await;
    c.calendar("30 7 * * *").await;
    let b = c.brief(c.ada, "07:30", None, vec![]).await.unwrap();
    let state = async || -> (String, Option<String>) {
        sqlx::query_as("SELECT status::text, error_code FROM automation_runs WHERE automation_id = $1 ORDER BY scheduled_for DESC LIMIT 1")
            .bind(b.automation_id)
            .fetch_one(c.db.system())
            .await
            .unwrap()
    };
    c.pass(datetime!(2027-03-02 06:30 UTC)).await;
    assert_eq!(state().await, ("queued".into(), Some("waits_for_spaces".into())));
    c.end("Training is at 18:00.", "succeeded").await;
    c.pass(datetime!(2027-03-02 06:31 UTC)).await;
    c.pass(datetime!(2027-03-02 06:32 UTC)).await;
    assert_eq!(state().await.0, "running");
    assert!(c.asked(c.ada).await.unwrap().contains("Training is at 18:00."));
    c.end("Your day.", "succeeded").await;
    c.pass(datetime!(2027-03-02 06:33 UTC)).await;

    // The day after, the answer takes too long: the brief comes without it, and it comes alone.
    c.pass(datetime!(2027-03-03 06:30 UTC)).await;
    c.pass(datetime!(2027-03-03 06:35 UTC)).await;
    assert_eq!(state().await.0, "queued");
    c.pass(datetime!(2027-03-03 06:41 UTC)).await;
    assert_eq!(state().await.0, "running");
    assert!(!c.asked(c.ada).await.unwrap().contains("Training is at 18:00."));
    c.end("Late.", "succeeded").await;
    c.pass(datetime!(2027-03-03 06:42 UTC)).await;
    assert_eq!(c.told(c.ada).await.len(), 3, "two briefs, and the late answer");
    assert_eq!(c.waiting().await, 0);
}

#[tokio::test]
async fn nothing_is_lost_when_a_brief_does_not_come() {
    let c = Club::new().await;
    c.calendar("0 7 * * *").await;
    let hers = c.brief(c.ada, "07:30", None, vec![]).await.unwrap();
    c.brief(c.bob, "07:30", None, vec![]).await.unwrap();

    // Ada pauses hers after the answer; the request of Bob's fails.
    c.pass(datetime!(2027-03-02 06:00 UTC)).await;
    let run = c.end("Training is at 18:00.", "succeeded").await[0];
    assert!(c.kept(c.bob, run, datetime!(2027-03-02 06:01 UTC)).await);
    c.pass(datetime!(2027-03-02 06:01 UTC)).await;
    let mut tx = c.db.scoped(c.ada).await.unwrap();
    automations::set_paused(&mut tx, hers.automation_id, true, datetime!(2027-03-02 06:10 UTC))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    c.pass(datetime!(2027-03-02 06:11 UTC)).await;
    assert_eq!(c.told(c.ada).await, ["automation.result"]);
    c.pass(datetime!(2027-03-02 06:30 UTC)).await;
    c.end("", "failed").await;
    c.pass(datetime!(2027-03-02 06:31 UTC)).await;
    assert!(c.told(c.bob).await.contains(&"space.answered".to_owned()));
    assert_eq!(c.waiting().await, 0);

    // Who left the space since hears of nothing, in the brief or alone.
    c.pass(datetime!(2027-03-03 06:00 UTC)).await;
    let run = c.end("Training is at 19:00.", "succeeded").await[0];
    assert!(c.kept(c.bob, run, datetime!(2027-03-03 06:01 UTC)).await);
    sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
        .bind(c.space)
        .bind(c.bob.user_id)
        .execute(c.db.system())
        .await
        .unwrap();
    let before = c.told(c.bob).await.len();
    c.pass(datetime!(2027-03-03 06:30 UTC)).await;
    assert!(!c.asked(c.bob).await.unwrap().contains("Training is at 19:00."));
    c.pass(datetime!(2027-03-03 06:45 UTC)).await;
    assert_eq!(c.told(c.bob).await.len(), before);
    assert_eq!(c.waiting().await, 0);
}

#[tokio::test]
async fn each_member_chooses_for_themselves() {
    let c = Club::new().await;
    let calendar = c.calendar("0 7 * * *").await;
    let late = c.calendar("0 9 * * *").await;
    let code = |r: Result<Brief, Error>| {
        r.unwrap_err()
            .fields
            .iter()
            .map(|f| format!("{}:{}", f.field, f.code))
            .collect::<Vec<_>>()
    };
    let own: Uuid =
        sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1 AND kind = 'personal'")
            .bind(c.bob.user_id)
            .fetch_one(c.db.system())
            .await
            .unwrap();
    assert_eq!(
        code(c.brief(c.bob, "07:30", Some(Spaces::Only), vec![]).await),
        ["space_ids:required"]
    );
    // Neither one's personal space nor that of others.
    assert_eq!(
        code(c.brief(c.bob, "07:30", Some(Spaces::Only), vec![own]).await),
        ["space_ids:invalid"]
    );
    let only = c
        .brief(c.bob, "07:30", Some(Spaces::Only), vec![c.space])
        .await
        .unwrap();
    assert_eq!((only.spaces, only.space_ids), (Spaces::Only, vec![c.space]));
    // What is not said stays.
    let again = c.brief(c.bob, "07:30", None, vec![]).await.unwrap();
    assert_eq!((again.spaces, again.space_ids), (Spaces::Only, vec![c.space]));

    let choose = async |who: Scope, id: Uuid, chosen: Option<bool>| -> Result<(), Error> {
        let mut tx = c.db.scoped(who).await?;
        of_spaces::choose(&mut tx, c.space, id, chosen, MADE).await?;
        tx.commit().await.unwrap();
        Ok(())
    };
    let stands = async |who: Scope, id: Uuid| {
        let mut tx = c.db.scoped(who).await.unwrap();
        let all = of_spaces::standing(&mut tx, MADE).await.unwrap();
        all.into_iter().find(|l| l.automation_id == id).map(|l| l.stands)
    };
    c.brief(c.ada, "07:30", None, vec![]).await.unwrap();
    choose(c.bob, calendar, Some(false)).await.unwrap();
    assert_eq!(stands(c.bob, calendar).await, Some(FromSpace::Apart));
    assert_eq!(
        stands(c.ada, calendar).await,
        Some(FromSpace::Told),
        "for himself alone"
    );
    choose(c.bob, calendar, None).await.unwrap();
    assert_eq!(stands(c.bob, calendar).await, Some(FromSpace::Told));

    // One that comes after the brief is never moved for it.
    let e = choose(c.bob, late, Some(true)).await.unwrap_err();
    assert_eq!(e.fields[0].code, "after_brief");
    assert_eq!(stands(c.bob, late).await, Some(FromSpace::Apart));
    assert!(choose(c.bob, Uuid::now_v7(), Some(true)).await.is_err());

    let none = c.brief(c.bob, "07:30", Some(Spaces::None), vec![]).await.unwrap();
    assert!(none.from_spaces.iter().all(|l| l.stands == FromSpace::Apart));
}
