#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Automations looked after (ADR-0194), against a real database: one that speaks only when something is new, one that starts
//! on words, a change that is proposed and answered, and a program that is repaired. A model reads once, and nothing
//! changes before the person says so.

mod common;

use bragnan_agent::automation_care::{self, Looked};
use bragnan_agent::learning::Learner;
use bragnan_agent::memory::Embedders;
use bragnan_agent::reliability::Reliability;
use bragnan_agent::runs::{self, Outcome, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx, automation_changes};
use bragnan_automations::care;
use bragnan_automations::engine::{self, Program, RunStarter, ScriptFuture, StartFuture};
use bragnan_automations::script::{self as scripts, Draft};
use bragnan_automations::{self as automations, Automation, Definition, Status};
use bragnan_core::config::{Learning, Mode};
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_sandbox::RunRequest;
use common::{env, seed};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn learner() -> Learner {
    Learner {
        envelope: env(),
        mode: Mode::Test,
        embedders: Embedders::new(env(), Mode::Test, std::env::temp_dir().join("bragnan-none")),
        reliability: Reliability::NONE,
        learning: Learning::Off.into(),
    }
}

/// Starts real requests; there is no sandbox here.
struct Starts(Db);

impl RunStarter for Starts {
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

    fn run_script<'a>(&'a self, _scope: Scope, _req: RunRequest, _of: Program) -> ScriptFuture<'a> {
        Box::pin(async move { unreachable!("no program runs in these tests") })
    }
}

async fn ada(db: &Db) -> Scope {
    seed(db, Uuid::now_v7(), "ada@example.test", false).await
}

async fn create(db: &Db, me: Scope, d: Value) -> Automation {
    let d: Definition = serde_json::from_value(d).unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let a = automations::create(&mut tx, &d, true, now()).await.unwrap();
    tx.commit().await.unwrap();
    a
}

fn asks(prompt: &str, only_new: bool) -> Value {
    json!({
        "name": "Price of the bike", "trigger": "schedule", "schedule_kind": "cron", "schedule": "0 * * * *",
        "action": "agent_run", "action_config": { "prompt": prompt, "only_new": only_new }
    })
}

async fn get(db: &Db, me: Scope, id: Uuid) -> Automation {
    let mut tx = db.scoped(me).await.unwrap();
    automations::get(&mut tx, id).await.unwrap()
}

async fn told(db: &Db, me: Scope) -> Vec<(String, String)> {
    let mut tx = db.scoped(me).await.unwrap();
    sqlx::query_as("SELECT kind, coalesce(body, '') FROM notifications ORDER BY created_at, id")
        .fetch_all(&mut *tx)
        .await
        .unwrap()
}

/// It runs once, and the assistant answers this. What it was asked.
async fn answers(db: &Db, me: Scope, id: Uuid, answer: &str) -> String {
    let mut tx = db.scoped(me).await.unwrap();
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM automation_runs")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    // A second press within the same second is the same run.
    let at = now() + Duration::seconds(before);
    automations::run_now(&mut tx, id, "manual", at).await.unwrap();
    tx.commit().await.unwrap();
    engine::execute(db, &Starts(db.clone()), at).await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let run = automations::runs(&mut tx, id, 1).await.unwrap()[0]
        .run_id
        .unwrap();
    let asked: String = sqlx::query_scalar(
        "SELECT m.content FROM runs r JOIN messages m ON m.id = r.input_message_id WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let run = runs::get(&mut tx, run).await.unwrap();
    drop(tx);
    runs::add_agent_message(db, me, &run, answer).await.unwrap();
    runs::finish(db, me, run.id, Outcome::Succeeded).await.unwrap();
    engine::reconcile(db.system(), now()).await.unwrap();
    asked
}

/// Runs that ended before, without the assistant.
async fn ended(db: &Db, me: Scope, a: Uuid, n: i32, status: &str, code: Option<&str>, log: Option<&str>) {
    for i in 0..n {
        sqlx::query(
            "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, dedup_key, status,
                finished_at, error_code, log)
             VALUES (gen_random_uuid(), $1, $2, $3, 'schedule', now(), gen_random_uuid()::text, $4::automation_run_status,
                now() + $5 * interval '1 second', $6, $7)",
        )
        .bind(me.tenant_id)
        .bind(a)
        .bind(me.user_id)
        .bind(status)
        .bind(i + 1)
        .bind(code)
        .bind(log)
        .execute(db.system())
        .await
        .unwrap();
    }
}

