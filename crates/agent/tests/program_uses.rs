#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The program of an automation uses Bragnan by itself (ADR-0290): only what its version declares, with a trace of each use, no
//! more times a day than was approved, and nothing at all in a test.

use bragnan_agent::program_uses::{self, Desk};
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_apis::store::{self, New};
use bragnan_apis::testing::{self, FakeApi};
use bragnan_apis::{Auth, Custom, Kind, Setup};
use bragnan_automations::script::{self as scripts, Draft};
use bragnan_automations::uses::Use;
use bragnan_automations::{self as automations, Action, CatchUp, Concurrency, Definition, Trigger};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_sandbox::asking::{Answers, Ask};
use bragnan_vault::store::{NewSecret, SecretKind};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

mod common;
use common::{env, seed};

const KEY: &str = "nk-1234567890abcdef";

struct World {
    db: Db,
    me: Scope,
    api: FakeApi,
    registry: Registry,
}

impl World {
    /// Two tables, and an API that may be changed.
    async fn new() -> Self {
        let db = fresh_db().await;
        let me = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
        let api = testing::start(KEY).await;
        let registry = Registry::builtin().with_apis(vec![api.origin.clone()].into());
        let workspace_id = sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1")
            .bind(me.user_id)
            .fetch_one(db.system())
            .await
            .unwrap();
        let mut tx = db.scoped(me).await.unwrap();
        for name in ["Books", "Diary"] {
            let req = serde_json::from_value(json!({
                "name": name, "fields": [{ "name": "Name", "kind": "text" }, { "name": "Price", "kind": "number" }]
            }))
            .unwrap();
            bragnan_tables::create(&mut tx, bragnan_tables::Actor::user(me.user_id), req)
                .await
                .unwrap();
        }
        let key = NewSecret {
            workspace_id,
            kind: SecretKind::ApiKey,
            name: "Notes key".into(),
            metadata: json!({}),
            tags: vec![],
            fields: Zeroizing::new(json!({ "key": KEY }).to_string()),
            expires_at: None,
            rotate_after: None,
        };
        let key = bragnan_vault::store::create(&mut tx, &env(), me, key)
            .await
            .unwrap();
        let setup = Setup::Custom(Custom {
            kind: Kind::Rest,
            base_url: format!("{}/v1", api.origin),
            auth: Auth::Bearer,
            headers: Default::default(),
            secret_headers: Default::default(),
            openapi_url: None,
            docs_url: None,
            test_path: None,
        });
        let new = New {
            name: "My notes",
            setup: &setup,
            secret_id: Some(key.id),
            allow_changes: true,
        };
        store::create(&mut tx, me, new).await.unwrap();
        tx.commit().await.unwrap();
        Self {
            db,
            me,
            api,
            registry,
        }
    }

    /// An automation whose program uses these things, approved and started once: its id and its run's.
    async fn automation(&self, uses: Value) -> (Uuid, Uuid, Vec<Use>) {
        let now = OffsetDateTime::now_utc();
        let d = Definition {
            name: "Reading list".into(),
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
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let mut uses: Vec<Use> = serde_json::from_value(uses).unwrap();
        program_uses::resolve(&mut tx, &mut uses).await.unwrap();
        let draft = Draft {
            language: "python".into(),
            code: "print(1)".into(),
            tests: None,
            sites: vec![],
            summary: "Keeps the reading list.".into(),
            wake_prompt: None,
            max_wakes_per_day: None,
            permissions: vec![],
            uses,
            place: Default::default(),
            minutes: None,
        };
        let (a, v) = scripts::create(&mut tx, &d, &draft, now, false).await.unwrap();
        scripts::approve(&mut tx, self.me, a.id, v.id, now).await.unwrap();
        automations::run_now(&mut tx, a.id, "manual", now).await.unwrap();
        let run = automations::runs(&mut tx, a.id, 1).await.unwrap().remove(0);
        tx.commit().await.unwrap();
        (a.id, run.id, v.uses().unwrap())
    }

    fn desk(&self, automation: Uuid, uses: Vec<Use>, test: Option<ToolCtx>) -> Desk<'_> {
        // One envelope for the whole test: it lives as long as the desk.
        let envelope = Box::leak(Box::new(env()));
        Desk::new(
            &self.db,
            envelope,
            None,
            &self.registry,
            self.me,
            automation,
            uses,
            test,
        )
    }

