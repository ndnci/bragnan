#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Code given with its tests (ADR-0294): a program that works is asked for them, they are kept from one version to the next, and
//! each person may do without. Against the real sandbox.

mod common;

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_automations::script;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const PYTHON: &str = r#"
import json

def news(rows, seen):
    return [r for r in rows if r not in seen]

if __name__ == "__main__":
    print("started")
    with open("out/result.json", "w") as f:
        json.dump({"end": "nothing"}, f)
"#;
const PYTHON_TESTS: &str = r#"
import unittest
import program

def test_only_what_is_new():
    assert program.news(["a", "b"], ["a"]) == ["b"]

class News(unittest.TestCase):
    def test_nothing_the_first_time(self):
        self.assertEqual(program.news([], []), [])
"#;
const NODE: &str = r#"
import { writeFileSync } from "node:fs";
export const news = (rows, seen) => rows.filter((r) => !seen.includes(r));
if (process.argv[1] === import.meta.filename) {
  console.log("started");
  writeFileSync("out/result.json", JSON.stringify({ end: "nothing" }));
}
"#;
const NODE_TESTS: &str = r#"
import { test } from "node:test";
import assert from "node:assert/strict";
import { news } from "./program.js";
test("only what is new", () => assert.deepEqual(news(["a", "b"], ["a"]), ["b"]));
test("nothing the first time", () => assert.deepEqual(news([], []), []));
"#;

struct World {
    db: Db,
    me: Scope,
    run: Uuid,
    tools: Registry,
}

impl World {
    fn ctx(&self) -> ToolCtx {
        ToolCtx {
            db: self.db.clone(),
            scope: self.me,
            run_id: self.run,
            step_id: Uuid::now_v7(),
            idempotency_key: format!("{}:{}", self.run, Uuid::now_v7()),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: common::env(),
            outside: false,
            plain: Default::default(),
        }
    }

    async fn call(&self, tool: &str, args: Value) -> Result<ToolOutput, ToolError> {
        let tool = self.tools.get(tool).unwrap();
        tool.call_among(self.ctx(), args, &self.tools).await
    }

    /// Writes the program of a new automation: the automation's id.
    async fn write(&self, language: &str, code: &str) -> Result<String, ToolError> {
        let args = json!({
            "name": "Reading list", "trigger": "manual", "language": language, "code": code,
            "summary": "Tells what is new."
        });
        let done = self.call("create_automation_script", args).await?;
        Ok(done.subject.unwrap().id)
    }

    /// Tests the newest version, or gives it tests: what the assistant is told, and what is kept with the version.
    async fn test(&self, id: &str, tests: Option<&str>) -> (String, Value) {
        let mut args = json!({ "automation_id": id });
        if let Some(tests) = tests {
            args["tests"] = json!(tests);
        }
        let said = self.call("test_automation_script", args).await.unwrap().content;
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let v = script::version(&mut tx, id.parse().unwrap(), None).await.unwrap();
        (said, v.test.unwrap())
    }

    /// Whether the person would be asked before this call.
    async fn nobody_is_asked(&self, args: Value) -> bool {
        let tool = self.tools.get("test_automation_script").unwrap();
        let ctx = self.ctx();
        tool.standing_approval(&ctx, &args).await && tool.stays_on_site(&ctx, &args).await
    }
}

#[tokio::test]
async fn a_program_that_works_gets_its_tests() {
    let db = fresh_db().await;
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let ask = StartRun {
        text: "Tell me when there is a new book".into(),
        ..Default::default()
    };
    let run = runs::start(&db, me, ask).await.unwrap().0.id;
    let (client, _, _docker) = bragnan_sandbox::testing::controller(256, None).await;
    let tools = Registry::builtin().with_sandbox(Some(client));
    let w = World { db, me, run, tools };

    // Node.js 20 of the sandbox does not know it: the program would do nothing.
    let silent = NODE.replace("process.argv[1] === import.meta.filename", "import.meta.main");
    let refused = w.write("node", &silent).await.unwrap_err();
    assert!(
        matches!(&refused, ToolError::Invalid(why) if why.contains("import.meta.filename")),
        "{refused:?}"
    );

    for (language, code, tests, right, wrong, how) in [
        (
            "python",
            PYTHON,
            PYTHON_TESTS,
            "not in seen",
            "in seen",
            "import program",
        ),
        ("node", NODE, NODE_TESTS, "!seen", "seen", "./program.js"),
    ] {
        // It works on what is there today, and its tests are asked for in its own language.
        let id = w.write(language, &code.replace(right, wrong)).await.unwrap();
        let (said, test) = w.test(&id, None).await;
        assert!(said.contains("started"), "{language}: {said}");
        assert!(
            said.contains("Its tests are wanted now") && said.contains(how),
            "{language}: {said}"
        );
        assert_eq!((&test["ok"], &test["tests"]), (&json!(true), &json!(null)));

        // They reach nothing: the person is asked for the try only.
        assert!(!w.nobody_is_asked(json!({ "automation_id": id })).await);
        assert!(
            w.nobody_is_asked(json!({ "automation_id": id, "tests": tests }))
                .await
        );
        let (said, test) = w.test(&id, Some(tests)).await;
        assert!(said.contains("1 of 2 failed"), "{language}: {said}");
        assert!(!said.contains("started"), "{language}: only the tests run");
        assert_eq!(
            (&test["ok"], &test["ending"], &test["tests"]["ran"]),
            (&json!(false), &json!("nothing"), &json!(2)),
            "{test}"
        );

        // The corrected program keeps them, and nothing more is asked for.
        let change = json!({ "automation_id": id, "code": code, "summary": "Tells what is new." });
        w.call("update_automation_script", change).await.unwrap();
        let (said, test) = w.test(&id, None).await;
        assert!(
            said.contains("Its tests passed (2)") && said.contains("started") && !said.contains("wanted"),
            "{language}: {said}"
        );
        assert_eq!(
            (&test["ok"], &test["tests"]["failed"]),
            (&json!(true), &json!([])),
            "{test}"
        );
    }

    // A file that tests nothing is no test, and tests never make a program that was not tried a good one.
    let id = w.write("python", PYTHON).await.unwrap();
    let (said, test) = w.test(&id, Some("import program")).await;
    assert!(said.contains("no test ran") && test["ok"] == false, "{said}");
    let (said, test) = w.test(&id, Some(PYTHON_TESTS)).await;
    assert!(
        said.contains("passed (2)") && said.contains("has not worked yet") && test["ok"] == false,
        "{said}"
    );

    // Neither is a fast request, whose person is in a hurry.
    let fast = async |on: bool| {
        sqlx::query("UPDATE runs SET fast = $2 WHERE id = $1")
            .bind(w.run)
            .bind(on)
            .execute(w.db.system())
            .await
            .unwrap();
    };
    fast(true).await;
    let id = w.write("python", PYTHON).await.unwrap();
    assert!(!w.test(&id, None).await.0.contains("wanted"));
    fast(false).await;
    assert!(w.test(&id, None).await.0.contains("wanted"));

    // Who does without is asked for nothing.
    sqlx::query("UPDATE users SET preferences = jsonb_build_object('tested_code', false) WHERE id = $1")
        .bind(w.me.user_id)
        .execute(w.db.system())
        .await
        .unwrap();
    let id = w.write("python", PYTHON).await.unwrap();
    let (said, test) = w.test(&id, None).await;
    assert!(!said.contains("wanted") && test["ok"] == true, "{said}");
}