async fn look(db: &Db, me: Scope, id: Uuid) -> Looked {
    automation_care::look(db, &learner(), me, id, now(), &CancellationToken::new())
        .await
        .unwrap()
}

async fn due(db: &Db, after: Duration) -> Vec<Uuid> {
    let due = care::due(db.system(), now() + after, 20).await.unwrap();
    due.into_iter().map(|(_, id)| id).collect()
}

async fn decide(
    db: &Db,
    me: Scope,
    a: &Automation,
    accept: bool,
) -> Result<Automation, bragnan_core::error::Error> {
    let mut tx = db.scoped(me).await.unwrap();
    let p = a.proposal.as_ref().unwrap().id;
    let done = care::decide(&mut tx, a.id, p, accept, now()).await?;
    tx.commit().await.unwrap();
    Ok(done)
}

#[tokio::test]
async fn it_speaks_only_when_something_is_new() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let a = create(&db, me, asks("What does the bike cost?", true)).await;

    let asked = answers(&db, me, a.id, "The bike costs 429 €.").await;
    assert!(asked.contains("This is the first time"), "{asked}");
    assert_eq!(
        told(&db, me).await,
        [("automation.result".to_owned(), "The bike costs 429 €.".to_owned())]
    );

    // The same as before: the history keeps it, and nobody is told.
    let asked = answers(&db, me, a.id, "Still 429 €.\n[nothing new]").await;
    assert!(
        asked.contains("<<<told\nThe bike costs 429 €.\ntold>>>"),
        "{asked}"
    );
    assert_eq!(told(&db, me).await.len(), 1);
    let mut tx = db.scoped(me).await.unwrap();
    let last = automations::runs(&mut tx, a.id, 1).await.unwrap().remove(0);
    assert_eq!(last.ending.as_deref(), Some("nothing"));
    let kept = care::answers(&mut tx, a.id, 1).await.unwrap().remove(0);
    assert_eq!((kept.1.as_str(), kept.2), ("Still 429 €.", true));
    drop(tx);

    // It is compared with what they were told, not with what they never saw. Without a word, it is said for it.
    let asked = answers(&db, me, a.id, "[nothing new]").await;
    assert!(asked.contains("The bike costs 429 €.\ntold>>>"), "{asked}");
    let mut tx = db.scoped(me).await.unwrap();
    assert_eq!(
        care::answers(&mut tx, a.id, 1).await.unwrap()[0].1,
        "Nothing new."
    );
    drop(tx);
    answers(&db, me, a.id, "It costs 399 € now.").await;
    assert_eq!(told(&db, me).await.len(), 2);

    // One that tells everything: the mark is a word like another.
    let b = create(&db, me, asks("What does the bike cost?", false)).await;
    let asked = answers(&db, me, b.id, "429 €\n[nothing new]").await;
    assert!(
        asked.starts_with("What does the bike cost?\n\n— Automation") && !asked.contains("nothing new"),
        "{asked}"
    );
    assert_eq!(told(&db, me).await.len(), 3);
}

