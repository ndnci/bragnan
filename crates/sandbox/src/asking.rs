//! Programs that use Bragnan while they run (ADR-0290).
//!
//! The program calls a small module beside it (`bragnan`), which writes `out/ask-N.json` and waits for `in/answer-N.json`.
//! Whoever started the program reads the first and writes the second, through the driver of its session: the program has no network
//! to Bragnan, no key and no address. What it may ask is decided by who answers ([`Answers`]), never here.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::{Error, ErrorKind};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::client::SandboxSession;

/// What a program may ask in one run.
pub const MOST_CALLS: u32 = 200;
/// The longest answer it gets, in bytes.
pub const MOST_ANSWER: usize = 1024 * 1024;
/// How often its folder is looked at: at once after an answer, then less and less.
const SOON: Duration = Duration::from_millis(30);
const LATER: Duration = Duration::from_millis(400);

/// Beside the program, for the two languages.
pub(crate) const MODULES: [(&str, &str); 2] = [
    ("bragnan.py", include_str!("asking/bragnan.py")),
    ("bragnan.cjs", include_str!("asking/bragnan.cjs")),
];

/// The command of a plain session that runs one program.
pub(crate) fn driver() -> Vec<String> {
    [
        "python3",
        "-I",
        "-B",
        "-c",
        include_str!("asking/driver.py"),
        "/work",
    ]
    .map(str::to_owned)
    .into()
}

/// What a program asks for.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Ask {
    pub tool: String,
    #[serde(default)]
    pub args: Value,
}

/// Who answers a program. `Err` is a refusal, in words for the program and for who reads its history.
pub trait Answers: Send + Sync {
    fn answer<'a>(&'a self, ask: Ask) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;
}

/// Where the questions of one program arrive.
pub(crate) struct Desk<'a> {
    answers: &'a dyn Answers,
    answered: u32,
    pause: Duration,
}

impl<'a> Desk<'a> {
    pub fn new(answers: &'a dyn Answers) -> Self {
        Self {
            answers,
            answered: 0,
            pause: SOON,
        }
    }

    /// Answers the next question when there is one; waits a little otherwise.
    pub async fn look(&mut self, session: &SandboxSession) -> Result<(), Error> {
        let n = self.answered + 1;
        let asked = match session
            .driver("read", json!({ "path": format!("out/ask-{n}.json") }))
            .await
        {
            Ok(Some(r)) => r,
            // It ended: its state says how.
            Ok(None) => return Ok(()),
            // No question yet.
            Err(e) if e.kind == ErrorKind::Validation => {
                tokio::time::sleep(self.pause).await;
                self.pause = (self.pause * 2).min(LATER);
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        (self.answered, self.pause) = (n, SOON);
        let said = match self.of(&asked).await {
            Ok(v) => json!({ "result": v }).to_string(),
            Err(why) => json!({ "error": why }).to_string(),
        };
        let said = if said.len() > MOST_ANSWER {
            json!({ "error": "The answer is too long: ask for less at a time." }).to_string()
        } else {
            said
        };
        // The program waits for the second one, so it never reads half of the first.
        for (name, content) in [("json", said.as_str()), ("ready", "")] {
            let file = json!({ "path": format!("in/answer-{n}.{name}"), "content_base64": STANDARD.encode(content) });
            if session.driver("write", file).await?.is_none() {
                break;
            }
        }
        Ok(())
    }

    async fn of(&self, asked: &Value) -> Result<Value, String> {
        if self.answered > MOST_CALLS {
            return Err(format!("A run may use Bragnan {MOST_CALLS} times at most."));
        }
        let ask: Ask = asked["content_base64"]
            .as_str()
            .and_then(|b| STANDARD.decode(b).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("This is not something Bragnan can read: call it through the module bragnan.")?;
        self.answers.answer(ask).await
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::session::{MAX_ARG, SessionRequest, validate};

    #[test]
    fn its_driver_is_a_command_that_the_controller_takes() {
        let command = driver();
        assert!(command.iter().all(|a| a.len() <= MAX_ARG));
        let req: SessionRequest = serde_json::from_value(json!({ "command": command })).unwrap();
        assert!(validate(&req).is_ok());
    }

    /// The driver and both modules, on this computer: the program asks twice, and what is refused is an error it can catch.
    #[test]
    fn a_program_asks_and_reads_the_answers() {
        use std::io::{BufRead, BufReader, Write};
        let python = "import bragnan\nprint(bragnan.use('find_rows', table='Books')['rows'])\n\
                      try:\n    bragnan.use('delete_rows')\nexcept bragnan.Refused as e:\n    print('no:', e)\n";
        let node = "const bragnan = require('./bragnan.cjs');\nconsole.log(bragnan.use('find_rows', { table: 'Books' }).rows);\n\
                    try { bragnan.use('delete_rows'); } catch (e) { console.log('no:', e.message, e instanceof bragnan.Refused); }\n";
        for (program, file, code, last) in [
            ("python3", "main.py", python, "no: not declared"),
            ("node", "main.js", node, "no: not declared true"),
        ] {
            if std::process::Command::new(program)
                .arg("--version")
                .output()
                .is_err()
            {
                continue;
            }
            let dir = std::env::temp_dir().join(format!("bragnan-asking-{}", uuid::Uuid::now_v7()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut command = driver();
            *command.last_mut().unwrap() = dir.to_string_lossy().into_owned();
            let mut child = std::process::Command::new(&command[0])
                .args(&command[1..])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let mut into = child.stdin.take().unwrap();
            let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
            let mut say = |method: &str, params: Value| -> Value {
                writeln!(
                    into,
                    "{}",
                    json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
                )
                .unwrap();
                serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap()
            };
            let write = |path: String, content: &str| json!({ "path": path, "content_base64": STANDARD.encode(content) });
            say("write", write(file.into(), code));
            for (name, content) in MODULES {
                say("write", write(name.into(), content));
            }
            assert!(say("read", json!({ "path": "../../etc/hostname" }))["error"].is_object());
            say("start", json!({ "command": [program, file], "timeout_secs": 20 }));
            for (n, answer) in [
                (1, json!({ "result": { "rows": 3 } })),
                (2, json!({ "error": "not declared" })),
            ] {
                let asked = loop {
                    let r = say("read", json!({ "path": format!("out/ask-{n}.json") }));
                    if let Some(b) = r["result"]["content_base64"].as_str() {
                        break serde_json::from_slice::<Ask>(&STANDARD.decode(b).unwrap()).unwrap();
                    }
                    assert_eq!(
                        say("state", json!({ "wait_secs": 0.05 }))["result"]["running"],
                        true
                    );
                };
                assert_eq!(asked.tool, if n == 1 { "find_rows" } else { "delete_rows" });
                say("write", write(format!("in/answer-{n}.json"), &answer.to_string()));
                say("write", write(format!("in/answer-{n}.ready"), ""));
            }
            let done = say("state", json!({ "wait_secs": 20 }));
            assert_eq!(done["result"]["exit_code"], 0, "{done}");
            let said = done["result"]["stdout"].as_str().unwrap();
            assert_eq!(said.lines().collect::<Vec<_>>(), ["3", last]);
            drop(into);
            child.wait().unwrap();
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
