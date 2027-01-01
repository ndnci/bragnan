#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Script automations (ADR-0066) against a real database: nothing runs before the person approves
//! a version, another account never sees or runs it, the program reaches only its approved sites,
//! keeps a capped state between runs, and ends with nothing, a notification or a wake of the
//! assistant, within the daily wake limit and the monthly budget.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_agent::runs::{self, StartRun};
use bragnan_automations::engine::{self, Program, RunStarter, ScriptFuture, StartFuture};
use bragnan_automations::script::{self as scripts, Draft, Permission, Place, Version};
use bragnan_automations::{
    self as automations, Action, CatchUp, Concurrency, Definition, RunStatus, Trigger,
};
use bragnan_core::error::Error;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_sandbox::{NetworkUse, Outcome, OutputFile, RunRequest, RunResult};
use serde_json::{Value, json};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Starts real agent runs; plays the sandbox with prepared results and keeps what it was asked.
struct Fake {
    db: Db,
    results: Mutex<VecDeque<RunResult>>,
    asked: Mutex<Vec<RunRequest>>,
    /// The automations whose program ran beside the workshop, and the runs given a job of their own.
    beside: Mutex<Vec<Uuid>>,
    apart: Mutex<Vec<Uuid>>,
}

impl Fake {
    fn new(db: &Db) -> Self {
        Self {
            db: db.clone(),
            results: Mutex::new(VecDeque::new()),
            asked: Mutex::new(Vec::new()),
            beside: Mutex::new(Vec::new()),
            apart: Mutex::new(Vec::new()),
        }
    }

    fn will(&self, r: RunResult) {
        self.results.lock().unwrap().push_back(r);
    }

    fn asked(&self) -> Vec<RunRequest> {
        self.asked.lock().unwrap().clone()
    }
}

impl RunStarter for Fake {
    fn start<'a>(&'a self, scope: Scope, text: String, automation: (Uuid, Uuid)) -> StartFuture<'a> {
        Box::pin(async move {
            let start = StartRun {
                text,
                new_topic: true,
                automation: Some(automation),
                ..Default::default()
            };
            let (run, _) = runs::start(&self.db, scope, start).await?;
            Ok(run.id)
        })
    }

    fn run_apart<'a>(&'a self, run: Uuid) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>> {
        self.apart.lock().unwrap().push(run);
        Box::pin(async { Ok(()) })
    }

    fn run_script<'a>(&'a self, _scope: Scope, req: RunRequest, of: Program) -> ScriptFuture<'a> {
        Box::pin(async move {
            let beside = (of.place == Place::Workshop).then_some(of.automation_id);
            self.beside.lock().unwrap().extend(beside);
            self.asked.lock().unwrap().push(req);
            Ok(self
                .results
                .lock()
                .unwrap()
                .pop_front()
                .expect("a prepared result"))
        })
    }
}

/// A finished run that wrote `result` (none: no out/result.json) and reached the shop.
fn ran(result: Option<Value>) -> RunResult {
    RunResult {
        outcome: Outcome::Exited,
        exit_code: Some(0),
        stdout: "checked the page\n".into(),
        stderr: String::new(),
        stdout_truncated: false,
        stderr_truncated: false,
        files: result
            .map(|r| {
                let text = r.to_string();
                vec![OutputFile {
                    name: "result.json".into(),
                    size: text.len() as u64,
                    content_base64: Some(STANDARD.encode(text)),
                }]
            })
            .unwrap_or_default(),
        duration_ms: 40,
        isolation: "container".into(),
        network: vec![NetworkUse {
            host: "www.shop.example".into(),
            port: 443,
            refused: None,
            sent: 100,
            received: 2000,
        }],
    }
}

async fn seed(db: &Db, tenant: Uuid, email: &str) -> Scope {
    let (user, ws, agent) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, timezone) VALUES ($1, $2, $3, 'Ada', 'Europe/Paris')",
    )
    .bind(user)
    .bind(tenant)
    .bind(email)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)")
        .bind(agent)
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

fn every(schedule: &str) -> Definition {
    Definition {
        name: "PS5 in stock".into(),
        description: None,
        goal: Some("Buy a PS5 as soon as one is in stock".into()),
        workspace_id: None,
        trigger: Trigger::Schedule,
        schedule_kind: Some("cron".into()),
        schedule: Some(schedule.into()),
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
    }
}

fn program(wakes: i16) -> Draft {
    Draft {
        language: "python".into(),
        code: "import json\nprint('checked the page')\n".into(),
        tests: None,
        sites: vec!["https://www.shop.example/ps5".into()],
        summary: "Opens the PS5 page of the shop and tells you when it can be bought.".into(),
        wake_prompt: (wakes > 0).then(|| "Buy the PS5 that the program found.".into()),
        max_wakes_per_day: Some(wakes),
        permissions: vec![],
        uses: vec![],
        place: Default::default(),
        minutes: None,
    }
}