#[tokio::test]
async fn words_of_the_person_start_it_once_a_day() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let bob = seed(&db, me.tenant_id, "bob@example.test", false).await;
    let rule = |once: bool| {
        json!({
            "name": "Photos", "trigger": "event", "event_kind": "words.said",
            "event_filter": { "words": ["Visa", "  identity   card "], "once_a_day": once },
            "action": "notify", "action_config": { "title": "Think of the photos" }
        })
    };
    let a = create(&db, me, rule(true)).await;
    let b = create(&db, me, rule(false)).await;
    assert_eq!(a.event_filter["words"], json!(["Visa", "identity card"]));

    let say = async |who: Scope, text: &str| {
        let start = StartRun {
            text: text.into(),
            new_topic: true,
            ..Default::default()
        };
        runs::start(&db, who, start).await.unwrap()
    };
    let count = async |id: Uuid| -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM automation_runs WHERE automation_id = $1")
            .bind(id)
            .fetch_one(db.system())
            .await
            .unwrap()
    };
    say(me, "Is an advisable route open?").await;
    say(bob, "My visa ends in May.").await;
    assert_eq!((count(a.id).await, count(b.id).await), (0, 0));
    say(me, "My VISA ends in May.").await;
    say(me, "Where is my identity card?").await;
    assert_eq!((count(a.id).await, count(b.id).await), (1, 2));
    // Only the word is kept with the run, not what was written.
    let input: Value = sqlx::query_scalar("SELECT input FROM automation_runs WHERE automation_id = $1")
        .bind(a.id)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(input, json!({ "event": "words.said", "word": "Visa" }));
    engine::execute(&db, &Starts(db.clone()), now()).await.unwrap();
    assert_eq!(told(&db, me).await.len(), 3);

    // Paused, it hears nothing; and what an automation asks is not the person's.
    let mut tx = db.scoped(me).await.unwrap();
    automations::set_paused(&mut tx, b.id, true, now()).await.unwrap();
    tx.commit().await.unwrap();
    say(me, "The visa again.").await;
    assert_eq!(count(b.id).await, 2);

    let mut tx = db.scoped(me).await.unwrap();
    for (words, code) in [
        (json!([]), "required"),
        (json!(["a"]), "too_short"),
        (json!(["…!"]), "invalid"),
        (json!(["x".repeat(61)]), "too_long"),
        (
            json!((0..21).map(|i| format!("word{i}")).collect::<Vec<_>>()),
            "too_many",
        ),
    ] {
        let mut d = rule(true);
        d["event_filter"]["words"] = words;
        let d: Definition = serde_json::from_value(d).unwrap();
        let e = automations::create(&mut tx, &d, true, now()).await.unwrap_err();
        assert_eq!(
            (e.fields[0].field.as_str(), e.fields[0].code.as_str()),
            ("event_filter.words", code)
        );
    }
}

const CALMER: &str = r#"Price of the bike [[say]] {"change":true,"only_new":true,"schedule":"0 8 * * *","why":"It says the same each time."}"#;

#[tokio::test]
async fn a_better_automation_is_proposed_and_waits() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let a = create(&db, me, asks(CALMER, false)).await;
    ended(&db, me, a.id, 4, "succeeded", None, None).await;
    assert!(
        due(&db, Duration::ZERO).await.is_empty(),
        "four answers are too few"
    );
    ended(&db, me, a.id, 1, "succeeded", None, None).await;
    assert_eq!(due(&db, Duration::ZERO).await, [a.id]);
    // Turned off by the person: nothing is read.
    let care_is = async |on: bool| {
        sqlx::query("UPDATE users SET preferences = jsonb_build_object('automation_care', $2) WHERE id = $1")
            .bind(me.user_id)
            .bind(on)
            .execute(db.system())
            .await
            .unwrap();
    };
    care_is(false).await;
    assert!(due(&db, Duration::ZERO).await.is_empty());
    care_is(true).await;

    assert_eq!(automation_care::find(&db, now()).await.unwrap(), 1);
    assert_eq!(look(&db, me, a.id).await, Looked::Proposed);
    let seen = get(&db, me, a.id).await;
    let p = seen.proposal.as_ref().unwrap();
    assert_eq!(
        (p.why.as_str(), p.reason.as_deref()),
        ("better", Some("It says the same each time."))
    );
    assert_eq!(
        (p.before.only_new, p.before.schedule.as_deref()),
        (Some(false), Some("0 * * * *"))
    );
    assert_eq!((p.after.only_new, p.after.prompt.as_deref()), (Some(true), None));
    assert_eq!(seen.schedule.as_deref(), Some("0 * * * *"), "nothing changed yet");
    assert_eq!(
        told(&db, me).await,
        [(
            "automation.proposal".to_owned(),
            "It says the same each time.".to_owned()
        )]
    );
    assert!(due(&db, Duration::days(20)).await.is_empty(), "one waits already");

    // Nobody else answers for them.
    let bob = seed(&db, me.tenant_id, "bob@example.test", false).await;
    assert_eq!(
        decide(&db, bob, &seen, true).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    let done = decide(&db, me, &seen, true).await.unwrap();
    assert_eq!(done.schedule.as_deref(), Some("0 8 * * *"));
    assert_eq!(
        (&done.action_config["only_new"], done.proposal.is_some()),
        (&json!(true), false)
    );
    assert_eq!(done.action_config["prompt"], json!(CALMER));
    // Answered once.
    assert_eq!(
        decide(&db, me, &seen, true).await.unwrap_err().kind,
        ErrorKind::Conflict
    );
}

