#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What is proposed under an answer and beside a message (ADR-0230): only where it can be taken, and not for ever.

use bragnan_agent::advice::{self, Ways};
use bragnan_agent::goals::Towards;
use bragnan_agent::private::Private;
use bragnan_agent::runs::{self, Run, StartRun};
use bragnan_core::features::On;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_identity::profile::{self, ProfileUpdate};
use bragnan_providers::thinking::Thinking;
use uuid::Uuid;

mod common;
use common::seed;

const ALL: Ways = Ways {
    think: true,
    compare: true,
    research: true,
    check: true,
    automate: false,
    goal: true,
};
const ANSWER: &str = "It may be 42.\n\n```view:advice\n{\"way\": \"think\", \"why\": \"To check it.\"}\n```";

fn features(advice: &str) -> On {
    On::read(|name: &str| (name == "BRAGNAN_FEATURE_ADVICE").then(|| advice.to_owned())).unwrap()
}

struct World {
    db: Db,
    me: Scope,
}

impl World {
    async fn new() -> Self {
        let db = fresh_db().await;
        let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
        Self { db, me }
    }

    async fn ask(&self, input: StartRun) -> Run {
        runs::start(&self.db, self.me, input).await.unwrap().0
    }

    async fn say(&self, text: &str) -> Run {
        self.ask(StartRun {
            text: text.into(),
            ..StartRun::default()
        })
        .await
    }

    /// Answers with an advice, and ends.
    async fn answered(&self, run: &Run) {
        runs::add_answer(&self.db, self.me, run, ANSWER, ALL)
            .await
            .unwrap();
        sqlx::query("UPDATE runs SET status = 'succeeded' WHERE id = $1")
            .bind(run.id)
            .execute(self.db.system())
            .await
            .unwrap();
    }

    async fn ways(&self, run: &Run, on: &On) -> Ways {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        advice::ways(&mut tx, on, run, ALL).await.unwrap()
    }

    /// Whether it is proposed that what `run` asks for comes by itself.
    async fn again(&self, run: &Run) -> bool {
        let can = Ways {
            automate: true,
            ..Ways::default()
        };
        let mut tx = self.db.scoped(self.me).await.unwrap();
        advice::ways(&mut tx, &features("on"), run, can)
            .await
            .unwrap()
            .automate
    }

    /// Said some days ago.
    async fn said(&self, text: &str, days: i32) -> Run {
        let run = self.say(text).await;
        sqlx::query(
            "UPDATE runs SET created_at = created_at - make_interval(days => $2), status = 'succeeded' WHERE id = $1",
        )
        .bind(run.id)
        .bind(days)
        .execute(self.db.system())
        .await
        .unwrap();
        run
    }

    async fn first(&self, run: &Run, text: &str) -> bool {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let first = advice::could_go_first(&mut tx, &features("on"), run, text)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        first
    }