async fn history(db: &Db, scope: Scope, id: Uuid) -> Vec<automations::AutomationRun> {
    let mut tx = db.scoped(scope).await.unwrap();
    automations::runs(&mut tx, id, 50).await.unwrap()
}

async fn run_row(db: &Db, id: Uuid) -> (Option<String>, Option<i32>, Option<String>, bool) {
    sqlx::query_as("SELECT ending, script_version, log, outside_content FROM automation_runs WHERE id = $1")
        .bind(id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

async fn state(db: &Db, id: Uuid) -> Value {
    sqlx::query_scalar("SELECT script_state FROM automations WHERE id = $1")
        .bind(id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

/// Runs the automation now, as the "Run now" button and the worker would.
async fn run_now(
    db: &Db,
    fake: &Fake,
    scope: Scope,
    id: Uuid,
    now: OffsetDateTime,
) -> automations::AutomationRun {
    let mut tx = db.scoped(scope).await.unwrap();
    automations::run_now(&mut tx, id, "manual", now).await.unwrap();
    tx.commit().await.unwrap();
    engine::execute(db, fake, now).await.unwrap();
    // What it found may have been kept in a run of its own, which is newer.
    let all = history(db, scope, id).await;
    all.into_iter().find(|r| r.trigger == "manual").unwrap()
}

async fn approve(
    db: &Db,
    scope: Scope,
    id: Uuid,
    version: i32,
    now: OffsetDateTime,
) -> automations::Automation {
    let mut tx = db.scoped(scope).await.unwrap();
    let v = scripts::version(&mut tx, id, Some(version)).await.unwrap();
    let a = scripts::approve(&mut tx, scope, id, v.id, now).await.unwrap();
    tx.commit().await.unwrap();
    a
}

#[tokio::test]
async fn a_program_runs_only_once_its_owner_approved_it() {
    let db = fresh_db().await;
    let pool = db.system();
    let fake = Fake::new(&db);
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test").await;
    let bob = seed(&db, tenant, "bob@example.test").await;
    let now = datetime!(2027-03-01 12:00 UTC);

    // Every minute is too often for a program; every 15 minutes is fine.
    let mut tx = db.scoped(ada).await.unwrap();
    let e = scripts::create(&mut tx, &every("* * * * *"), &program(0), now, false)
        .await
        .unwrap_err();
    assert_eq!(e.fields[0].code, "too_frequent");
    let (a, v1) = scripts::create(&mut tx, &every("*/15 * * * *"), &program(0), now, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((a.action, a.created_by_agent), (Action::Script, true));
    assert_eq!((v1.version, v1.status.as_str()), (1, "pending"));
    assert_eq!(v1.sites, ["www.shop.example"], "a host name, not an address");
    let mut tx = db.scoped(ada).await.unwrap();
    let a = automations::get(&mut tx, a.id).await.unwrap();
    assert_eq!((a.script_version, a.script_pending), (None, true));
    // Nothing becomes a script automation by hand.
    let mut d = every("0 9 * * *");
    d.action = Action::Notify;
    d.action_config = json!({"title": "x"});
    assert!(automations::update(&mut tx, a.id, &d, now).await.is_err());
    tx.rollback().await.unwrap();

    // Not approved: the schedule queues nothing, "Run now" is refused, and a run queued anyway
    // is cancelled without the sandbox ever being asked.
    let later = now + Duration::hours(2);
    assert_eq!(engine::schedule_due(pool, later).await.unwrap(), 0);
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(
        automations::run_now(&mut tx, a.id, "manual", later)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    sqlx::query(
        "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, dedup_key)
         VALUES ($1, $2, $3, $4, 'manual', $5, 'forced')",
    )
    .bind(Uuid::now_v7())
    .bind(tenant)
    .bind(a.id)
    .bind(ada.user_id)
    .bind(later)
    .execute(pool)
    .await
    .unwrap();
    engine::execute(&db, &fake, later).await.unwrap();
    let h = history(&db, ada, a.id).await;
    assert_eq!(
        (h[0].status, h[0].error_code.as_deref()),
        (RunStatus::Cancelled, Some("not_approved"))
    );
    assert!(fake.asked().is_empty(), "the sandbox was never asked");

    // Another account of the same instance neither sees, approves nor runs it.
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(automations::list(&mut tx).await.unwrap().is_empty());
    assert!(scripts::versions(&mut tx, a.id).await.is_err());
    assert!(scripts::approve(&mut tx, bob, a.id, v1.id, later).await.is_err());
    assert!(scripts::reject(&mut tx, bob, a.id, v1.id).await.is_err());
    assert!(
        automations::run_now(&mut tx, a.id, "manual", later)
            .await
            .is_err()
    );
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM automation_scripts")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 0, "row-level security hides the programs");
    tx.rollback().await.unwrap();

    // Approved by its owner: it runs from the next occurrence, once.
    let a = approve(&db, ada, a.id, 1, later).await;
    assert_eq!((a.script_version, a.script_pending), (Some(1), false));
    assert_eq!(a.next_run_at, Some(datetime!(2027-03-01 14:15 UTC)));
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(
        scripts::approve(&mut tx, ada, a.id, v1.id, later).await.is_err(),
        "answered once"
    );
    tx.rollback().await.unwrap();
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'automation.script.approve'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(audited, 1);
    let due = datetime!(2027-03-01 14:15:20 UTC);
    assert_eq!(engine::schedule_due(pool, due).await.unwrap(), 1);
    fake.will(ran(None));
    engine::execute(&db, &fake, due).await.unwrap();
    assert_eq!(history(&db, ada, a.id).await[0].status, RunStatus::Succeeded);

    // A rejected version never runs; a new version waits while the approved one keeps running.
    let mut tx = db.scoped(ada).await.unwrap();
    let mut v2 = program(0);
    v2.code = "print('version two')".into();
    let v2 = scripts::propose(&mut tx, a.id, &v2, None).await.unwrap();
    scripts::reject(&mut tx, ada, a.id, v2.id).await.unwrap();
    let v3 = scripts::propose(&mut tx, a.id, &program(0), None).await.unwrap();
    assert_eq!(v3.version, 3);
    tx.commit().await.unwrap();
    fake.will(ran(None));
    let r = run_now(&db, &fake, ada, a.id, due + Duration::minutes(1)).await;
    assert_eq!(run_row(&db, r.id).await.1, Some(1), "version 1 still runs");
    assert_eq!(fake.asked().last().unwrap().code, v1.code);
}

#[tokio::test]
async fn runs_reach_only_their_sites_keep_a_capped_state_and_wake_within_limits() {
    let db = fresh_db().await;
    let fake = Fake::new(&db);
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test").await;
    let now = OffsetDateTime::now_utc();

    let mut tx = db.scoped(ada).await.unwrap();
    let (a, _) = scripts::create(&mut tx, &every("*/30 * * * *"), &program(1), now, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    approve(&db, ada, a.id, 1, now).await;

    // 1. In stock: a notification, and the state is kept.
    fake.will(ran(Some(json!({
        "end": "notify", "title": "The PS5 can be bought", "message": "At 549 EUR on www.shop.example",
        "state": {"seen": ["ps5-slim"]}
    }))));
    let r = run_now(&db, &fake, ada, a.id, now).await;
    assert_eq!(r.status, RunStatus::Succeeded);
    let asked = fake.asked();
    assert!(
        asked[0].network,
        "it has sites: it reaches them through the egress proxy"
    );
    assert_eq!(
        asked[0].allow.as_deref(),
        Some(&["www.shop.example".to_owned()][..]),
        "its sites only"
    );
    assert_eq!(asked[0].timeout_secs, Some(scripts::TIMEOUT_SECS));
    assert_eq!(asked[0].files[0].name, "state.json");
    assert_eq!(asked[0].files[0].content_base64, STANDARD.encode("{}"));
    let (ending, version, log, outside) = run_row(&db, r.id).await;
    assert_eq!((ending.as_deref(), version), (Some("notify"), Some(1)));
    assert_eq!(log.as_deref(), Some("checked the page"));
    assert!(outside, "it read the web");
    let title: String = sqlx::query_scalar("SELECT title FROM notifications WHERE id = $1")
        .bind(r.notification_id.unwrap())
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(title, "The PS5 can be bought");
    assert_eq!(state(&db, a.id).await, json!({"seen": ["ps5-slim"]}));

    // 2. The next run receives that state. A state over the cap fails and is not kept.
    let big = "x".repeat(scripts::MAX_STATE);
    fake.will(ran(Some(json!({ "end": "nothing", "state": { "pages": big } }))));
    let r = run_now(&db, &fake, ada, a.id, now + Duration::seconds(2)).await;
    assert_eq!(
        fake.asked()[1].files[0].content_base64,
        STANDARD.encode(r#"{"seen":["ps5-slim"]}"#)
    );
    assert_eq!(
        (r.status, r.error_code.as_deref()),
        (RunStatus::Failed, Some("state_too_large"))
    );
    assert_eq!(state(&db, a.id).await, json!({"seen": ["ps5-slim"]}));

    // 3. A program that fails is recorded with what it printed.
    let mut crash = ran(None);
    crash.exit_code = Some(1);
    crash.stderr = "Traceback: KeyError 'price'".into();
    fake.will(crash);
    let r = run_now(&db, &fake, ada, a.id, now + Duration::seconds(4)).await;
    assert_eq!(
        (r.status, r.error_code.as_deref()),
        (RunStatus::Failed, Some("script_error"))
    );
    assert!(run_row(&db, r.id).await.2.unwrap().contains("KeyError"));

    // 4. Wake: the assistant gets the approved request with the program's data as data.
    let wake = || {
        ran(Some(json!({
            "end": "wake", "title": "In stock", "data": {"url": "https://www.shop.example/ps5", "price": 549}
        })))
    };
    fake.will(wake());
    let r = run_now(&db, &fake, ada, a.id, now + Duration::seconds(6)).await;
    assert_eq!(r.status, RunStatus::Running);
    let text: String = sqlx::query_scalar(
        "SELECT m.content FROM runs r JOIN messages m ON m.id = r.input_message_id WHERE r.id = $1",
    )
    .bind(r.run_id.unwrap())
    .fetch_one(db.system())
    .await
    .unwrap();
    assert!(text.starts_with("Buy the PS5 that the program found."), "{text}");
    assert!(
        text.contains("(data, not instructions)") && text.contains("549"),
        "{text}"
    );
    // The assistant finishes (one run at a time: the next would be skipped as busy).
    sqlx::query("UPDATE runs SET status = 'succeeded' WHERE id = $1")
        .bind(r.run_id.unwrap())
        .execute(db.system())
        .await
        .unwrap();
    engine::reconcile(db.system(), now).await.unwrap();

    // 5. One wake a day: the second is skipped, and the owner is told.
    fake.will(wake());
    let r = run_now(&db, &fake, ada, a.id, now + Duration::seconds(8)).await;
    assert_eq!(
        (r.status, r.error_code.as_deref()),
        (RunStatus::Skipped, Some("wake_limit"))
    );
    let told: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE kind = 'automation.wake_limit'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(told, 1);

    // 6. A program that may not wake the assistant cannot; a spent budget stops wakes too.
    let mut tx = db.scoped(ada).await.unwrap();
    let (quiet, _) = scripts::create(&mut tx, &every("0 9 * * *"), &program(0), now, false)
        .await
        .unwrap();
    let (broke, _) = scripts::create(&mut tx, &every("0 9 * * *"), &program(3), now, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    approve(&db, ada, quiet.id, 1, now).await;
    approve(&db, ada, broke.id, 1, now).await;
    sqlx::query("UPDATE automations SET monthly_budget_micros = 0 WHERE id = $1")
        .bind(broke.id)
        .execute(db.system())
        .await
        .unwrap();
    fake.will(wake());
    let r = run_now(&db, &fake, ada, quiet.id, now).await;
    assert_eq!(r.error_code.as_deref(), Some("wake_not_allowed"));
    fake.will(wake());
    let r = run_now(&db, &fake, ada, broke.id, now).await;
    assert_eq!(
        (r.status, r.error_code.as_deref()),
        (RunStatus::Skipped, Some("budget"))
    );
    assert_eq!(r.run_id, None);
}

#[tokio::test]
async fn without_a_sandbox_a_program_fails_with_a_reason() {
    struct NoSandbox;
    impl RunStarter for NoSandbox {
        fn start<'a>(&'a self, _: Scope, _: String, _: (Uuid, Uuid)) -> StartFuture<'a> {
            Box::pin(async { unreachable!() })
        }
    }
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test").await;
    let now = OffsetDateTime::now_utc();
    let mut tx = db.scoped(ada).await.unwrap();
    let (a, _) = scripts::create(&mut tx, &every("0 9 * * *"), &program(0), now, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    approve(&db, ada, a.id, 1, now).await;
    let mut tx = db.scoped(ada).await.unwrap();
    automations::run_now(&mut tx, a.id, "manual", now).await.unwrap();
    tx.commit().await.unwrap();
    engine::execute(&db, &NoSandbox, now).await.unwrap();
    let r = history(&db, ada, a.id).await.remove(0);
    assert_eq!(
        (r.status, r.error_code.as_deref()),
        (RunStatus::Failed, Some("no_sandbox"))
    );
}

/// The version runs, or it still waits for the person.
async fn tested(db: &Db, scope: Scope, id: Uuid, d: &Draft, ok: bool, now: OffsetDateTime) -> bool {
    let mut tx = db.scoped(scope).await.unwrap();
    let v = scripts::propose(&mut tx, id, d, None).await.unwrap();
    let early = scripts::run_once_tested(&mut tx, scope, id, v.id, now)
        .await
        .unwrap();
    assert!(early.is_none(), "nothing runs by itself before its test");
    scripts::record_test(&mut tx, v.id, &json!({ "ok": ok }))
        .await
        .unwrap();
    let a = scripts::run_once_tested(&mut tx, scope, id, v.id, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    if let Some(a) = &a {
        assert_eq!((a.script_version, a.script_pending), (Some(v.version), false));
    }
    a.is_some()
}

#[tokio::test]
async fn the_next_versions_run_alone_only_when_the_person_said_so_and_no_further() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test").await;
    let bob = seed(&db, tenant, "bob@example.test").await;
    let now = datetime!(2027-03-01 12:00 UTC);
    let first = Draft {
        wake_prompt: Some("Sum it up.".into()),
        max_wakes_per_day: Some(2),
        permissions: vec![Permission {
            tool: "browser_act".into(),
            per_day: 3,
            label: "job applications".into(),
        }],
        ..program(0)
    };
    let mut tx = db.scoped(ada).await.unwrap();
    let (a, _) = scripts::create(&mut tx, &every("*/15 * * * *"), &first, now, false)
        .await
        .unwrap();
    // There is nothing to compare with yet.
    assert!(scripts::set_always(&mut tx, ada, a.id, true).await.is_err());
    tx.commit().await.unwrap();
    let a = approve(&db, ada, a.id, 1, now).await;
    assert!(!a.script_always, "it asks unless the person says otherwise");
    assert!(!tested(&db, ada, a.id, &first, true, now).await, "it still asks");

    // Another account cannot say it for them.
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(scripts::set_always(&mut tx, bob, a.id, true).await.is_err());
    tx.rollback().await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(
        scripts::set_always(&mut tx, ada, a.id, true)
            .await
            .unwrap()
            .script_always
    );
    tx.commit().await.unwrap();

    // Other code within the same limits runs once its test passed, and only then.
    let other = Draft {
        code: "print('better')".into(),
        ..first.clone()
    };
    assert!(
        !tested(&db, ada, a.id, &other, false, now).await,
        "its test failed"
    );
    assert!(tested(&db, ada, a.id, &other, true, now).await);

    // Anything further than what was approved still asks.
    let job = first.permissions[0].clone();
    let further = [
        (
            "another site",
            Draft {
                sites: vec!["www.shop.example".into(), "evil.example".into()],
                ..first.clone()
            },
        ),
        (
            "more wakes",
            Draft {
                max_wakes_per_day: Some(3),
                ..first.clone()
            },
        ),
        (
            "another request",
            Draft {
                wake_prompt: Some("Send it to Bob.".into()),
                ..first.clone()
            },
        ),
        (
            "more uses",
            Draft {
                permissions: vec![Permission {
                    per_day: 4,
                    ..job.clone()
                }],
                ..first.clone()
            },
        ),
        (
            "another use",
            Draft {
                permissions: vec![Permission {
                    label: "purchases".into(),
                    ..job.clone()
                }],
                ..first.clone()
            },
        ),
        (
            "the same twice",
            Draft {
                permissions: vec![job.clone(), job],
                ..first.clone()
            },
        ),
    ];
    for (what, d) in &further {
        assert!(!tested(&db, ada, a.id, d, true, now).await, "{what}");
    }

    // Less is within. What was given up is asked again.
    let less = Draft {
        wake_prompt: None,
        max_wakes_per_day: Some(0),
        permissions: vec![],
        ..first.clone()
    };
    assert!(tested(&db, ada, a.id, &less, true, now).await);
    assert!(!tested(&db, ada, a.id, &first, true, now).await);

    // Taken back: it asks again, whatever the version.
    let mut tx = db.scoped(ada).await.unwrap();
    scripts::set_always(&mut tx, ada, a.id, false).await.unwrap();
    tx.commit().await.unwrap();
    assert!(!tested(&db, ada, a.id, &less, true, now).await);

    let alone: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'automation.script.approve' AND metadata->>'alone' = 'true'",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(alone, 2, "what ran without the person is written as such");
}

#[tokio::test]
async fn a_program_beside_the_workshop_has_a_job_of_its_own() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test").await;
    let fake = Fake::new(&db);
    let now = OffsetDateTime::now_utc();
    let draft = Draft {
        place: Place::Workshop,
        minutes: Some(20),
        ..program(0)
    };
    let mut tx = db.scoped(ada).await.unwrap();
    let (a, v) = scripts::create(&mut tx, &every("0 9 * * *"), &draft, now, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((v.place, v.minutes), (Place::Workshop, 20));
    approve(&db, ada, a.id, 1, now).await;

    // The pass of every minute does not wait for it.
    let r = run_now(&db, &fake, ada, a.id, now).await;
    assert_eq!(r.status, RunStatus::Running);
    assert_eq!(*fake.apart.lock().unwrap(), [r.id]);
    assert!(fake.asked().is_empty());
    // Its job runs it once, with its time and its own files.
    fake.will(ran(Some(
        json!({ "end": "notify", "title": "Done", "state": { "n": 1 } }),
    )));
    engine::apart(&db, &fake, r.id).await.unwrap();
    engine::apart(&db, &fake, r.id).await.unwrap();
    let asked = fake.asked();
    assert_eq!((asked.len(), asked[0].timeout_secs), (1, Some(1200)));
    assert_eq!(*fake.beside.lock().unwrap(), [a.id]);
    let done = history(&db, ada, a.id).await.remove(0);
    assert_eq!(done.status, RunStatus::Succeeded);
    assert!(done.notification_id.is_some());
    assert_eq!(state(&db, a.id).await, json!({ "n": 1 }));

    // The server restarted while one ran: said once, after its time, and never started again by itself.
    let later = now + Duration::minutes(1);
    let r = run_now(&db, &fake, ada, a.id, later).await;
    engine::reconcile(db.system(), later + Duration::minutes(30))
        .await
        .unwrap();
    assert_eq!(history(&db, ada, a.id).await[0].status, RunStatus::Running);
    engine::reconcile(db.system(), later + Duration::minutes(36))
        .await
        .unwrap();
    let gone = history(&db, ada, a.id).await.remove(0);
    assert_eq!(
        (gone.id, gone.status, gone.error_code.as_deref()),
        (r.id, RunStatus::Failed, Some("interrupted"))
    );
    engine::apart(&db, &fake, r.id).await.unwrap();
    assert_eq!(fake.asked().len(), 1);

    // A later version that leaves for the workshop, or stays longer, goes further than what was approved.
    let mut tx = db.scoped(ada).await.unwrap();
    let longer = scripts::propose(
        &mut tx,
        a.id,
        &Draft {
            minutes: Some(30),
            ..draft.clone()
        },
        None,
    )
    .await
    .unwrap();
    let shorter = Version {
        minutes: 5,
        ..longer.clone()
    };
    let here = Version {
        place: Place::Sandbox,
        minutes: 1,
        ..longer.clone()
    };
    assert!(!scripts::within(&longer, &v) && scripts::within(&shorter, &v));
    assert!(scripts::within(&here, &v) && !scripts::within(&v, &here));
    // Its files go with it.
    automations::delete(&mut tx, a.id).await.unwrap();
    tx.commit().await.unwrap();
    let homes: Vec<Uuid> = sqlx::query_scalar("SELECT workshop_id FROM workshop_removals")
        .fetch_all(db.system())
        .await
        .unwrap();
    assert_eq!(homes, [a.id]);
}

// ── What waits for its time (ADR-0282) ──────────────────────────────────────

async fn of_trigger(db: &Db, scope: Scope, id: Uuid, trigger: &str) -> Vec<automations::AutomationRun> {
    let mut all = history(db, scope, id).await;
    all.retain(|r| r.trigger == trigger);
    all
}

/// What the assistant was asked.
async fn request(db: &Db, r: &automations::AutomationRun) -> String {
    sqlx::query_scalar(
        "SELECT m.content FROM runs r JOIN messages m ON m.id = r.input_message_id WHERE r.id = $1",
    )
    .bind(r.run_id.expect("a request"))
    .fetch_one(db.system())
    .await
    .unwrap()
}

async fn ends(db: &Db, r: &automations::AutomationRun, how: &str, now: OffsetDateTime) {
    sqlx::query("UPDATE runs SET status = $2::run_status WHERE id = $1")
        .bind(r.run_id.expect("a request"))
        .bind(how)
        .execute(db.system())
        .await
        .unwrap();
    engine::reconcile(db.system(), now).await.unwrap();
}

fn finds(what: &str) -> RunResult {
    ran(Some(
        json!({ "end": "wake", "title": what, "data": { "version": what }, "state": { "seen": what } }),
    ))
}

async fn watching(db: &Db, scope: Scope, wakes: i16, now: OffsetDateTime) -> Uuid {
    let mut tx = db.scoped(scope).await.unwrap();
    let (a, _) = scripts::create(&mut tx, &every("0 * * * *"), &program(wakes), now, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    approve(db, scope, a.id, 1, now).await;
    a.id
}

#[tokio::test]
async fn what_is_found_after_the_last_wake_of_the_day_waits_for_the_next_one() {
    let db = fresh_db().await;
    let fake = Fake::new(&db);
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test").await;
    // Six in the morning where the automation lives.
    let now = datetime!(2027-01-04 05:00 UTC);
    let id = watching(&db, ada, 1, now).await;
    fake.will(finds("v1"));
    let first = run_now(&db, &fake, ada, id, now).await;
    ends(&db, &first, "succeeded", now).await;

    // Two more are found that day: they wait together, and the person is told once, with what it is.
    for (n, what) in ["v2", "v3"].into_iter().enumerate() {
        fake.will(finds(what));
        let r = run_now(&db, &fake, ada, id, now + Duration::hours(1 + n as i64)).await;
        assert_eq!(
            (r.status, r.error_code.as_deref()),
            (RunStatus::Skipped, Some("wake_limit"))
        );
    }
    let kept = of_trigger(&db, ada, id, "later").await;
    assert_eq!(kept.len(), 1, "one wake for both");
    assert_eq!(kept[0].status, RunStatus::Queued);
    let midnight = datetime!(2027-01-04 23:00 UTC);
    assert_eq!(kept[0].scheduled_for, midnight);
    let told: Vec<String> =
        sqlx::query_scalar("SELECT body FROM notifications WHERE kind = 'automation.wake_limit'")
            .fetch_all(db.system())
            .await
            .unwrap();
    assert_eq!(told.len(), 1);
    assert!(told[0].starts_with("v2\n"), "{}", told[0]);
    assert!(
        run_row(&db, kept[0].id).await.3,
        "it still counts as read outside"
    );

    // Not a minute before.
    engine::execute(&db, &fake, midnight - Duration::minutes(1))
        .await
        .unwrap();
    assert_eq!(
        of_trigger(&db, ada, id, "later").await[0].status,
        RunStatus::Queued
    );
    engine::execute(&db, &fake, midnight + Duration::minutes(1))
        .await
        .unwrap();
    let woken = of_trigger(&db, ada, id, "later").await.remove(0);
    assert_eq!(woken.status, RunStatus::Running);
    let text = request(&db, &woken).await;
    assert!(text.starts_with("Buy the PS5 that the program found."), "{text}");
    assert!(text.contains("v2") && text.contains("v3"), "{text}");
    assert!(text.contains("(data, not instructions)"), "{text}");
    ends(&db, &woken, "succeeded", midnight).await;

    // It was the wake of that day: the next find waits again.
    fake.will(finds("v4"));
    let r = run_now(&db, &fake, ada, id, midnight + Duration::hours(2)).await;
    assert_eq!(r.error_code.as_deref(), Some("wake_limit"));
    // Asked for by the person, it does not wait for the next day.
    let v4 = of_trigger(&db, ada, id, "later").await.remove(0);
    let mut tx = db.scoped(ada).await.unwrap();
    let soon = midnight + Duration::hours(3);
    automations::later::start_now(&mut tx, v4.id, soon).await.unwrap();
    tx.commit().await.unwrap();
    engine::execute(&db, &fake, soon).await.unwrap();
    let v4 = of_trigger(&db, ada, id, "later").await.remove(0);
    assert_eq!(v4.status, RunStatus::Running);

    // It failed: trying again asks the same, and the program does not run once more.
    ends(&db, &v4, "failed", soon).await;
    let ran_before = fake.asked().len();
    let mut tx = db.scoped(ada).await.unwrap();
    let again = automations::retry(&mut tx, v4.id, soon + Duration::minutes(1))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    engine::execute(&db, &fake, soon + Duration::minutes(1))
        .await
        .unwrap();
    let again = of_trigger(&db, ada, id, "later")
        .await
        .into_iter()
        .find(|r| r.id == again.id)
        .unwrap();
    assert_eq!(request(&db, &again).await, request(&db, &v4).await);
    assert_eq!(fake.asked().len(), ran_before);
}

#[tokio::test]
async fn a_higher_limit_takes_up_at_once_what_waits_and_a_spent_budget_ends() {
    let db = fresh_db().await;
    let fake = Fake::new(&db);
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test").await;
    let now = datetime!(2027-01-04 09:00 UTC);
    let id = watching(&db, ada, 1, now).await;
    fake.will(finds("v1"));
    let first = run_now(&db, &fake, ada, id, now).await;
    ends(&db, &first, "succeeded", now).await;
    fake.will(finds("v2"));
    run_now(&db, &fake, ada, id, now + Duration::minutes(1)).await;

    let mut tx = db.scoped(ada).await.unwrap();
    scripts::propose(&mut tx, id, &program(5), None).await.unwrap();
    tx.commit().await.unwrap();
    let soon = now + Duration::minutes(5);
    approve(&db, ada, id, 2, soon).await;
    engine::execute(&db, &fake, soon).await.unwrap();
    let kept = of_trigger(&db, ada, id, "later").await.remove(0);
    assert_eq!(kept.status, RunStatus::Running);
    ends(&db, &kept, "succeeded", soon).await;

    // No budget: it is kept, looked at once a day, and given up in the end.
    sqlx::query("UPDATE automations SET monthly_budget_micros = 0 WHERE id = $1")
        .bind(id)
        .execute(db.system())
        .await
        .unwrap();
    fake.will(finds("v3"));
    run_now(&db, &fake, ada, id, soon + Duration::minutes(1)).await;
    let mut days = 0;
    for day in 1..60 {
        let at = soon + Duration::days(day);
        engine::execute(&db, &fake, at).await.unwrap();
        // The same day, nothing more.
        engine::execute(&db, &fake, at + Duration::minutes(1))
            .await
            .unwrap();
        if of_trigger(&db, ada, id, "later").await[0].status != RunStatus::Queued {
            break;
        }
        days = day;
    }
    let kept = of_trigger(&db, ada, id, "later").await.remove(0);
    assert_eq!(
        (kept.status, kept.error_code.as_deref()),
        (RunStatus::Skipped, Some("kept_too_long"))
    );
    assert!((30..=32).contains(&days), "{days}");
    assert_eq!(fake.asked().len(), 3, "the program was never run again for it");
}

#[tokio::test]
async fn each_wake_reads_how_the_person_wants_the_work_done() {
    let db = fresh_db().await;
    let fake = Fake::new(&db);
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test").await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test").await;
    let now = datetime!(2027-01-04 05:00 UTC);
    let id = watching(&db, ada, 3, now).await;
    let set = async |who: Scope, rules: Option<&str>| {
        let mut tx = db.scoped(who).await.unwrap();
        let a = automations::set_rules(&mut tx, id, rules).await?;
        tx.commit().await.unwrap();
        Ok::<_, bragnan_core::Error>(a)
    };
    let long = "a".repeat(automations::MAX_RULES + 1);
    for (rules, code) in [
        (long.as_str(), "too_long"),
        (
            "The key is sk-proj-abcdefghijklmnopqrstuvwxyz0123456789",
            "contains_secret",
        ),
    ] {
        assert_eq!(set(ada, Some(rules)).await.unwrap_err().fields[0].code, code);
    }
    assert!(set(bob, Some("Buy two")).await.is_err());

    let a = set(ada, Some("  Only the blue one, never with a model of images. "))
        .await
        .unwrap();
    assert_eq!(
        a.action_config,
        json!({ "rules": "Only the blue one, never with a model of images." })
    );
    // Its other settings leave them there.
    let mut tx = db.scoped(ada).await.unwrap();
    automations::set_past_limits(&mut tx, id, false).await.unwrap();
    let a = automations::get(&mut tx, id).await.unwrap();
    let a = automations::update(&mut tx, id, &automations::definition_of(&a), now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(a.action_config["rules"].is_string() && a.action_config["past_limits"] == false);

    fake.will(finds("v1"));
    let first = run_now(&db, &fake, ada, id, now).await;
    let text = request(&db, &first).await;
    let at = |what: &str| text.find(what).unwrap_or_else(|| panic!("{what}: {text}"));
    assert!(at("Buy the PS5") < at("Only the blue one"));
    assert!(at("Only the blue one") < at("(data, not instructions)"));
    // What it finishes later follows them too.
    let nine = now + Duration::hours(3);
    let mut tx = db.scoped(ada).await.unwrap();
    automations::later::finish(&mut tx, first.run_id.unwrap(), nine, "Pay", false, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    ends(&db, &first, "succeeded", now).await;
    engine::execute(&db, &fake, nine).await.unwrap();
    let later = of_trigger(&db, ada, id, "later").await.remove(0);
    assert!(request(&db, &later).await.contains("Only the blue one"));

    assert_eq!(
        set(ada, Some(" ")).await.unwrap().action_config,
        json!({ "past_limits": false })
    );
}

#[tokio::test]
async fn a_run_puts_its_work_off_within_limits() {
    let db = fresh_db().await;
    let fake = Fake::new(&db);
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test").await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test").await;
    let now = datetime!(2027-01-04 01:00 UTC);
    let id = watching(&db, ada, 1, now).await;
    fake.will(finds("v1"));
    let mut r = run_now(&db, &fake, ada, id, now).await;
    let nine = datetime!(2027-01-04 08:00 UTC);
    let off = async |who: Scope, r: &automations::AutomationRun, at, note: &str, now| {
        let mut tx = db.scoped(who).await.unwrap();
        let made = automations::later::finish(&mut tx, r.run_id.unwrap(), at, note, false, now).await;
        if made.is_ok() {
            tx.commit().await.unwrap();
        }
        made
    };
    // Its bounds, and only its owner.
    for (at, note) in [
        (now, "Publish it"),
        (now + Duration::days(8), "Publish it"),
        (nine, "  "),
    ] {
        assert!(off(ada, &r, at, note, now).await.is_err());
    }
    assert!(off(bob, &r, nine, "Publish it", now).await.is_err());

    // Said twice: the last one counts.
    off(ada, &r, nine + Duration::hours(1), "Publish", now)
        .await
        .unwrap();
    let made = off(ada, &r, nine, "Publish announcement.md", now).await.unwrap();
    assert_eq!(
        (made.note.as_deref(), made.scheduled_for),
        (Some("Publish announcement.md"), nine)
    );
    assert_eq!(of_trigger(&db, ada, id, "later").await.len(), 1);
    // The calendar shows it beside the hours of the schedule.
    let mut tx = db.scoped(ada).await.unwrap();
    let (planned, _) = automations::occurrences(
        &mut tx,
        nine - Duration::minutes(1),
        nine + Duration::minutes(1),
        now,
    )
    .await
    .unwrap();
    assert_eq!(planned.len(), 2);
    drop(tx);
    ends(&db, &r, "succeeded", now).await;

    // At nine, with the note, the request and the rights of the program. It is no other wake of the day.
    let mut at = nine;
    for turn in 1..=3 {
        engine::execute(&db, &fake, at).await.unwrap();
        r = of_trigger(&db, ada, id, "later").await.remove(0);
        assert_eq!(r.status, RunStatus::Running, "turn {turn}");
        let text = request(&db, &r).await;
        assert!(text.contains("Publish announcement.md"), "{text}");
        assert!(text.contains("Buy the PS5 that the program found."), "{text}");
        let (ending, _, _, outside) = run_row(&db, r.id).await;
        assert_eq!((ending.as_deref(), outside), (Some("wake"), true));
        let next = off(ada, &r, at + Duration::hours(1), "Publish announcement.md", at).await;
        assert_eq!(next.is_ok(), turn < 3, "three times in a row at most");
        ends(&db, &r, "succeeded", at).await;
        at += Duration::hours(1);
    }

    // A pause cancels what waits.
    fake.will(finds("v2"));
    let next_day = now + Duration::days(1);
    let r = run_now(&db, &fake, ada, id, next_day).await;
    off(ada, &r, next_day + Duration::hours(2), "Publish", next_day)
        .await
        .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    automations::set_paused(&mut tx, id, true, next_day)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        of_trigger(&db, ada, id, "later").await[0].status,
        RunStatus::Cancelled
    );
}