#[tokio::test]
async fn a_refusal_and_a_change_by_hand_end_a_proposal() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let a = create(&db, me, asks(CALMER, false)).await;
    ended(&db, me, a.id, 5, "succeeded", None, None).await;
    assert_eq!(look(&db, me, a.id).await, Looked::Proposed);
    let seen = get(&db, me, a.id).await;
    let same = decide(&db, me, &seen, false).await.unwrap();
    assert_eq!(same.schedule.as_deref(), Some("0 * * * *"));
    sqlx::query("UPDATE automation_runs SET finished_at = finished_at + interval '15 days'")
        .execute(db.system())
        .await
        .unwrap();
    assert!(due(&db, Duration::days(20)).await.is_empty(), "they said no");
    assert_eq!(due(&db, Duration::days(100)).await, [a.id]);

    // Another one, and the person changes the automation meanwhile.
    assert_eq!(look(&db, me, a.id).await, Looked::Proposed);
    let seen = get(&db, me, a.id).await;
    let mut d = automations::definition_of(&seen);
    d.schedule = Some("30 7 * * *".into());
    let mut tx = db.scoped(me).await.unwrap();
    let changed = automations::update(&mut tx, a.id, &d, now()).await.unwrap();
    tx.commit().await.unwrap();
    assert!(changed.proposal.is_none());
    assert_eq!(
        decide(&db, me, &seen, true).await.unwrap_err().kind,
        ErrorKind::Conflict
    );
    assert_eq!(get(&db, me, a.id).await.schedule.as_deref(), Some("30 7 * * *"));
}

#[tokio::test]
async fn a_model_changes_only_what_was_asked_of_it() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    for answer in [
        r#"{"change":false,"why":"It works."}"#,
        r#"{"change":true,"only_new":true}"#,
        r#"{"change":true,"schedule":"not a schedule","why":"Calmer."}"#,
        r#"{"change":true,"schedule":"0 * * * *","why":"The same."}"#,
        "I would change nothing.",
    ] {
        let a = create(&db, me, asks(&format!("Price [[say]] {answer}"), false)).await;
        assert_eq!(look(&db, me, a.id).await, Looked::Nothing, "{answer}");
        assert!(get(&db, me, a.id).await.proposal.is_none());
    }
    assert!(told(&db, me).await.is_empty());
}

#[tokio::test]
async fn a_task_whose_list_is_gone_goes_to_the_inbox() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let list = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO task_lists (id, tenant_id, workspace_id, name, created_by)
         SELECT $1, $2, workspace_id, 'Home', $3 FROM agents WHERE owner_user_id = $3",
    )
    .bind(list)
    .bind(me.tenant_id)
    .bind(me.user_id)
    .execute(db.system())
    .await
    .unwrap();
    let a = create(
        &db,
        me,
        json!({
            "name": "Bins", "trigger": "schedule", "schedule_kind": "cron", "schedule": "0 19 * * 1",
            "action": "create_task", "action_config": { "title": "Take out the bins", "list_id": list }
        }),
    )
    .await;
    assert_eq!(look(&db, me, a.id).await, Looked::Nothing, "its list is there");
    sqlx::query("DELETE FROM task_lists WHERE id = $1")
        .bind(list)
        .execute(db.system())
        .await
        .unwrap();
    // It failed until Bragnan paused it.
    sqlx::query("UPDATE automations SET status = 'paused', next_run_at = NULL, gave_up = true, updated_at = now(), care_at = NULL WHERE id = $1")
        .bind(a.id)
        .execute(db.system())
        .await
        .unwrap();
    assert_eq!(due(&db, Duration::ZERO).await, [a.id]);
    assert_eq!(look(&db, me, a.id).await, Looked::Proposed);
    let seen = get(&db, me, a.id).await;
    assert_eq!(seen.proposal.as_ref().unwrap().why, "list_gone");
    let done = decide(&db, me, &seen, true).await.unwrap();
    assert_eq!(done.action_config.get("list_id").filter(|l| !l.is_null()), None);
    assert_eq!(
        (done.status, done.gave_up),
        (Status::Active, false),
        "it runs again"
    );
    assert!(done.next_run_at.is_some());
}

