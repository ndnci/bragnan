#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A request that checks its answer before it gives it (ADR-0237), end to end with the offline model.

use bragnan_agent::events;
use bragnan_agent::executor::execute;
use bragnan_agent::memory::Embedders;
use bragnan_agent::runs::{self, Run, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, testing::fresh_db};
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

struct Told {
    run: Run,
    answer: String,
    /// What the screens were told of the check, in order.
    check: Vec<Value>,
    /// How many times the model wrote: its drafts, and what was asked aside.
    steps: usize,
}

impl Told {
    fn states(&self) -> Vec<&str> {
        self.check.iter().map(|c| c["state"].as_str().unwrap()).collect()
    }

    /// Whether each point holds in the end.
    fn holds(&self) -> Vec<Option<bool>> {
        let last = self.check.last().unwrap();
        last["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["holds"].as_bool())
            .collect()
    }
}

async fn ask(db: &Db, me: Scope, text: &str, self_check: bool) -> Told {
    let (run, _) = runs::start(
        db,
        me,
        StartRun {
            text: text.into(),
            self_check,
            ..StartRun::default()
        },
    )
    .await
    .unwrap();
    let job = RunJob {
        run_id: run.id,
        tenant_id: me.tenant_id,
        user_id: me.user_id,
    };
    let embedders = Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-no-models"));
    execute(
        db,
        &env(),
        Mode::Test,
        &Registry::builtin(),
        &embedders,
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let run = runs::get(&mut tx, run.id).await.unwrap();
    let answer = runs::messages(&mut tx, run.conversation_id, 10).await.unwrap();
    let all = events::list_after(&mut tx, run.id, 0, 200).await.unwrap();
    Told {
        answer: answer.last().unwrap().content.clone(),
        steps: all.iter().filter(|e| e.kind == "step.created").count(),
        check: all
            .into_iter()
            .filter(|e| e.kind == "run.check")
            .map(|e| e.payload)
            .collect(),
        run,
    }
}

#[tokio::test]
async fn what_does_not_hold_is_corrected_before_anyone_sees_it() {
    let db = fresh_db().await;
    let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let menu = "A menu. [[never:ham]] [[say]]Monday: pasta with ham [[better]]Monday: pasta with peas";
    let told = ask(&db, me, menu, true).await;
    assert_eq!(told.run.status, "succeeded", "{:?}", told.run.error_message);
    assert_eq!(told.answer, "Monday: pasta with peas");
    assert_eq!(
        told.states(),
        ["listing", "writing", "checking", "correcting", "checking", "done"]
    );
    // Why it was corrected is told, with the words that showed it.
    let wrong = &told.check[3]["points"][0];
    assert_eq!(
        (wrong["holds"].as_bool(), wrong["quote"].as_str()),
        (Some(false), Some("ham"))
    );
    assert_eq!(told.holds(), [Some(true), Some(true)]);
    assert_eq!(told.check[5]["corrections"], 1);

    // The same message without it is answered at once.
    let plain = ask(&db, me, menu, false).await;
    assert_eq!(plain.answer, "Monday: pasta with ham");
    assert_eq!((plain.check.len(), plain.steps), (0, 1));
}

#[tokio::test]
async fn it_ends_when_a_correction_repairs_nothing_and_says_what_is_left() {
    let db = fresh_db().await;
    let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let told = ask(&db, me, "A menu. [[never:ham]] [[say]]Monday: ham", true).await;
    assert_eq!(
        (told.run.status.as_str(), told.answer.as_str()),
        ("succeeded", "Monday: ham")
    );
    // One correction, which changed nothing: no second one.
    assert_eq!(told.states().iter().filter(|s| **s == "correcting").count(), 1);
    assert_eq!(told.states().last(), Some(&"done"));
    assert_eq!(told.holds(), [Some(false), Some(true)]);
    // The points, two drafts and two checks: it counts the tries, and they end.
    assert_eq!(told.steps, 5);
}

#[tokio::test]
async fn without_points_the_answer_is_given_and_it_says_that_it_was_not_checked() {
    let db = fresh_db().await;
    let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let told = ask(&db, me, "A menu. [[no points]] [[say]]Monday: soup", true).await;
    assert_eq!(
        (told.run.status.as_str(), told.answer.as_str()),
        ("succeeded", "Monday: soup")
    );
    assert_eq!(told.states(), ["listing", "unavailable"]);
}
