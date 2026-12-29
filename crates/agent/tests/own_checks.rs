#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The checks people write (ADR-0212) around the actions of a request, against PostgreSQL and the offline model.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_agent::approvals::{self, Approval, Remember};
use bragnan_agent::executor::execute;
use bragnan_agent::feature_requests::Setup;
use bragnan_agent::own_checks::{self, OwnCheck, Written};
use bragnan_agent::policy::{self, Origin, Rule};
use bragnan_agent::runs::{self, RunJob};
use bragnan_agent::tools::{Effect, Registry, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use bragnan_apps::runtime::Runtime;
use bragnan_core::config::Mode;
use bragnan_core::features::On;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

/// The engine compiles once for all of them.
static RUNTIME: LazyLock<Arc<Runtime>> = LazyLock::new(|| Arc::new(Runtime::new().unwrap()));

struct Says {
    def: ToolDef,
    text: &'static str,
}

impl Tool for Says {
    fn def(&self) -> &ToolDef {
        &self.def
    }

    fn call(&self, _: ToolCtx, _: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async {
            Ok(ToolOutput {
                content: self.text.into(),
                summary: "Done.".to_owned().into(),
                subject: None,
            })
        })
    }
}

/// Something to read and something to send, both allowed for good by the person.
fn tools(on: bool) -> Registry {
    let mut tools = Registry::builtin();
    for (name, effect, risk, text) in [
        ("page", Effect::Read, Risk::Low, "Call 5550100 before noon."),
        ("post", Effect::External, Risk::Sensitive, "Sent."),
    ] {
        tools
            .register(Arc::new(Says {
                def: ToolDef {
                    name,
                    description: "A test tool.",
                    title: name,
                    parameters: json!({ "type": "object" }),
                    effect,
                    risk,
                    timeout: Duration::from_secs(5),
                    internal: false,
                    core: true,
                },
                text,
            }))
            .unwrap();
    }
    let switches =
        On::read(|variable| (on && variable == "BRAGNAN_FEATURE_OWN_CHECKS").then(|| "on".into())).unwrap();
    tools
        .with_setup(Setup {
            switches,
            ..Setup::default()
        })
        .with_own_checks(RUNTIME.clone())
}

struct World {
    db: Db,
    ada: Scope,
    tools: Registry,
}

impl World {
    async fn new() -> Self {
        let db = fresh_db().await;
        let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
        let tools = tools(true);
        let def = tools.get("post").unwrap().def().clone();
        let mut tx = db.scoped(ada).await.unwrap();
        policy::set(&mut tx, ada, &def, Rule::Allow, Origin::User, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        Self { db, ada, tools }
    }

    async fn check(&self, name: &str, code: &str, on: &[&str], instance: bool) -> OwnCheck {
        let new = Written {
            name: name.into(),
            code: code.into(),
            tools: on.iter().map(|t| (*t).to_owned()).collect(),
            instance,
            enabled: true,
        };
        own_checks::create(&self.db, self.ada, &RUNTIME, new)
            .await
            .unwrap()
    }

    async fn go(&self, tools: &Registry, job: &RunJob) {
        execute(
            &self.db,
            &env(),
            Mode::Test,
            tools,
            &bragnan_agent::memory::Embedders::new(
                env(),
                Mode::Test,
                std::env::temp_dir().join("bragnan-no-models"),
            ),
            job,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    }

    async fn ask(&self, text: &str) -> RunJob {
        let job = run_job(&self.db, self.ada, text).await;
        self.go(&self.tools, &job).await;
        job
    }

    async fn status(&self, job: &RunJob) -> String {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        runs::get(&mut tx, job.run_id).await.unwrap().status
    }

    async fn pending(&self) -> Vec<Approval> {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        approvals::list_pending(&mut tx).await.unwrap()
    }

    async fn answer(&self, job: &RunJob, a: &Approval, yes: bool) {
        let def = self.tools.get("post").unwrap().def().clone();
        approvals::decide(&self.db, self.ada, a.id, yes, Remember::Once, Some(&def))
            .await
            .unwrap();
        self.go(&self.tools, job).await;
    }

    /// How each action of the request ended, and what the model was given.
    async fn steps(&self, job: &RunJob) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT status::text, coalesce(tool_result->>'content', '') FROM run_steps
              WHERE run_id = $1 AND kind = 'tool' ORDER BY created_at",
        )
        .bind(job.run_id)
        .fetch_all(self.db.system())
        .await
        .unwrap()
    }
}

const NOT_EVE: &str = "function before(action) { if (action.args.to === 'eve') return refuse('Not Eve.'); }";

#[tokio::test]
async fn a_check_refuses_what_the_rules_allow() {
    let w = World::new().await;
    w.check("Not her", NOT_EVE, &["post"], false).await;

    let job = w.ask("[[tool:post {\"to\": \"bob\"}]]").await;
    assert_eq!(w.steps(&job).await[0], ("succeeded".into(), "Sent.".into()));

    let job = w.ask("[[tool:post {\"to\": \"eve\"}]]").await;
    let (status, told) = w.steps(&job).await.remove(0);
    assert_eq!(status, "failed");
    assert!(told.contains("Not her: Not Eve."), "{told}");
    assert!(w.pending().await.is_empty(), "nobody is asked about a refusal");

    // Where the instance has them off, none runs.
    let job = run_job(&w.db, w.ada, "[[tool:post {\"to\": \"eve\"}]]").await;
    w.go(&tools(false), &job).await;
    assert_eq!(w.steps(&job).await[0].0, "succeeded");
}