#[tokio::test]
async fn a_program_that_fails_gets_a_version_that_waits() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let d: Definition = serde_json::from_value(json!({
        "name": "PS5 in stock", "trigger": "schedule", "schedule_kind": "cron", "schedule": "*/15 * * * *",
        "action": "script", "action_config": {}
    }))
    .unwrap();
    let draft = Draft {
        language: "python".into(),
        code: "print('old')\n".into(),
        tests: None,
        sites: vec!["www.shop.example".into()],
        summary: "Tells when the PS5 can be bought.".into(),
        wake_prompt: None,
        max_wakes_per_day: Some(0),
        permissions: vec![],
        uses: vec![],
        place: Default::default(),
        minutes: None,
    };
    let mut tx = db.scoped(me).await.unwrap();
    let (a, v1) = scripts::create(&mut tx, &d, &draft, now(), false).await.unwrap();
    scripts::approve(&mut tx, me, a.id, v1.id, now()).await.unwrap();
    tx.commit().await.unwrap();

    // The sandbox was away: no other program would do better.
    ended(&db, me, a.id, 3, "failed", Some("sandbox_unavailable"), None).await;
    assert_eq!(due(&db, Duration::ZERO).await, [a.id]);
    assert_eq!(look(&db, me, a.id).await, Looked::Nothing);
    assert!(
        due(&db, Duration::days(30)).await.is_empty(),
        "one look for these failures"
    );

    sqlx::query("DELETE FROM automation_runs")
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query("UPDATE automations SET care_at = NULL")
        .execute(db.system())
        .await
        .unwrap();
    let log = "KeyError: 'price'\n[[say]] The page has a new name for the price. I read it now.\n```python\nprint('new')\n```\n";
    ended(&db, me, a.id, 3, "failed", Some("script_error"), Some(log)).await;
    assert_eq!(look(&db, me, a.id).await, Looked::Repaired);
    let mut tx = db.scoped(me).await.unwrap();
    let v2 = scripts::version(&mut tx, a.id, None).await.unwrap();
    assert_eq!(
        (v2.version, v2.status.as_str(), v2.code.as_str()),
        (2, "pending", "print('new')")
    );
    assert_eq!((&v2.sites, &v2.summary), (&v1.sites, &v1.summary));
    assert_eq!(
        v2.reason.as_deref(),
        Some("The page has a new name for the price. I read it now.")
    );
    // The one they approved is still the one that runs.
    assert_eq!(
        automations::get(&mut tx, a.id).await.unwrap().script_version,
        Some(1)
    );
    drop(tx);
    assert_eq!(told(&db, me).await[0].0, "automation.approval");

    // Paused meanwhile, because it kept failing: approving the repair starts it again.
    sqlx::query("UPDATE automations SET status = 'paused', next_run_at = NULL, gave_up = true WHERE id = $1")
        .bind(a.id)
        .execute(db.system())
        .await
        .unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let a = scripts::approve(&mut tx, me, a.id, v2.id, now()).await.unwrap();
    assert_eq!(
        (a.status, a.gave_up, a.script_version),
        (Status::Active, false, Some(2))
    );
}

async fn ctx(db: &Db, me: Scope, trigger: &str) -> ToolCtx {
    let start = StartRun {
        text: "Look at my automation.".into(),
        new_topic: true,
        ..Default::default()
    };
    let run = runs::start(db, me, start).await.unwrap().0;
    sqlx::query("UPDATE runs SET trigger = $2 WHERE id = $1")
        .bind(run.id)
        .bind(trigger)
        .execute(db.system())
        .await
        .unwrap();
    ToolCtx {
        db: db.clone(),
        scope: me,
        run_id: run.id,
        step_id: Uuid::now_v7(),
        idempotency_key: Uuid::now_v7().to_string(),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env(),
        outside: false,
        plain: Default::default(),
    }
}