    async fn count(&self, of: &'static str) -> i64 {
        sqlx::query_scalar(of).fetch_one(self.db.system()).await.unwrap()
    }
}

async fn ask(desk: &Desk<'_>, tool: &str, args: Value) -> Result<Value, String> {
    desk.answer(Ask {
        tool: tool.into(),
        args,
    })
    .await
}

#[tokio::test]
async fn a_program_does_what_it_declared_and_each_use_is_seen() {
    let w = World::new().await;
    let (a, run, uses) = w
        .automation(json!([
            { "tool": "find_rows", "on": "books" }, { "tool": "save_rows", "on": "Books" }, { "tool": "create_task" },
            { "tool": "api_write", "on": "My notes", "operation": "post /notes", "per_day": 1 }
        ]))
        .await;
    assert_eq!(uses[0].name.as_deref(), Some("Books"), "named as it is called");
    assert!(
        uses[0].on.as_deref().unwrap().parse::<Uuid>().is_ok(),
        "kept by its id"
    );
    // It has another name since: it is still that one.
    sqlx::query("UPDATE data_tables SET name = 'Novels' WHERE name = 'Books'")
        .execute(w.db.system())
        .await
        .unwrap();
    let desk = w.desk(a, uses.clone(), None).of(run);
    let saved = ask(
        &desk,
        "save_rows",
        json!({ "table": "Books", "rows": [{ "cells": { "name": "Dune", "price": 9.5 } }] }),
    )
    .await
    .unwrap();
    assert_eq!(saved["created"].as_array().unwrap().len(), 1, "{saved}");
    let found = ask(&desk, "find_rows", json!({ "table": "Books" }))
        .await
        .unwrap();
    assert_eq!(found["total"], 1, "{found}");
    assert_eq!(found["rows"][0]["cells"], json!({ "name": "Dune", "price": 9.5 }));
    let task = ask(&desk, "create_task", json!({ "title": "Read Dune" }))
        .await
        .unwrap();
    assert!(task["id"].as_str().is_some(), "{task}");

    // Nothing else: another table, another tool, one that no program may use, an operation that was not approved.
    for (tool, args, why) in [
        ("find_rows", json!({ "table": "Diary" }), "does not declare"),
        ("list_tasks", json!({}), "does not declare"),
        (
            "delete_rows",
            json!({ "table": "Books" }),
            "not something a program may use",
        ),
        (
            "api_write",
            json!({ "api": "My notes", "method": "POST", "path": "/users", "body": {} }),
            "does not declare",
        ),
        (
            "find_rows",
            json!({ "table": "Books", "limit": "all" }),
            "invalid arguments",
        ),
    ] {
        let no = ask(&desk, tool, args).await.unwrap_err();
        assert!(no.contains(why), "{tool}: {no}");
    }

    // What leaves Bragnan: as many times a day as was approved, whatever the run.
    let note = json!({ "api": "My notes", "method": "POST", "path": "/notes", "body": { "text": "Dune" } });
    let sent = ask(&desk, "api_write", note.clone()).await.unwrap();
    assert_eq!(sent["status"], 201, "{sent}");
    let no = ask(&desk, "api_write", note.clone()).await.unwrap_err();
    assert!(no.contains("1 times today"), "{no}");
    assert_eq!(w.api.calls().len(), 1);

    // One request of Activity, with a step for each use, and the history leads to it.
    let did = desk.end().await.unwrap();
    let (status, trigger, steps): (String, String, i64) = sqlx::query_as(
        "SELECT status::text, trigger, (SELECT count(*) FROM run_steps s WHERE s.run_id = r.id) FROM runs r WHERE id = $1",
    )
    .bind(did.run.unwrap())
    .fetch_one(w.db.system())
    .await
    .unwrap();
    assert_eq!(
        (status.as_str(), trigger.as_str(), steps),
        ("succeeded", "program", 4)
    );
    assert!(did.would.is_empty());
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let kept = automations::runs(&mut tx, a, 1).await.unwrap().remove(0);
    assert_eq!(kept.used_run_id, did.run);
    tx.commit().await.unwrap();

    // What the person blocked is blocked here too.
    sqlx::query(
        "INSERT INTO tool_policies (id, tenant_id, user_id, tool, decision, origin)
         VALUES ($1, $2, $3, 'find_rows', 'deny', 'user')",
    )
    .bind(Uuid::now_v7())
    .bind(w.me.tenant_id)
    .bind(w.me.user_id)
    .execute(w.db.system())
    .await
    .unwrap();
    let desk = w.desk(a, uses, None).of(run);
    let no = ask(&desk, "find_rows", json!({ "table": "Books" }))
        .await
        .unwrap_err();
    assert!(no.contains("Not allowed"), "{no}");
    assert_eq!(
        desk.end().await.unwrap().run,
        None,
        "nothing was used: nothing to show"
    );
}

