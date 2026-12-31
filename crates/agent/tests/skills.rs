#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Skills: the agent proposes one, it waits for the person's review, then the agent can read it.
//! Another person never sees it.

mod common;

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::skills::{self, Status};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError};
use bragnan_db::testing::fresh_db;
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[tokio::test]
async fn proposed_skills_wait_for_review_and_stay_private() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let other = common::seed(&db, tenant, "bob@example.test", false).await;
    let (run, _) = runs::start(
        &db,
        me,
        StartRun {
            text: "Remember how I do my weekly review".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let ctx = |scope| ToolCtx {
        db: db.clone(),
        scope,
        run_id: run.id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{}:c1", run.id),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: common::env(),
        outside: false,
        plain: Default::default(),
    };
    let registry = Registry::builtin();
    let save = registry.get("save_skill").expect("registered");
    let use_ = registry.get("use_skill").expect("registered");

    let out = save
        .call(
            ctx(me),
            json!({"name": "weekly-review", "description": "Friday review of the week",
                   "instructions": "1. List open tasks.\n2. Ask what to carry over.", "tools": ["list_tasks"]}),
        )
        .await
        .unwrap();
    assert!(out.content.contains("review"), "{}", out.content);

    // Not usable before the person approves it.
    let err = use_
        .call(ctx(me), json!({"name": "weekly-review"}))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::Invalid(_)));

    let mut tx = db.scoped(me).await.unwrap();
    let all = skills::list(&mut tx).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].status, Status::Review);
    assert_eq!(all[0].source, "agent");
    assert_eq!(all[0].origin["run_id"], run.id.to_string());
    skills::set_status(&mut tx, all[0].id, Status::Active)
        .await
        .unwrap();
    let index = skills::index(&mut tx).await.unwrap();
    assert_eq!((index.described.len(), index.named.len()), (1, 0));
    tx.commit().await.unwrap();

    let out = use_
        .call(ctx(me), json!({"name": "weekly-review"}))
        .await
        .unwrap();
    assert!(out.content.contains("you wrote it from experience"));
    assert!(out.content.contains("2. Ask what to carry over."));

    // Bob neither sees nor uses it.
    assert!(
        use_.call(ctx(other), json!({"name": "weekly-review"}))
            .await
            .is_err()
    );
    let mut tx = db.scoped(other).await.unwrap();
    assert!(skills::list(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();

    // Names are unique per person; secrets never go into a skill.
    let dup = save
        .call(
            ctx(me),
            json!({"name": "weekly-review", "description": "x", "instructions": "y"}),
        )
        .await
        .unwrap_err();
    assert!(matches!(dup, ToolError::Invalid(m) if m.contains("already exists")));
    let secret = save
        .call(
            ctx(me),
            json!({"name": "deploy", "description": "Deploy",
                   "instructions": "Use the token ghp_abcdefghijklmnopqrstuvwxyz0123456789AB"}),
        )
        .await
        .unwrap_err();
    assert!(matches!(secret, ToolError::Invalid(m) if m.contains("secret")));
}

// ── Skill folders (ADR-0053) ─────────────────────────────────────────────────

const REPORT: &str = r#"import csv, sys
with open("in/data.csv", encoding="utf-8") as f:
    rows = list(csv.reader(f))
fmt = open("in/skill/references/format.md", encoding="utf-8").read().splitlines()[0]
print(fmt, "|", len(rows), "rows |", " ".join(sys.argv[1:]))
"#;

#[tokio::test]
async fn a_skills_references_are_read_and_its_scripts_run_in_the_sandbox() {
    use bragnan_agent::skill_files::{self, SkillFile};
    use bragnan_agent::tools::Risk;
    use bragnan_agent::tools::skill_scripts::RUN_SKILL_SCRIPT;

    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let (run, _) = runs::start(
        &db,
        me,
        StartRun {
            text: "Make the report".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let ctx = || ToolCtx {
        db: db.clone(),
        scope: me,
        run_id: run.id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{}:c1", run.id),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: common::env(),
        outside: false,
        plain: Default::default(),
    };
    let files = vec![
        SkillFile {
            path: "references/format.md".into(),
            content: "# Two columns".into(),
        },
        SkillFile {
            path: "scripts/report.py".into(),
            content: REPORT.into(),
        },
        SkillFile {
            path: "scripts/hello.sh".into(),
            content: "echo \"hello $1 and $2\"".into(),
        },
    ];
    let folder = skill_files::Folder {
        parsed: skills::parse(
            "---\nname: csv-report\ndescription: Report on a CSV\n---\nRun scripts/report.py.",
        )
        .unwrap(),
        files,
        skipped: Vec::new(),
    };
    let mut tx = db.scoped(me).await.unwrap();
    let skill = skill_files::import(&mut tx, me, folder, Some("csv-report.zip"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(skill.status, Status::Review);

    let (client, _, _docker) = bragnan_sandbox::testing::controller(128, None).await;
    let registry = Registry::builtin().with_sandbox(Some(client));
    let use_ = registry.get("use_skill").unwrap();
    let run_script = registry.get(RUN_SKILL_SCRIPT).expect("offered with the sandbox");
    assert_eq!(run_script.def().risk, Risk::Critical);
    let args = json!({ "skill": "csv-report", "script": "scripts/report.py", "args": ["--title", "Q4 sales"],
                       "files": [{ "name": "data.csv", "content": "a,b\n1,2\n3,4\n" }] });

    // Under review, nothing of it is read or run.
    assert!(matches!(
        run_script.call(ctx(), args.clone()).await,
        Err(ToolError::Invalid(_))
    ));
    let mut tx = db.scoped(me).await.unwrap();
    skills::set_status(&mut tx, skill.id, Status::Active)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // The skill lists its files; a reference is read on request.
    let out = use_.call(ctx(), json!({"name": "csv-report"})).await.unwrap();
    assert!(
        out.content.contains("- references/format.md (13 bytes)"),
        "{}",
        out.content
    );
    assert!(out.content.contains("- scripts/report.py"), "{}", out.content);
    let out = use_
        .call(
            ctx(),
            json!({"name": "csv-report", "file": "references/format.md"}),
        )
        .await
        .unwrap();
    assert!(out.content.contains("# Two columns"), "{}", out.content);
    assert!(
        use_.call(
            ctx(),
            json!({"name": "csv-report", "file": "references/missing.md"})
        )
        .await
        .is_err()
    );

    // The script runs in the sandbox with its arguments, the skill's files and the call's files.
    let out = run_script.call(ctx(), args).await.unwrap();
    assert!(
        out.content.contains("# Two columns | 3 rows | --title Q4 sales"),
        "{}",
        out.content
    );
    assert_eq!(out.summary, "Ran scripts/report.py of the skill csv-report.");
    let out = run_script
        .call(
            ctx(),
            json!({ "skill": "csv-report", "script": "scripts/hello.sh", "args": ["a b", "c"] }),
        )
        .await
        .unwrap();
    assert!(out.content.contains("hello a b and c"), "{}", out.content);
    // Only the skill's own scripts.
    assert!(matches!(
        run_script
            .call(
                ctx(),
                json!({ "skill": "csv-report", "script": "references/format.md" })
            )
            .await,
        Err(ToolError::Invalid(_))
    ));
}
