#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Script automations with the assistant (ADR-0066): a program's wake runs the assistant (here the offline test model) with its data
//! counted as outside content; a woken run uses the program's permission on its sites only, within
//! the day's limit, and never for a payment.

mod common;

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_agent::executor::execute;
use bragnan_agent::policy;
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::script_grants;
use bragnan_agent::tools::{Effect, Registry, Risk, ToolDef};
use bragnan_automations::engine::{self, Program, RunStarter, ScriptFuture, StartFuture};
use bragnan_automations::script::{self as scripts, Draft, Permission};
use bragnan_automations::{self as automations, Action, CatchUp, Concurrency, Definition, Trigger};
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_sandbox::{Outcome, OutputFile, RunRequest, RunResult};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn embedders() -> bragnan_agent::memory::Embedders {
    bragnan_agent::memory::Embedders::new(
        common::env(),
        Mode::Test,
        std::env::temp_dir().join("bragnan-no-models"),
    )
}

async fn run(db: &Db, scope: Scope, run_id: Uuid) {
    let job = RunJob {
        run_id,
        tenant_id: scope.tenant_id,
        user_id: scope.user_id,
    };
    execute(
        db,
        &common::env(),
        Mode::Test,
        &Registry::builtin(),
        &embedders(),
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
}

async fn run_status(db: &Db, run_id: Uuid) -> String {
    sqlx::query_scalar("SELECT status::text FROM runs WHERE id = $1")
        .bind(run_id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

/// Starts real agent runs and plays the sandbox: the program always wakes the assistant.
struct Waking(Db);

impl RunStarter for Waking {
    fn start<'a>(&'a self, scope: Scope, text: String, automation: (Uuid, Uuid)) -> StartFuture<'a> {
        Box::pin(async move {
            let start = StartRun {
                text,
                new_topic: true,
                automation: Some(automation),
                ..Default::default()
            };
            Ok(runs::start(&self.0, scope, start).await?.0.id)
        })
    }

    fn run_script<'a>(&'a self, _scope: Scope, req: RunRequest, _of: Program) -> ScriptFuture<'a> {
        Box::pin(async move {
            assert_eq!(req.allow.as_deref(), Some(&["jobs.example".to_owned()][..]));
            let result = json!({
                "end": "wake",
                "data": {"offer": "Rust developer, Lyon", "url": "https://jobs.example/offers/42"}
            })
            .to_string();
            Ok(RunResult {
                outcome: Outcome::Exited,
                exit_code: Some(0),
                stdout: "1 new offer\n".into(),
                stderr: String::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                files: vec![OutputFile {
                    name: "result.json".into(),
                    size: result.len() as u64,
                    content_base64: Some(STANDARD.encode(result)),
                }],
                duration_ms: 30,
                isolation: "container".into(),
                network: vec![bragnan_sandbox::NetworkUse {
                    host: "jobs.example".into(),
                    port: 443,
                    refused: None,
                    sent: 10,
                    received: 900,
                }],
            })
        })
    }
}

fn job_watch() -> (Definition, Draft) {
    let d = Definition {
        name: "Job offers".into(),
        description: None,
        goal: None,
        workspace_id: None,
        trigger: Trigger::Manual,
        schedule_kind: None,
        schedule: None,
        timezone: None,
        starts_at: None,
        ends_at: None,
        run_at: None,
        event_kind: None,
        event_filter: None,
        action: Action::Script,
        action_config: json!({}),
        concurrency: Concurrency::Skip,
        catch_up: CatchUp::Latest,
        max_attempts: None,
        monthly_budget_micros: None,
    };
    let draft = Draft {
        language: "python".into(),
        code: "print('1 new offer')".into(),
        tests: None,
        sites: vec!["jobs.example".into()],
        summary: "Looks for new Rust offers in Lyon and wakes you to apply.".into(),
        wake_prompt: Some("Apply to the offer the program found, with my usual cover letter.".into()),
        max_wakes_per_day: Some(5),
        permissions: vec![Permission {
            tool: "browser_act".into(),
            per_day: 2,
            label: "Job applications".into(),
        }],
        uses: vec![],
        place: Default::default(),
        minutes: None,
    };
    (d, draft)
}

const ACT: ToolDef = ToolDef {
    name: "browser_act",
    description: "",
    title: "Act on the page",
    parameters: Value::Null,
    effect: Effect::External,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(1),
    internal: false,
    core: false,
};