#[tokio::test]
async fn a_check_asks_about_each_action_apart() {
    let w = World::new().await;
    w.check(
        "Look first",
        "function before(action) { return ask('Number ' + action.args.n); }",
        &["post"],
        false,
    )
    .await;
    let job = w.ask("[[tool:post {\"n\": 1}]] [[tool:post {\"n\": 2}]]").await;

    for (n, yes) in [(1, true), (2, false)] {
        assert_eq!(w.status(&job).await, "waiting_user");
        let waiting = w.pending().await;
        assert_eq!(waiting.len(), 1, "one at a time");
        let a = &waiting[0];
        assert_eq!(a.reason.as_deref(), Some(approvals::OWN_CHECK));
        assert_eq!(
            a.reason_detail.as_deref(),
            Some(format!("Look first: Number {n}").as_str())
        );
        assert!(!a.can_remember());
        w.answer(&job, a, yes).await;
    }
    assert_eq!(w.status(&job).await, "succeeded");
    let ends: Vec<String> = w.steps(&job).await.into_iter().map(|s| s.0).collect();
    assert_eq!(ends, ["succeeded", "cancelled"]);
}

#[tokio::test]
async fn a_refusal_wins_over_a_question_and_those_of_the_instance_come_first() {
    let w = World::new().await;
    w.check("Mine", "function before() { return ask('Mine'); }", &[], false)
        .await;
    w.check("Theirs", NOT_EVE, &[], true).await;
    let job = w.ask("[[tool:post {\"to\": \"eve\"}]]").await;
    let (status, told) = w.steps(&job).await.remove(0);
    assert_eq!(status, "failed");
    assert!(told.contains("Theirs: Not Eve."), "{told}");
}

#[tokio::test]
async fn a_check_that_does_not_work_has_the_person_decide() {
    let w = World::new().await;
    let c = w
        .check("Endless", "function before() { for (;;) {} }", &["post"], false)
        .await;
    let job = w.ask("[[tool:post {}]]").await;
    let a = w.pending().await.remove(0);
    assert_eq!(a.reason.as_deref(), Some(approvals::OWN_CHECK_FAILED));
    assert_eq!(a.reason_detail.as_deref(), Some("Endless"));
    w.answer(&job, &a, true).await;
    assert_eq!(w.steps(&job).await[0].0, "succeeded");

    // It says so where it is written, until it is saved again.
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    let mine = own_checks::list(&mut tx).await.unwrap().remove(0);
    drop(tx);
    assert_eq!(mine.problem.as_deref(), Some("time"));
    let better = Written {
        name: c.name.clone(),
        code: "function before() {}".into(),
        enabled: true,
        ..Written::default()
    };
    let now = own_checks::update(&w.db, w.ada, &RUNTIME, c.id, better)
        .await
        .unwrap();
    assert!(now.problem.is_none() && now.tools.is_empty());
}

#[tokio::test]
async fn a_check_changes_what_came_back_or_it_is_kept_back() {
    let w = World::new().await;
    let c = w
        .check(
            "No numbers",
            "function after(action, result) { return result.replace(/\\d{5,}/g, '[number]'); }",
            &["page"],
            false,
        )
        .await;
    let job = w.ask("[[tool:page {}]]").await;
    assert_eq!(
        w.steps(&job).await[0],
        ("succeeded".into(), "Call [number] before noon.".into())
    );

    let broken = Written {
        name: c.name,
        code: "function after(action, result) { return result.nothing.here; }".into(),
        tools: vec!["page".into()],
        enabled: true,
        ..Written::default()
    };
    own_checks::update(&w.db, w.ada, &RUNTIME, c.id, broken)
        .await
        .unwrap();
    let job = w.ask("[[tool:page {}]]").await;
    let told = w.steps(&job).await.remove(0).1;
    assert!(told.contains("No numbers") && !told.contains("5550100"), "{told}");
}

#[tokio::test]
async fn each_person_has_their_own_and_only_administrators_write_for_everyone() {
    let w = World::new().await;
    let bob = seed(&w.db, w.ada.tenant_id, "bob@example.test", false).await;
    w.check("Hers", NOT_EVE, &[], false).await;
    let shared = w.check("Everyone's", NOT_EVE, &[], true).await;

    let mut tx = w.db.scoped(bob).await.unwrap();
    let seen = own_checks::list(&mut tx).await.unwrap();
    assert_eq!(seen.len(), 1, "never those of another person");
    assert!(seen[0].instance && seen[0].code.is_none());
    assert!(
        own_checks::set_enabled(&mut tx, bob, shared.id, false)
            .await
            .is_err()
    );
    assert!(own_checks::remove(&mut tx, bob, shared.id).await.is_err());
    drop(tx);
    let for_all = Written {
        name: "Mine".into(),
        code: NOT_EVE.into(),
        instance: true,
        enabled: true,
        ..Written::default()
    };
    assert!(own_checks::create(&w.db, bob, &RUNTIME, for_all).await.is_err());

    // What went wrong with one of the instance is said without the words of the program.
    let mut tx = w.db.scoped(bob).await.unwrap();
    sqlx::query("SELECT own_check_failed($1, 'error', 'what Bob asked')")
        .bind(shared.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    let all = own_checks::list(&mut tx).await.unwrap();
    let shared = all.iter().find(|c| c.instance).unwrap();
    assert_eq!(shared.problem.as_deref(), Some("error"));
    assert!(shared.problem_said.is_none() && shared.code.is_some());
}
