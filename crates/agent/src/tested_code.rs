//! Code given with its tests (ADR-0294): when the assistant is asked for them, and what it is told. On unless the instance or the
//! person turned it off.
//!
//! The code first, its tests once it works: asked for both at once, a model spends its answer on them and often writes neither
//! (measured, in the ADR). The program of an automation gets its tests after its first try; the build of an app is refused while
//! a tool of its has none. Everywhere else (the workshop, a repository, a computer) the assistant is asked for them, and nothing can
//! check that it did.

use bragnan_automations::tested::Tested;
use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use uuid::Uuid;

use crate::tools::{Registry, automation_scripts, computer, github, workshop};

/// Its switch in `contracts/features.json`.
pub const FEATURE: &str = "tested_code";

/// Times the assistant corrects code whose tests fail before it says so.
const MOST_REPAIRS: usize = 3;

/// The tools that write code that is kept, but for programs and apps, whose own tools ask for the tests. A calculation that is
/// thrown away (`run_code`) is none.
const WRITES: [&str; 5] = [
    workshop::RUN,
    workshop::RUN_ONLINE,
    github::COMMIT,
    computer::COMPUTER_CHANGE,
    computer::COMPUTER_CODE,
];

/// Whether this person's code comes with its tests.
pub async fn on(tx: &mut Tx, tools: &Registry) -> Result<bool, Error> {
    Ok(tools.switches().has(FEATURE) && bragnan_identity::profile::preferences(tx).await?.tested_code)
}

/// Whether the tests of a program that works are asked for in this request: not in a fast one, whose person is in a hurry.
pub async fn wanted(tx: &mut Tx, tools: &Registry, run: Uuid) -> Result<bool, Error> {
    let fast: bool = sqlx::query_scalar("SELECT fast FROM runs WHERE id = $1")
        .bind(run)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .unwrap_or(false);
    Ok(!fast && on(tx, tools).await?)
}

/// What the assistant is told while one of these tools is at hand.
pub fn guide<'a>(mut offered: impl Iterator<Item = &'a String>) -> Option<String> {
    offered.any(|n| WRITES.contains(&n.as_str())).then(|| {
        format!(
            "\nA script or a project you write or change to be kept is given with its tests. Write the code first; once it works, write \
             a few small tests of what the person asked, on what is easiest to get wrong, in the project's own test tool when it \
             has one, and run them. When one fails, correct the code, or the test if the test is wrong, {MOST_REPAIRS} times at \
             most. Then say in one sentence what was tested and what still fails: never say that code works when its tests did not \
             pass. To a coding agent, ask for the same. A calculation or a command used once needs none; the tools that write \
             programs of automations and apps tell you themselves when they want tests."
        )
    })
}

/// The program works and has no tests: what is asked for, with how its language writes them.
pub fn ask(language: &str) -> String {
    let how = if language == "node" {
        "In Node.js: `import { test, mock } from \"node:test\"`, `import assert from \"node:assert/strict\"`, `import { ... } from \
         \"./program.js\"`; in place of Bragnan's answers, `import bragnan from \"./bragnan.cjs\"` and `mock.method(bragnan, \"use\", \
         () => ({...}))`."
    } else {
        "In Python: `import program`, then functions named test_... with plain asserts; in place of Bragnan's answers, `from unittest \
         import mock` and `mock.patch(\"bragnan.use\", return_value={...})`."
    };
    format!(
        "\nIts tests are wanted now. Give them to {} as tests, written from what the person asked and not from what the program does: \
         at most eight short ones, on what is easiest to get wrong in this request, such as the first time, the next run with the \
         state of the one before, nothing there, a value missing, the limit itself, twice the same, a date across a month or a year. \
         They call the functions of the program, with what a site answered copied small. {how} What one shows wrong is corrected \
         with {}, {MOST_REPAIRS} times at most.",
        automation_scripts::TEST,
        automation_scripts::UPDATE
    )
}

/// How the tests of a program ended.
pub fn told(t: &Tested) -> String {
    if t.passed() {
        return format!("Its tests passed ({}).", t.ran);
    }
    let what = match (t.ran, t.failed.len()) {
        (0, _) => "no test ran".to_owned(),
        (ran, 0) => format!("{ran} ran, and the run itself failed"),
        (ran, n) => format!("{n} of {ran} failed: {}", t.failed.join(", ")),
    };
    format!(
        "Its tests did not pass ({what}). Correct the program with {}, or give right tests to {} if a test is wrong, {MOST_REPAIRS} \
         times at most, then tell the person what still fails.\nWhat they printed:\n{}",
        automation_scripts::UPDATE,
        automation_scripts::TEST,
        t.log
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn it_is_said_only_where_code_is_written() {
        let read = ["read_file", "run_code", "create_automation_script"].map(str::to_owned);
        assert!(guide(read.iter()).is_none());
        let write = ["read_file".to_owned(), "workshop_run".to_owned()];
        assert!(guide(write.iter()).unwrap().contains("3 times"));
    }

    #[test]
    fn what_failed_is_named() {
        let mut t = Tested {
            ran: 4,
            failed: vec!["test_first_run".into()],
            log: "AssertionError".into(),
        };
        let said = told(&t);
        assert!(said.contains("1 of 4 failed: test_first_run") && said.contains("AssertionError"));
        t.ran = 0;
        t.failed.clear();
        assert!(told(&t).contains("no test ran"));
    }
}