async fn on_page(db: &Db, scope: Scope, run_id: Uuid, host: &str) {
    sqlx::query(
        "INSERT INTO browser_sessions (run_id, tenant_id, user_id, session_id, current_host, opened_hosts)
         VALUES ($1, $2, $3, 'ab12', $4, ARRAY[$4])
         ON CONFLICT (run_id) DO UPDATE SET current_host = $4",
    )
    .bind(run_id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(host)
    .execute(db.system())
    .await
    .unwrap();
}

#[tokio::test]
async fn a_wake_runs_the_assistant_and_its_permission_has_limits() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let now = OffsetDateTime::now_utc();
    let (d, draft) = job_watch();
    let mut tx = db.scoped(me).await.unwrap();
    let (a, v) = scripts::create(&mut tx, &d, &draft, now, false).await.unwrap();
    scripts::approve(&mut tx, me, a.id, v.id, now).await.unwrap();
    automations::run_now(&mut tx, a.id, "manual", now).await.unwrap();
    tx.commit().await.unwrap();

    // The program wakes the assistant; the offline model answers and the run is recorded.
    let starter = Waking(db.clone());
    let stats = engine::execute(&db, &starter, now).await.unwrap();
    assert_eq!(stats.started, 1);
    let mut tx = db.scoped(me).await.unwrap();
    let ar = automations::runs(&mut tx, a.id, 5).await.unwrap().remove(0);
    tx.commit().await.unwrap();
    let woken = ar.run_id.expect("an agent run");
    run(&db, me, woken).await;
    assert_eq!(run_status(&db, woken).await, "succeeded");
    let reply: String = sqlx::query_scalar(
        "SELECT content FROM messages WHERE run_id = $1 AND role = 'agent' ORDER BY created_at DESC LIMIT 1",
    )
    .bind(woken)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert!(
        reply.contains("Apply to the offer"),
        "the offline model echoes: {reply}"
    );
    engine::reconcile(db.system(), OffsetDateTime::now_utc())
        .await
        .unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let ar = automations::runs(&mut tx, a.id, 5).await.unwrap().remove(0);
    assert_eq!(ar.status, automations::RunStatus::Succeeded);
    // What the program read on the web counts as outside content in the run it woke (ADR-0039).
    assert!(policy::read_outside_content(&mut tx, woken, &[]).await.unwrap());

    // The permission covers acting on the program's sites, twice a day, never a payment.
    on_page(&db, me, woken, "www.jobs.example").await;
    let click = json!({ "action": "click", "role": "button", "name": "Apply" });
    for _ in 0..2 {
        let c = script_grants::covers(&mut tx, woken, &ACT, &click).await.unwrap();
        script_grants::record(&mut tx, &c.expect("covered"), woken)
            .await
            .unwrap();
    }
    assert_eq!(
        script_grants::covers(&mut tx, woken, &ACT, &click).await.unwrap(),
        None,
        "day's limit"
    );
    tx.rollback().await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let pay = json!({ "action": "pay", "amount": "549.00" });
    assert_eq!(
        script_grants::covers(&mut tx, woken, &ACT, &pay).await.unwrap(),
        None
    );
    let critical = ToolDef {
        risk: Risk::Critical,
        ..ACT
    };
    assert_eq!(
        script_grants::covers(&mut tx, woken, &critical, &click)
            .await
            .unwrap(),
        None
    );
    assert!(
        script_grants::covers(&mut tx, woken, &ACT, &click)
            .await
            .unwrap()
            .is_some()
    );
    tx.commit().await.unwrap();
    on_page(&db, me, woken, "evil.example").await;
    let mut tx = db.scoped(me).await.unwrap();
    assert_eq!(
        script_grants::covers(&mut tx, woken, &ACT, &click).await.unwrap(),
        None,
        "another site"
    );
    // A run the person started, or a run another account starts, has no such permission.
    tx.commit().await.unwrap();
    let mine = common::run_job(&db, me, "hello").await;
    on_page(&db, me, mine.run_id, "jobs.example").await;
    let mut tx = db.scoped(me).await.unwrap();
    assert_eq!(
        script_grants::covers(&mut tx, mine.run_id, &ACT, &click)
            .await
            .unwrap(),
        None
    );
    tx.commit().await.unwrap();
    let other = common::seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    let mut tx = db.scoped(other).await.unwrap();
    assert_eq!(
        script_grants::covers(&mut tx, woken, &ACT, &click).await.unwrap(),
        None
    );
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn a_request_of_an_automation_puts_its_work_off_and_no_other_does() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let now = OffsetDateTime::now_utc();
    let at = (now + time::Duration::hours(7))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let call = format!(r#"[[tool:finish_later {{"at":"{at}","note":"Send letter.md to jobs.example"}}]]"#);
    let (d, mut draft) = job_watch();
    draft.wake_prompt = Some(format!("Apply, but never at night {call}"));
    let mut tx = db.scoped(me).await.unwrap();
    let (a, v) = scripts::create(&mut tx, &d, &draft, now, false).await.unwrap();
    scripts::approve(&mut tx, me, a.id, v.id, now).await.unwrap();
    automations::run_now(&mut tx, a.id, "manual", now).await.unwrap();
    tx.commit().await.unwrap();
    engine::execute(&db, &Waking(db.clone()), now).await.unwrap();
    let runs_of = async || {
        let mut tx = db.scoped(me).await.unwrap();
        automations::runs(&mut tx, a.id, 5).await.unwrap()
    };
    let woken = runs_of().await.remove(0).run_id.expect("an agent run");
    run(&db, me, woken).await;
    assert_eq!(run_status(&db, woken).await, "succeeded");

    // The same automation, later, with the note: no approval, no other automation.
    let later = runs_of().await.remove(0);
    assert_eq!(
        (later.trigger.as_str(), later.status, later.note.as_deref()),
        (
            "later",
            automations::RunStatus::Queued,
            Some("Send letter.md to jobs.example")
        )
    );
    let count = async |table: &str| -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(db.system())
            .await
            .unwrap()
    };
    assert_eq!((count("automations").await, count("approvals").await), (1, 0));

    // The person who asks is there: nothing is put off for them.
    let mine = common::run_job(&db, me, &format!("Do it later {call}")).await;
    run(&db, me, mine.run_id).await;
    let failed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM run_steps WHERE run_id = $1 AND tool = 'finish_later' AND status = 'failed'",
    )
    .bind(mine.run_id)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(failed, 1);
    assert_eq!(count("automation_runs").await, 2);
}
