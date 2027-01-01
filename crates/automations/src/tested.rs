//! The tests written with a program (ADR-0294): a second file, in the test library that comes with the language, which calls the
//! functions of the program. They run beside it, before it is tried for real: no site, nothing of the person's, answers of their own
//! in place of Bragnan's.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_sandbox::{InputFile, Language, Outcome, RunRequest, RunResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::script::{TIMEOUT_SECS, log_of};

/// The file that says how they ended.
const TOLD: &str = "tests.json";
/// Names of failed tests that are kept.
const NAMED: usize = 20;

/// How the tests of a version ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AutomationScriptTests)]
pub struct Tested {
    /// How many ran.
    pub ran: u32,
    /// The names of those that failed.
    #[serde(default)]
    pub failed: Vec<String>,
    /// What they printed: why they failed.
    #[serde(default)]
    pub log: String,
}

impl Tested {
    /// None at all is not a pass.
    pub fn passed(&self) -> bool {
        self.ran > 0 && self.failed.is_empty()
    }
}

/// The run of the tests of a program.
pub fn request(language: &str, code: &str, tests: &str) -> RunRequest {
    let node = language == "node";
    let file = |name: &str, text: &str| InputFile {
        name: name.into(),
        content_base64: STANDARD.encode(text),
    };
    let files = if node {
        vec![
            file("program.js", code),
            file("program_test.js", tests),
            file("bragnan.cjs", include_str!("tested/bragnan.cjs")),
        ]
    } else {
        vec![
            file("program.py", code),
            file("program_test.py", tests),
            file("bragnan.py", include_str!("tested/bragnan.py")),
        ]
    };
    let empty = [file("state.json", "{}"), file("input.json", "{}")];
    RunRequest {
        language: if node { Language::Node } else { Language::Python },
        code: if node {
            include_str!("tested/run.cjs").into()
        } else {
            include_str!("tested/run.py").into()
        },
        files: files.into_iter().chain(empty).collect(),
        timeout_secs: Some(TIMEOUT_SECS),
        network: false,
        allow: None,
        out: None,
    }
}

/// How they ended. A run that did not get to its end has failed.
pub fn read(r: &RunResult) -> Tested {
    let told = r
        .files
        .iter()
        .find(|f| f.name == TOLD)
        .filter(|_| r.outcome == Outcome::Exited && r.exit_code == Some(0))
        .and_then(|f| f.content_base64.as_deref())
        .and_then(|b| STANDARD.decode(b).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| serde_json::from_value::<Tested>(v).ok());
    let mut t = told.unwrap_or_else(|| Tested {
        ran: 0,
        failed: vec![],
        log: String::new(),
    });
    t.failed.truncate(NAMED);
    t.log = log_of(r);
    t
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use bragnan_sandbox::OutputFile;
    use serde_json::json;

    fn ended(exit: i32, told: Option<Value>) -> RunResult {
        RunResult {
            outcome: Outcome::Exited,
            exit_code: Some(exit),
            stdout: String::new(),
            stderr: "AssertionError: 1 != 2".into(),
            files: told
                .into_iter()
                .map(|v| OutputFile {
                    name: TOLD.into(),
                    size: 1,
                    content_base64: Some(STANDARD.encode(v.to_string())),
                })
                .collect(),
            stdout_truncated: false,
            stderr_truncated: false,
            duration_ms: 1,
            isolation: "test".into(),
            network: vec![],
        }
    }

    #[test]
    fn they_pass_only_when_some_ran_to_the_end() {
        assert!(read(&ended(0, Some(json!({ "ran": 3, "failed": [] })))).passed());
        let bad = read(&ended(0, Some(json!({ "ran": 3, "failed": ["dry"] }))));
        assert!(!bad.passed() && bad.log.contains("1 != 2"));
        assert!(!read(&ended(0, Some(json!({ "ran": 0, "failed": [] })))).passed());
        assert!(!read(&ended(0, None)).passed());
        // It was stopped after it said so.
        assert!(!read(&ended(1, Some(json!({ "ran": 3, "failed": [] })))).passed());
    }

    /// The real languages, when this computer has them.
    #[test]
    fn the_tests_of_a_program_run_beside_it() {
        let python = (
            "import bragnan\ndef names():\n    return [r['name'] for r in bragnan.use('find_rows', table='Books')['rows']]\n\
             if __name__ == '__main__':\n    raise SystemExit('it ran')\n",
            "import unittest\nfrom unittest import mock\nimport program\nclass Names(unittest.TestCase):\n    def test_names(self):\n\
             \x20       with mock.patch('bragnan.use', return_value={'rows': [{'name': 'Dune'}]}):\n\
             \x20           self.assertEqual(program.names(), ['Dune'])\n    def test_nobody_answers(self):\n\
             \x20       self.assertEqual(program.names(), [])\n",
        );
        let node = (
            "import bragnan from './bragnan.cjs';\nexport const names = () => bragnan.use('find_rows', {}).rows.map((r) => r.name);\n\
             if (process.argv[1] === import.meta.filename) throw new Error('it ran');\n",
            "import { test, mock } from 'node:test';\nimport assert from 'node:assert/strict';\nimport bragnan from './bragnan.cjs';\n\
             import { names } from './program.js';\ntest('nobody answers', () => assert.deepEqual(names(), []));\n\
             test('names', () => { mock.method(bragnan, 'use', () => ({ rows: [{ name: 'Dune' }] })); \
             assert.deepEqual(names(), ['Dune']); });\n",
        );
        for (language, program, main, (code, tests)) in [
            ("python", "python3", "main.py", python),
            ("node", "node", "main.js", node),
        ] {
            let there = std::process::Command::new(program).arg("--version").output();
            if there.is_err() {
                continue;
            }
            let dir = std::env::temp_dir().join(format!("bragnan-tested-{}", uuid::Uuid::now_v7()));
            std::fs::create_dir_all(dir.join("in")).unwrap();
            let req = request(language, code, tests);
            std::fs::write(dir.join(main), &req.code).unwrap();
            for f in &req.files {
                let bytes = STANDARD.decode(&f.content_base64).unwrap();
                std::fs::write(dir.join("in").join(&f.name), bytes).unwrap();
            }
            let done = std::process::Command::new(program)
                .arg(main)
                .current_dir(&dir)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&done.stderr).into_owned();
            assert!(done.status.success(), "{language}: {said}");
            let told: Tested =
                serde_json::from_slice(&std::fs::read(dir.join("out").join(TOLD)).unwrap()).unwrap();
            std::fs::remove_dir_all(&dir).unwrap();
            assert_eq!((told.ran, told.failed.len()), (2, 1), "{language}: {said}");
            assert!(told.failed[0].contains("nobody"), "{language}: {told:?}");
            assert!(
                said.contains("no test answers for find_rows"),
                "{language}: {said}"
            );
        }
    }
}