#[tokio::test]
async fn the_assistant_reads_and_changes_an_automation() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let a = create(&db, me, asks("What does the bike cost?", false)).await;
    answers(&db, me, a.id, "The bike costs 429 €.").await;
    let tools = Registry::builtin();
    let read = tools.get(automation_changes::READ_AUTOMATION).unwrap();
    let change = tools.get(automation_changes::CHANGE_AUTOMATION).unwrap();
    assert!(read.outside_content());

    let c = ctx(&db, me, "user").await;
    let out = read
        .call(c.clone(), json!({ "automation_id": a.id }))
        .await
        .unwrap()
        .content;
    assert!(
        out.contains("The bike costs 429 €.") && out.contains("0 * * * *"),
        "{out}"
    );
    let args = json!({ "automation_id": a.id, "only_new": true, "schedule": "0 8 * * *", "on": false });
    // What they read before they approve: which one, and each part that is not the same.
    let shown = change.approval_shown(&c, &args).await.unwrap();
    let names: Vec<&str> = shown.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(shown[0].text, "Price of the bike");
    assert_eq!(
        names,
        [
            "automation",
            "schedule_now",
            "schedule_new",
            "only_new_on",
            "next_runs",
            "paused"
        ]
    );
    change.call(c.clone(), args).await.unwrap();
    let now_is = get(&db, me, a.id).await;
    assert_eq!(now_is.schedule.as_deref(), Some("0 8 * * *"));
    assert_eq!(now_is.action_config["only_new"], json!(true));
    assert_eq!(now_is.action_config["prompt"], json!("What does the bike cost?"));
    assert_eq!((now_is.status, now_is.gave_up), (Status::Paused, false));

    for wrong in [
        json!({ "automation_id": a.id, "words": ["visa"] }),
        json!({ "automation_id": a.id, "title": "Price" }),
        json!({ "automation_id": a.id, "run_at": "2030-01-01T08:00:00Z" }),
        json!({ "automation_id": Uuid::now_v7(), "on": true }),
    ] {
        assert!(change.call(c.clone(), wrong.clone()).await.is_err(), "{wrong}");
    }
    // What goes on by itself does not change the automations.
    let alone = ctx(&db, me, bragnan_agent::goals::TRIGGER).await;
    let args = json!({ "automation_id": a.id, "on": true });
    assert!(change.call(alone, args).await.is_err());
}

#[tokio::test]
async fn the_assistant_changes_when_a_program_runs() {
    let db = fresh_db().await;
    let me = ada(&db).await;
    let d: Definition = serde_json::from_value(json!({
        "name": "PS5 in stock", "trigger": "schedule", "schedule_kind": "cron", "schedule": "*/15 * * * *",
        "action": "script", "action_config": {}
    }))
    .unwrap();
    let draft = Draft {
        language: "python".into(),
        code: "print('seen')\n".into(),
        tests: None,
        sites: vec![],
        summary: "Tells when the PS5 can be bought.".into(),
        wake_prompt: None,
        max_wakes_per_day: Some(0),
        permissions: vec![],
        uses: vec![],
        place: Default::default(),
        minutes: None,
    };
    let mut tx = db.scoped(me).await.unwrap();
    let (a, v1) = scripts::create(&mut tx, &d, &draft, now(), false).await.unwrap();
    scripts::approve(&mut tx, me, a.id, v1.id, now()).await.unwrap();
    tx.commit().await.unwrap();

    let tools = Registry::builtin();
    let change = tools.get(automation_changes::CHANGE_AUTOMATION).unwrap();
    let c = ctx(&db, me, "user").await;
    let args = json!({ "automation_id": a.id, "name": "PS5, once a day", "schedule": "0 8 * * *" });
    let shown = change.approval_shown(&c, &args).await.unwrap();
    assert!(shown.iter().any(|s| s.name == "schedule_new"));
    change.call(c.clone(), args).await.unwrap();
    let is = get(&db, me, a.id).await;
    assert_eq!(
        (is.name.as_str(), is.schedule.as_deref()),
        ("PS5, once a day", Some("0 8 * * *"))
    );
    // Its program is the one that was approved, and it goes on.
    assert_eq!((is.status, is.script_version), (Status::Active, Some(1)));

    // Not more often than a program may run, and its code is changed elsewhere.
    for wrong in [
        json!({ "automation_id": a.id, "schedule": "* * * * *" }),
        json!({ "automation_id": a.id, "prompt": "Look at the shop" }),
        json!({ "automation_id": a.id, "text": "It is there" }),
    ] {
        assert!(change.call(c.clone(), wrong.clone()).await.is_err(), "{wrong}");
    }
    assert_eq!(get(&db, me, a.id).await.schedule.as_deref(), Some("0 8 * * *"));
}