    async fn kept(&self, run: &Run) -> (Option<String>, bool) {
        sqlx::query_as("SELECT advice, advice_taken FROM runs WHERE id = $1")
            .bind(run.id)
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn only_what_the_person_asked_themselves_is_advised_and_only_if_they_want() {
    let w = World::new().await;
    let on = features("on");
    let run = w.say("Which of the two is right?").await;
    assert_eq!(w.ways(&run, &on).await, ALL);
    assert_eq!(w.ways(&run, &features("off")).await, Ways::default());
    // It thought as deeply as it can: only the others are left.
    let deep = w
        .ask(StartRun {
            text: "Again".into(),
            thinking: Some(Thinking::Deep),
            ..StartRun::default()
        })
        .await;
    assert!(!w.ways(&deep, &on).await.think);
    let blank = w
        .ask(StartRun {
            text: "Between us".into(),
            private: Some(Private::Blank),
            ..StartRun::default()
        })
        .await;
    assert_eq!(w.ways(&blank, &on).await, Ways::default());
    let update = ProfileUpdate {
        preferences: Some(PreferencesUpdate {
            advice: Some(false),
            ..PreferencesUpdate::default()
        }),
        ..ProfileUpdate::default()
    };
    profile::update(&w.db, w.me, update).await.unwrap();
    assert_eq!(w.ways(&run, &on).await, Ways::default());
}

#[tokio::test]
async fn five_left_alone_and_it_stops_for_a_month() {
    let w = World::new().await;
    let on = features("on");
    for n in 0..5 {
        let run = w.say(&format!("Question {n}")).await;
        assert_eq!(w.ways(&run, &on).await, ALL, "after {n}");
        w.answered(&run).await;
        assert_eq!(w.kept(&run).await, (Some("think".into()), false));
    }
    let run = w.say("One more").await;
    assert_eq!(w.ways(&run, &on).await, Ways::default());
    sqlx::query("UPDATE runs SET created_at = created_at - interval '31 days' WHERE advice IS NOT NULL")
        .execute(w.db.system())
        .await
        .unwrap();
    assert_eq!(w.ways(&run, &on).await, ALL);
}

#[tokio::test]
async fn the_message_after_it_that_thinks_longer_takes_the_advice() {
    let w = World::new().await;
    let asked = w.say("Is it 42?").await;
    w.answered(&asked).await;
    let after = |thinking| StartRun {
        text: "Go over it again".into(),
        conversation_id: Some(asked.conversation_id),
        thinking,
        ..StartRun::default()
    };
    for (thinking, taken) in [(None, false), (Some(Thinking::Deep), true)] {
        // Only the answer just before counts: the other message goes.
        let run = w.ask(after(thinking)).await;
        let mut tx = w.db.scoped(w.me).await.unwrap();
        advice::taken_by(&mut tx, &run).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(w.kept(&asked).await, (Some("think".into()), taken));
        sqlx::query("DELETE FROM runs WHERE id = $1")
            .bind(run.id)
            .execute(w.db.system())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a_message_in_a_hurry_could_go_first_when_others_work() {
    let w = World::new().await;
    let text = "Urgent: when does the train leave?";
    let alone = w.say(text).await;
    assert!(!w.first(&alone, text).await, "nothing else works");
    let run = w.say(text).await;
    assert!(w.first(&run, text).await);
    assert_eq!(w.kept(&run).await, (Some("urgent".into()), false));
    assert!(!w.first(&run, "When does the train leave?").await);
    // It is only proposed: the other one goes on.
    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert_eq!(runs::get(&mut tx, alone.id).await.unwrap().gives_way_to, None);
}

#[tokio::test]
async fn an_advice_that_nobody_opened_is_not_shown() {
    let w = World::new().await;
    let run = w.say("Is it 42?").await;
    // The model wrote one all the same: advice is off, stopped for a month, or another way than those it was given.
    let think = false;
    for open in [Ways::default(), Ways { think, ..ALL }] {
        let kept = runs::add_answer(&w.db, w.me, &run, ANSWER, open).await.unwrap();
        assert_eq!(kept.content, "It may be 42.");
        assert_eq!(w.kept(&run).await.0, None);
    }
    // Cut short, it is not shown as the code it is, and the rest of the answer stays.
    for (wrote, shown) in [
        (
            "It may be 42.\n\n```view:advice\n{\"way\": \"thi",
            "It may be 42.",
        ),
        ("One.\n\n```view:advice\n{}\n```\n\nTwo.", "One.\n\nTwo."),
        (
            "Code:\n\n```rust\nfn main() {}\n```\n",
            "Code:\n\n```rust\nfn main() {}\n```\n",
        ),
    ] {
        assert_eq!(ALL.only(wrote), shown);
    }
}

#[tokio::test]
async fn what_is_asked_on_three_days_could_come_by_itself_and_is_proposed_once() {
    let w = World::new().await;
    w.said("What is the weather in Paris on 12/26?", 2).await;
    // Twice the same day is one day, and another subject does not count.
    w.said("Weather in Paris?", 1).await;
    let run = w.said("Paris weather please", 1).await;
    assert!(!w.again(&run).await, "two days only");
    let other = w.say("What is the news in Paris?").await;
    assert!(!w.again(&other).await);
    let run = w.say("What's the weather in Paris?").await;
    assert!(w.again(&run).await);

    // A word or two that are said every day are not a subject.
    for days in 1..4 {
        w.said("Thank you!", days).await;
    }
    let thanks = w.say("Thank you!").await;
    assert!(!w.again(&thanks).await);

    // Proposed once, it is not proposed again, taken or not.
    let open = Ways {
        automate: true,
        ..Ways::default()
    };
    let answer = "Sunny.\n\n```view:advice\n{\"way\": \"automate\", \"why\": \"Each morning at 7.\"}\n```";
    runs::add_answer(&w.db, w.me, &run, answer, open).await.unwrap();
    assert_eq!(w.kept(&run).await, (Some("automate".into()), false));
    let later = w.say("Weather in Paris?").await;
    assert!(!w.again(&later).await);

    // The automation made in that conversation is what it proposed.
    let mut tx = w.db.scoped(w.me).await.unwrap();
    advice::automated(&mut tx, run.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(w.kept(&run).await, (Some("automate".into()), true));
}

#[tokio::test]
async fn long_work_can_be_made_a_goal_once_in_a_conversation() {
    let w = World::new().await;
    let run = w.say("Compare ten electric bikes").await;
    assert!(w.ways(&run, &features("on")).await.goal);
    let answer = "Two of them.\n\n```view:advice\n{\"way\": \"goal\", \"why\": \"Eight are left.\"}\n```";
    runs::add_answer(&w.db, w.me, &run, answer, ALL).await.unwrap();
    assert_eq!(w.kept(&run).await, (Some("goal".into()), false));
    let mut tx = w.db.scoped(w.me).await.unwrap();
    advice::followed(&mut tx, run.id, "goal").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(w.kept(&run).await, (Some("goal".into()), true));

    let towards = w
        .ask(StartRun {
            text: "Compare ten cars".into(),
            goal: Some(Towards::Said),
            ..StartRun::default()
        })
        .await;
    assert!(!w.ways(&towards, &features("on")).await.goal, "it has one");
}

#[tokio::test]
async fn what_an_automation_does_already_or_is_old_or_private_is_not_proposed() {
    const RATE: &str = "Show me the exchange rate of the dollar";
    let w = World::new().await;
    for days in [80, 70, 1] {
        w.said(RATE, days).await;
    }
    let run = w.say(RATE).await;
    assert!(!w.again(&run).await, "too long ago");
    w.said(RATE, 2).await;
    assert!(w.again(&run).await);
    let private = w
        .ask(StartRun {
            text: RATE.into(),
            private: Some(Private::Blank),
            ..StartRun::default()
        })
        .await;
    assert!(!w.again(&private).await);

    let definition = serde_json::from_value(serde_json::json!({
        "name": "Dollar",
        "trigger": "schedule",
        "schedule_kind": "cron",
        "schedule": "0 8 * * *",
        "action": "agent_run",
        "action_config": { "prompt": "Each morning, tell me the exchange rate of the dollar in euros." }
    }))
    .unwrap();
    let mut tx = w.db.scoped(w.me).await.unwrap();
    bragnan_automations::create(&mut tx, &definition, false, time::OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(!w.again(&run).await, "it comes by itself already");
}