#[tokio::test]
async fn a_test_reads_for_real_and_changes_nothing() {
    let w = World::new().await;
    let (a, _, uses) = w
        .automation(json!([
            { "tool": "find_rows", "on": "Books" }, { "tool": "save_rows", "on": "Books" },
            { "tool": "api_write", "on": "My notes", "operation": "POST /notes", "per_day": 3 }
        ]))
        .await;
    let start = StartRun {
        text: "x".into(),
        ..Default::default()
    };
    let (run, _) = runs::start(&w.db, w.me, start).await.unwrap();
    let ctx = ToolCtx {
        db: w.db.clone(),
        scope: w.me,
        run_id: run.id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{}:c1", run.id),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env(),
        outside: false,
        plain: Default::default(),
    };
    let desk = w.desk(a, uses, Some(ctx));
    let found = ask(&desk, "find_rows", json!({ "table": "Books" }))
        .await
        .unwrap();
    assert_eq!(found["total"], 0);
    let saved = ask(
        &desk,
        "save_rows",
        json!({ "table": "Books", "rows": [{ "cells": { "name": "Dune" } }] }),
    )
    .await
    .unwrap();
    assert_eq!(saved["test"], true);
    let note = json!({ "api": "My notes", "method": "POST", "path": "/notes", "body": { "text": "Dune" } });
    ask(&desk, "api_write", note).await.unwrap();
    let did = desk.end().await.unwrap();
    assert_eq!(did.run, None);
    let would: Vec<(&str, &str)> = did
        .would
        .iter()
        .map(|x| (x.what.tool.as_str(), x.with.as_str()))
        .collect();
    assert_eq!(
        would,
        [
            ("save_rows", "name: Dune"),
            ("api_write", r#"body: {"text":"Dune"}"#)
        ]
    );
    assert_eq!(w.count("SELECT count(*) FROM data_rows").await, 0);
    assert_eq!(
        w.count("SELECT count(*) FROM runs WHERE trigger = 'program'")
            .await,
        0
    );
    assert!(w.api.calls().is_empty());
}

#[tokio::test]
async fn what_a_version_declares_is_checked_when_it_is_written() {
    let w = World::new().await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    for (uses, why) in [
        (json!([{ "tool": "find_rows", "on": "Recipes" }]), "Recipes"),
        (
            json!([{ "tool": "api_read", "on": "Weather" }]),
            "no connected API is named Weather",
        ),
    ] {
        let mut uses: Vec<Use> = serde_json::from_value(uses).unwrap();
        let e = program_uses::resolve(&mut tx, &mut uses)
            .await
            .unwrap_err()
            .told();
        assert!(e.contains(why), "{e}");
    }
}
