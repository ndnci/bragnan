//! A coding agent of the person, given a piece of work (ADR-0213). It is started without a shell and spoken to on its input
//! and its output, in the version 1 of the Agent Client Protocol: one message of JSON by line.
//!
//! What it asks before it does something is answered here: reading and changing files of its folder is what the person
//! accepted; a command, an address or a file elsewhere is asked on this computer. An agent that does not ask is not held:
//! it runs as its person does, and that is said when it is allowed.

use std::collections::{HashMap, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::process::ChildStdin;
use tokio::sync::mpsc;

use crate::agents::{self, is_its_program};
use crate::answer::{Ended, Failed, Planned, Worked};
use crate::files;
use crate::reach::{Reach, real, under};
use crate::rights::CodingAgent;
use crate::run::{Whole, alone};
use crate::said::{Said, on_a_line, path as shown, seen};

/// What this program speaks.
const VERSION: u64 = 1;
/// To start and to open a session.
const BEGINS: Duration = Duration::from_secs(90);
/// To end by itself what it was asked to stop.
const LEAVES: Duration = Duration::from_secs(4);
/// The longest message: a file it changed may be whole in it.
const MESSAGE: u64 = 32 * 1024 * 1024;
/// What is kept of what it writes, in bytes: the end, where it says what it did.
const SAID: usize = 40_000;
/// The most lines of each list, and the longest line.
const LISTED: usize = 200;
const LINE: usize = 400;
/// The longest command that is put to the person: one that cannot be read whole is refused.
const COMMAND: usize = 7000;
/// The things it does that are followed at the same time.
const CALLS: usize = 5000;
/// The lines one work writes in the journal: it cannot push out what was done before it.
const JOURNAL: usize = 200;

pub struct Job<'a> {
    pub agent: &'a CodingAgent,
    pub folder: &'a Path,
    pub task: &'a str,
    /// It may start commands without a question: never once the request read something from outside.
    pub commands: bool,
    pub time: Duration,
}

/// Gives the work and follows it to its end. `asks` puts one thing to the person: `None` when nobody answered. `told` is
/// given what was asked and what became of it, for the journal.
pub async fn work<F>(
    reach: &Reach,
    job: Job<'_>,
    asks: impl Fn(Said) -> F + Send + Sync,
    told: impl Fn(&str, &str) + Send + Sync,
    stopped: impl Future,
) -> Result<Worked, Failed>
where
    F: Future<Output = Option<bool>> + Send,
{
    let known = agents::known(&job.agent.id).ok_or(Failed::NotAllowed)?;
    let program = &job.agent.path;
    if !is_its_program(known, program) {
        return Err(Failed::Missing);
    }
    let folder = files::start_in(reach, job.folder)?;
    let own = known.variables.iter();
    let mut command = alone(program, &folder);
    command
        .args(known.args)
        .envs(own.filter_map(|name| Some((name, std::env::var_os(name)?))))
        .envs(known.set.iter().copied())
        .envs(beside(program))
        .stdin(Stdio::piped());
    let mut child = command.spawn()?;
    let whole = Whole::of(&child)?;
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(Failed::Protocol);
    };
    let (heard, lines) = mpsc::channel(64);
    let hears = tokio::spawn(hear(stdout, heard));
    let wrong = tokio::spawn(end_of(stderr));
    let mut talk = Talk {
        reach,
        name: known.name,
        mode: known.mode,
        folder,
        commands: job.commands,
        asks,
        told,
        lines_told: 0,
        stdin,
        lines,
        last: 0,
        session: String::new(),
        calls: HashMap::new(),
        waiting: VecDeque::new(),
        asked: None,
        nobody: false,
        writes: false,
        worked: Worked::default(),
    };
    let ended = tokio::select! {
        done = talk.whole(job.task) => done.map(|()| Ended::ByItself),
        () = tokio::time::sleep(job.time) => Ok(Ended::Time),
        _ = stopped => Ok(Ended::Stopped),
    };
    if matches!(ended, Ok(Ended::Time | Ended::Stopped)) {
        // Asked first: what it was writing stays whole.
        tokio::time::timeout(LEAVES, talk.cancel()).await.ok();
    }
    let worked = talk.over();
    // And all it started, whatever it answered.
    whole.end();
    child.start_kill().ok();
    child.wait().await.ok();
    hears.abort();
    let wrong = tokio::time::timeout(Duration::from_secs(2), wrong).await;
    match ended {
        Ok(ended) => Ok(Worked { ended, ..worked }),
        // Something was done before it failed: that is told, with why it stopped.
        Err(why) if worked.began() => Ok(Worked {
            stop: Some("error".to_owned()),
            said: format!("{}\n\n{why}", worked.said).trim().to_owned(),
            ..worked
        }),
        Err(Failed::System { said }) => {
            let wrong = wrong.ok().and_then(Result::ok).unwrap_or_default();
            Err(self::said(
                format!("{said} {}", on_a_line(wrong.trim())).trim_end(),
            ))
        }
        Err(why) => Err(why),
    }
}

impl Worked {
    fn began(&self) -> bool {
        !(self.said.is_empty() && self.changed.is_empty() && self.did.is_empty())
    }
}

/// The folder of its program comes first where programs are looked for: one written in JavaScript finds its Node.js there.
fn beside(program: &Path) -> Option<(&'static str, std::ffi::OsString)> {
    let named = std::env::var_os("PATH").unwrap_or_default();
    let own = program.parent().map(Path::to_owned);
    let all = own.into_iter().chain(std::env::split_paths(&named));
    Some(("PATH", std::env::join_paths(all).ok()?))
}

/// Its messages, one by line. What is not one is left aside: some programs greet first.
async fn hear(from: impl AsyncRead + Unpin, to: mpsc::Sender<Value>) {
    let mut from = BufReader::new(from);
    loop {
        let mut line = Vec::new();
        match (&mut from).take(MESSAGE).read_until(b'\n', &mut line).await {
            Ok(1..) if line.ends_with(b"\n") || (line.len() as u64) < MESSAGE => {}
            _ => return,
        }
        if let Ok(message) = serde_json::from_slice::<Value>(&line)
            && message.is_object()
            && to.send(message).await.is_err()
        {
            return;
        }
    }
}

/// The end of what it writes beside the protocol: why it did not start.
async fn end_of(mut from: impl AsyncRead + Unpin) -> String {
    let (mut kept, mut part) = (Vec::new(), [0_u8; 4096]);
    while let Ok(n @ 1..) = from.read(&mut part).await {
        kept.extend_from_slice(&part[..n]);
        let skip = kept.len().saturating_sub(600);
        kept.drain(..skip);
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// Something it does, as its messages told it so far.
#[derive(Debug, Clone, Default)]
struct Call {
    title: String,
    kind: String,
    paths: Vec<PathBuf>,
    command: Option<String>,
    counted: bool,
}

impl Call {
    fn hear(&mut self, said: &Value) {
        if let Some(title) = said["title"].as_str() {
            title.clone_into(&mut self.title);
        }
        if let Some(kind) = said["kind"].as_str() {
            kind.clone_into(&mut self.kind);
        }
        match &said["rawInput"]["command"] {
            Value::String(command) => self.command = Some(command.clone()),
            Value::Array(parts) => {
                let parts: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
                self.command = Some(parts.join(" "));
            }
            _ => {}
        }
        let places = said["locations"].as_array().into_iter().flatten();
        let changes = said["content"].as_array().into_iter().flatten();
        for one in places.chain(changes.filter(|c| c["type"] == "diff")) {
            if let Some(path) = one["path"].as_str().map(PathBuf::from)
                && !self.paths.contains(&path)
            {
                self.paths.push(path);
            }
        }
    }

    fn changes(&self) -> bool {
        matches!(self.kind.as_str(), "edit" | "delete" | "move")
    }

    /// One line for what it does.
    fn line(&self) -> String {
        match &self.command {
            Some(command) if self.kind == "execute" => short(command),
            _ => short(&self.title),
        }
    }
}

fn short(text: &str) -> String {
    let line = on_a_line(text.trim());
    match line.char_indices().nth(LINE) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// What it asks before it goes on.
struct Asks {
    /// Of its message, given back with the answer.
    id: Value,
    call: Call,
    /// The answers it offers for this time only. "Always" is never chosen: it would decide alone what that covers.
    yes: Option<String>,
    no: Option<String>,
}

enum Judged {
    Yes,
    No,
    Ask(Box<Said>),
}

struct Talk<'a, A, T, F> {
    reach: &'a Reach,
    name: &'static str,
    mode: Option<&'static str>,
    folder: PathBuf,
    commands: bool,
    asks: A,
    told: T,
    lines_told: usize,
    stdin: ChildStdin,
    lines: mpsc::Receiver<Value>,
    /// The number of the last request made to it.
    last: u64,
    session: String,
    calls: HashMap<String, Call>,
    waiting: VecDeque<Asks>,
    /// What is on the screen of the person now.
    asked: Option<(Asks, Pin<Box<F>>)>,
    /// Nobody answered once: nobody is asked any more.
    nobody: bool,
    /// Its last message goes on.
    writes: bool,
    worked: Worked,
}

/// The answer of the person, when something is asked.
async fn answer<F: Future<Output = Option<bool>>>(asked: &mut Option<(Asks, Pin<Box<F>>)>) -> Option<bool> {
    match asked {
        Some((_, question)) => question.as_mut().await,
        None => std::future::pending().await,
    }
}

impl<A, T, F> Talk<'_, A, T, F>
where
    A: Fn(Said) -> F + Send + Sync,
    T: Fn(&str, &str) + Send + Sync,
    F: Future<Output = Option<bool>> + Send,
{
    async fn whole(&mut self, task: &str) -> Result<(), Failed> {
        tokio::time::timeout(BEGINS, self.begins())
            .await
            .map_err(|_| said("the coding agent did not start in time"))??;
        let text = format!(
            "{task}\n\nYou were given this work through Bragnan, for the person whose computer this is. Stay in {}. \
             Nobody reads you before you are done: decide what is reasonable instead of asking a question. End with \
             what you did, what you checked, and what you did not do.",
            self.folder.display()
        );
        let prompt = json!({ "sessionId": self.session, "prompt": [{ "type": "text", "text": text }] });
        let done = self.call("session/prompt", prompt).await?;
        self.worked.stop = done["stopReason"].as_str().map(short);
        Ok(())
    }

    async fn begins(&mut self) -> Result<(), Failed> {
        let hello = json!({
            "protocolVersion": VERSION,
            // Neither its files nor its commands go through here: it has them already.
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
            "clientInfo": { "name": "bragnan", "title": "Bragnan", "version": env!("CARGO_PKG_VERSION") },
        });
        let hello = self.call("initialize", hello).await?;
        if hello["protocolVersion"] != VERSION {
            return Err(Failed::Protocol);
        }
        let who = &hello["agentInfo"];
        let name = who["title"].as_str().or_else(|| who["name"].as_str());
        let version = who["version"].as_str().unwrap_or_default();
        self.worked.agent = short(&format!("{} {version}", name.unwrap_or(self.name)));
        let made = json!({ "cwd": self.folder, "mcpServers": [] });
        let made = self.call("session/new", made).await?;
        made["sessionId"]
            .as_str()
            .ok_or(Failed::Protocol)?
            .clone_into(&mut self.session);
        let modes = &made["modes"];
        let has = |mode: &str| {
            let all = modes["availableModes"].as_array();
            all.is_some_and(|all| all.iter().any(|m| m["id"] == mode))
        };
        if let Some(mode) = self.mode
            && modes["currentModeId"] != mode
            && has(mode)
        {
            let mode = json!({ "sessionId": self.session, "modeId": mode });
            self.call("session/set_mode", mode).await?;
        }
        Ok(())
    }

    async fn send(&mut self, message: Value) -> Result<(), Failed> {
        let mut line = message.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await.map_err(|_| gone())?;
        self.stdin.flush().await.map_err(|_| gone())
    }

    /// Asks it something, and does what it asks meanwhile.
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, Failed> {
        self.last += 1;
        let id = self.last;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await?;
        loop {
            tokio::select! {
                heard = self.lines.recv() => {
                    let mut message = heard.ok_or_else(gone)?;
                    if message["method"].is_null() && message["id"] == id {
                        return match &message["error"] {
                            Value::Null => Ok(message["result"].take()),
                            error if error["code"] == -32000 => Err(Failed::SignedOut),
                            error => Err(said(&short(error["message"].as_str().unwrap_or("it failed")))),
                        };
                    }
                    self.hear(message).await?;
                }
                yes = answer(&mut self.asked) => self.answered(yes).await?,
            }
        }
    }

    async fn hear(&mut self, mut message: Value) -> Result<(), Failed> {
        let id = message["id"].take();
        match message["method"].as_str() {
            Some("session/update") => self.update(&message["params"]["update"]),
            Some("session/request_permission") if !id.is_null() => {
                let params = &message["params"];
                let told = &params["toolCall"];
                let known = self.calls.get(told["toolCallId"].as_str().unwrap_or_default());
                let mut call = known.cloned().unwrap_or_default();
                call.hear(told);
                let option = |kind: &str| {
                    let mut all = params["options"].as_array().into_iter().flatten();
                    let one = all.find(|o| o["kind"] == kind)?;
                    one["optionId"].as_str().map(str::to_owned)
                };
                let (yes, no) = (option("allow_once"), option("reject_once"));
                self.waiting.push_back(Asks { id, call, yes, no });
                self.go_on().await?;
            }
            // It was told that this cannot be done here.
            Some(_) if !id.is_null() => {
                let error = json!({ "code": -32601, "message": "not supported" });
                self.send(json!({ "jsonrpc": "2.0", "id": id, "error": error }))
                    .await?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Answers what can be answered alone, and asks the person the first that cannot.
    async fn go_on(&mut self) -> Result<(), Failed> {
        while self.asked.is_none()
            && let Some(asks) = self.waiting.pop_front()
        {
            let judged = match asks.yes {
                Some(_) => self.judge(&asks.call),
                None => Judged::No,
            };
            match judged {
                Judged::Yes => {
                    if asks.call.kind == "execute" {
                        self.tell(&asks.call, "allowed");
                    }
                    self.reply(asks, true).await?;
                }
                Judged::Ask(question) if !self.nobody => {
                    self.asked = Some((asks, Box::pin((self.asks)(*question))));
                }
                Judged::Ask(_) | Judged::No => {
                    self.refuse(&asks.call);
                    self.reply(asks, false).await?;
                }
            }
        }
        Ok(())
    }

    async fn answered(&mut self, yes: Option<bool>) -> Result<(), Failed> {
        let Some((asks, _)) = self.asked.take() else {
            return Ok(());
        };
        self.nobody = yes.is_none();
        let yes = yes.unwrap_or(false);
        if yes {
            self.tell(&asks.call, "allowed");
        } else {
            self.refuse(&asks.call);
        }
        self.reply(asks, yes).await?;
        self.go_on().await
    }

    async fn reply(&mut self, asks: Asks, yes: bool) -> Result<(), Failed> {
        let outcome = match if yes { asks.yes } else { asks.no } {
            Some(option) => json!({ "outcome": "selected", "optionId": option }),
            None => json!({ "outcome": "cancelled" }),
        };
        self.send(json!({ "jsonrpc": "2.0", "id": asks.id, "result": { "outcome": outcome } }))
            .await
    }

    fn refuse(&mut self, call: &Call) {
        self.tell(call, "refused here");
        if self.worked.refused.len() < LISTED {
            self.worked.refused.push(call.line());
        }
    }

    fn tell(&mut self, call: &Call, outcome: &str) {
        self.lines_told += 1;
        if self.lines_told <= JOURNAL {
            (self.told)(&call.line(), outcome);
        }
    }

    fn judge(&self, call: &Call) -> Judged {
        let all = |write| call.paths.iter().all(|p| self.inside(p, write));
        let kind = match call.kind.as_str() {
            "read" | "search" | "think" if all(false) => return Judged::Yes,
            "edit" | "delete" | "move" if !call.paths.is_empty() && all(true) => return Judged::Yes,
            "execute" if self.commands => return Judged::Yes,
            "execute" => "step_run",
            "edit" | "delete" | "move" => "step_change",
            "read" | "search" => "step_read",
            "fetch" => "step_fetch",
            _ => "step_other",
        };
        let about = call.command.as_ref().unwrap_or(&call.title);
        if about.trim().is_empty() || about.chars().count() > COMMAND || call.paths.len() > LISTED {
            return Judged::No;
        }
        Judged::Ask(Box::new(Said {
            kind,
            agent: Some(self.name.to_owned()),
            paths: call.paths.iter().map(|p| shown(p)).collect(),
            starts_in: Some(shown(&self.folder)),
            lines: Some(about.lines().count()),
            text: Some(seen(about)),
            ..Said::default()
        }))
    }

    /// Whether a file is in the folder of the work, where it really is on the disk, and one that Bragnan could read or
    /// change itself.
    fn inside(&self, path: &Path, write: bool) -> bool {
        let path = self.folder.join(path);
        if path.components().any(|c| c == Component::ParentDir) {
            return false;
        }
        // A file to make is where its folder is.
        let Some(there) = path.ancestors().find(|p| p.symlink_metadata().is_ok()) else {
            return false;
        };
        let (Ok(place), Ok(rest)) = (real(there), path.strip_prefix(there)) else {
            return false;
        };
        let whole = match rest.as_os_str().is_empty() {
            true => place,
            false => place.join(rest),
        };
        let folder = self.reach.rights.folder_of(&whole);
        under(&whole, &self.folder) && folder.is_some_and(|f| self.reach.check(f, &whole, write).is_ok())
    }

    fn update(&mut self, said: &Value) {
        match said["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => {
                if let Some(text) = said["content"]["text"].as_str() {
                    self.writes(text);
                }
            }
            Some("tool_call" | "tool_call_update") => {
                self.writes = false;
                self.does(said);
            }
            Some("plan") => {
                let entries = said["entries"].as_array().into_iter().flatten();
                self.worked.plan = entries
                    .take(LISTED)
                    .map(|e| Planned {
                        what: short(e["content"].as_str().unwrap_or_default()),
                        state: short(e["status"].as_str().unwrap_or("pending")),
                    })
                    .collect();
            }
            Some("usage_update") => {
                let cost = &said["cost"];
                if let (Some(amount), Some(currency)) = (cost["amount"].as_f64(), cost["currency"].as_str()) {
                    self.worked.cost = Some(short(&format!("{amount:.4} {currency}")));
                }
            }
            _ => {}
        }
    }

    fn writes(&mut self, text: &str) {
        let kept = &mut self.worked.said;
        if !self.writes && !kept.is_empty() {
            kept.push_str("\n\n");
        }
        self.writes = true;
        kept.push_str(&seen(text));
        if kept.len() > 2 * SAID {
            end(kept);
            self.worked.cut = true;
        }
    }

    fn does(&mut self, said: &Value) {
        let Some(id) = said["toolCallId"].as_str() else {
            return;
        };
        if self.calls.len() >= CALLS && !self.calls.contains_key(id) {
            return;
        }
        let call = self.calls.entry(id.to_owned()).or_default();
        call.hear(said);
        if said["status"] != "completed" || std::mem::replace(&mut call.counted, true) {
            return;
        }
        let worked = &mut self.worked;
        if call.changes() {
            for path in &call.paths {
                let path = self.folder.join(path);
                if worked.changed.len() < LISTED && !worked.changed.contains(&path) {
                    worked.changed.push(path);
                }
            }
        } else if !matches!(call.kind.as_str(), "read" | "search" | "think") && worked.did.len() < LISTED {
            worked.did.push(call.line());
        }
    }

    /// Asks it to stop, and hears it until it did.
    async fn cancel(&mut self) -> Result<(), Failed> {
        if self.session.is_empty() {
            return Ok(());
        }
        let session = json!({ "sessionId": self.session });
        self.send(json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": session }))
            .await?;
        // Nothing is asked any more: what waits is told so.
        let asked = self.asked.take().map(|(asks, _)| asks);
        let waits: Vec<Value> = asked
            .into_iter()
            .chain(self.waiting.drain(..))
            .map(|a| a.id)
            .collect();
        for id in waits {
            self.let_go(id).await?;
        }
        while let Some(mut message) = self.lines.recv().await {
            match message["method"].as_str() {
                Some("session/update") => self.update(&message["params"]["update"]),
                Some("session/request_permission") => self.let_go(message["id"].take()).await?,
                None if message["id"] == self.last => break,
                _ => {}
            }
        }
        Ok(())
    }

    async fn let_go(&mut self, id: Value) -> Result<(), Failed> {
        let outcome = json!({ "outcome": { "outcome": "cancelled" } });
        self.send(json!({ "jsonrpc": "2.0", "id": id, "result": outcome }))
            .await
    }

    fn over(self) -> Worked {
        let mut worked = self.worked;
        if worked.agent.is_empty() {
            self.name.clone_into(&mut worked.agent);
        }
        worked.cut |= worked.said.len() > SAID;
        end(&mut worked.said);
        worked
    }
}

/// Keeps the end of a text, from the beginning of a character.
fn end(text: &mut String) {
    let mut from = text.len().saturating_sub(SAID);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    text.drain(..from);
}

fn said(why: &str) -> Failed {
    Failed::System { said: why.to_owned() }
}

fn gone() -> Failed {
    said("the coding agent ended before it was done.")
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::Mutex;
    use std::time::Instant;

    use super::*;
    use crate::rights::{Ask, Rights};

    /// What the script of an agent begins with: it answers the two first questions, and reads the third.
    const HELLO: &str = r#"#!/bin/sh
say() { printf '%s\n' "$1"; }
update() { say "{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"s1\",\"update\":$1}}"; }
asks() { say "{\"jsonrpc\":\"2.0\",\"id\":\"p$1\",\"method\":\"session/request_permission\",\"params\":{\"sessionId\":\"s1\",\"toolCall\":$2,\"options\":[{\"optionId\":\"always\",\"name\":\"Always\",\"kind\":\"allow_always\"},{\"optionId\":\"yes\",\"name\":\"Once\",\"kind\":\"allow_once\"},{\"optionId\":\"no\",\"name\":\"No\",\"kind\":\"reject_once\"}]}}"; read -r answer; printf '%s\n' "$answer" >> "$PWD/answers"; }
echo "Welcome to the agent"
read -r line; printf '%s\n' "$line" > "$PWD/hello"
say '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{},"agentInfo":{"name":"fake","title":"Fake","version":"9.1"},"authMethods":[]}}'
read -r line
"#;
    const SESSION: &str = r#"say '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
read -r line; printf '%s\n' "$line" > "$PWD/prompt"
"#;

    struct Lab {
        folder: PathBuf,
        site: PathBuf,
        reach: Reach,
        agent: CodingAgent,
        told: Mutex<Vec<(String, String)>>,
        asked: Mutex<Vec<Said>>,
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.folder).ok();
        }
    }

    fn lab(script: &str) -> Lab {
        let folder = crate::tests::folder("code").canonicalize().unwrap();
        let site = folder.join("site");
        fs::create_dir_all(&site).unwrap();
        let program = folder.join("claude-agent-acp");
        fs::write(&program, format!("{HELLO}{script}")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let mut rights = Rights::default();
        rights.allow_folder(&site, true, Ask::App).unwrap();
        rights
            .allow_agent("claude", Some(&program), false, Ask::App)
            .unwrap();
        let agent = rights.agents[0].clone();
        Lab {
            reach: Reach::on(rights, &folder.join("bragnan/computer"), None, vec![]),
            folder,
            site,
            agent,
            told: Mutex::default(),
            asked: Mutex::default(),
        }
    }

    impl Lab {
        async fn work(&self, says: Option<bool>, commands: bool, time: Duration) -> Result<Worked, Failed> {
            let job = Job {
                agent: &self.agent,
                folder: &self.site,
                task: "Add a page.",
                commands,
                time,
            };
            let asks = |said| {
                self.asked.lock().unwrap().push(said);
                async move { says }
            };
            let told = |line: &str, outcome: &str| {
                self.told.lock().unwrap().push((line.into(), outcome.into()));
            };
            work(&self.reach, job, asks, told, std::future::pending::<()>()).await
        }

        fn answers(&self) -> Vec<String> {
            let all = fs::read_to_string(self.site.join("answers")).unwrap_or_default();
            all.lines()
                .map(|l| {
                    let answer: Value = serde_json::from_str(l).unwrap();
                    let outcome = &answer["result"]["outcome"];
                    let option = outcome["optionId"]
                        .as_str()
                        .or_else(|| outcome["outcome"].as_str());
                    option.unwrap().to_owned()
                })
                .collect()
        }
    }

    const MINUTE: Duration = Duration::from_secs(60);
    const DONE: &str =
        "say '{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"stopReason\":\"end_turn\"}}'\nsleep 30\n";

    #[tokio::test]
    async fn a_work_is_given_followed_and_told() {
        let lab = lab(&format!(
            r#"{SESSION}
update '{{"sessionUpdate":"plan","entries":[{{"content":"Write it","priority":"high","status":"completed"}}]}}'
update '{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"I will "}}}}'
update '{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"write."}}}}'
update "{{\"sessionUpdate\":\"tool_call\",\"toolCallId\":\"c1\",\"title\":\"Write page.html\",\"kind\":\"edit\",\"status\":\"pending\",\"locations\":[{{\"path\":\"$PWD/page.html\"}}]}}"
asks 1 '{{"toolCallId":"c1"}}'
echo page > page.html
update '{{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed"}}'
update '{{"sessionUpdate":"usage_update","used":1,"size":2,"cost":{{"amount":0.045,"currency":"USD"}}}}'
update '{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"Done."}}}}'
{DONE}"#
        ));
        let began = Instant::now();
        let worked = lab.work(None, false, MINUTE).await.unwrap();
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "it is ended once it is done"
        );
        assert_eq!(worked.agent, "Fake 9.1");
        assert_eq!(worked.said, "I will write.\n\nDone.");
        assert_eq!(worked.changed, [lab.site.join("page.html")]);
        assert_eq!(worked.cost.as_deref(), Some("0.0450 USD"));
        assert_eq!(
            (worked.stop.as_deref(), worked.ended),
            (Some("end_turn"), Ended::ByItself)
        );
        assert_eq!(worked.plan[0].state, "completed");
        assert_eq!(lab.answers(), ["yes"], "for this time only, and nobody was asked");
        assert!(lab.asked.lock().unwrap().is_empty());
        let prompt = fs::read_to_string(lab.site.join("prompt")).unwrap();
        assert!(
            prompt.contains("Add a page.") && prompt.contains("\"sessionId\":\"s1\""),
            "{prompt}"
        );
        let hello = fs::read_to_string(lab.site.join("hello")).unwrap();
        assert!(hello.contains("\"terminal\":false"), "{hello}");
    }

    /// Four things it asks: a command, a file elsewhere, one it may not change, and an address.
    fn four() -> String {
        format!(
            r#"{SESSION}
asks 1 '{{"toolCallId":"c1","title":"Run the tests","kind":"execute","rawInput":{{"command":"npm test"}}}}'
asks 2 '{{"toolCallId":"c2","title":"Read a file","kind":"read","locations":[{{"path":"/etc/hostname"}}]}}'
asks 3 '{{"toolCallId":"c3","title":"Change its settings","kind":"edit","locations":[{{"path":".claude/settings.json"}}]}}'
asks 4 '{{"toolCallId":"c4","title":"Open example.com","kind":"fetch"}}'
{DONE}"#
        )
    }

    #[tokio::test]
    async fn what_leaves_its_folder_is_asked_on_this_computer() {
        let lab = lab(&four());
        let worked = lab.work(Some(true), false, MINUTE).await.unwrap();
        assert_eq!(lab.answers(), ["yes"; 4]);
        assert!(worked.refused.is_empty());
        let asked = lab.asked.lock().unwrap();
        let kinds: Vec<&str> = asked.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, ["step_run", "step_read", "step_change", "step_fetch"]);
        assert_eq!(asked[0].text.as_deref(), Some("npm test"));
        assert_eq!(asked[0].agent.as_deref(), Some("Claude Code"));
        assert_eq!(lab.told.lock().unwrap()[0], ("npm test".into(), "allowed".into()));
    }

    #[tokio::test]
    async fn without_an_answer_nobody_is_asked_again() {
        let lab = lab(&four());
        let worked = lab.work(None, false, MINUTE).await.unwrap();
        assert_eq!(lab.answers(), ["no"; 4]);
        assert_eq!(lab.asked.lock().unwrap().len(), 1);
        assert_eq!(worked.refused[..2], ["npm test", "Read a file"]);
    }

    #[tokio::test]
    async fn commands_can_be_allowed_beforehand_and_nothing_else_with_them() {
        let lab = lab(&four());
        lab.work(Some(false), true, MINUTE).await.unwrap();
        assert_eq!(lab.answers(), ["yes", "no", "no", "no"]);
        assert_eq!(lab.asked.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn one_that_only_offers_always_gets_no_answer_of_that_kind() {
        let lab = lab(&format!(
            r#"{SESSION}
say '{{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{{"sessionId":"s1","toolCall":{{"toolCallId":"c1","title":"Go","kind":"think"}},"options":[{{"optionId":"always","name":"Always","kind":"allow_always"}}]}}}}'
read -r answer; printf '%s\n' "$answer" >> "$PWD/answers"
{DONE}"#
        ));
        lab.work(Some(true), true, MINUTE).await.unwrap();
        assert_eq!(lab.answers(), ["cancelled"]);
    }

    #[tokio::test]
    async fn it_is_told_when_it_is_not_signed_in_or_does_not_start() {
        let out = lab(
            "say '{\"jsonrpc\":\"2.0\",\"id\":2,\"error\":{\"code\":-32000,\"message\":\"Authentication required\"}}'\n",
        );
        assert_eq!(out.work(None, false, MINUTE).await, Err(Failed::SignedOut));
        let broken = lab("echo 'no settings here' >&2; exit 3\n");
        let Err(Failed::System { said }) = broken.work(None, false, MINUTE).await else {
            panic!()
        };
        assert!(said.contains("no settings here"), "{said}");
    }

    #[tokio::test]
    async fn too_long_it_is_asked_to_stop_then_ended_with_all_it_started() {
        let lab = lab(&format!(
            r#"{SESSION}
update '{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"Half of it."}}}}'
(sleep 3; echo late > late) &
read -r line; printf '%s\n' "$line" > "$PWD/cancel"
say '{{"jsonrpc":"2.0","id":3,"result":{{"stopReason":"cancelled"}}}}'
sleep 30
"#
        ));
        let worked = lab.work(None, false, Duration::from_millis(1500)).await.unwrap();
        assert_eq!((worked.ended, worked.said.as_str()), (Ended::Time, "Half of it."));
        let cancel = fs::read_to_string(lab.site.join("cancel")).unwrap();
        assert!(cancel.contains("session/cancel"), "{cancel}");
        tokio::time::sleep(Duration::from_millis(3200)).await;
        assert!(!lab.site.join("late").exists(), "a program it started went on");
    }

    #[tokio::test]
    async fn what_was_done_before_it_failed_is_told() {
        let lab = lab(&format!(
            r#"{SESSION}
update '{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"Half of it."}}}}'
say '{{"jsonrpc":"2.0","id":3,"error":{{"code":-32603,"message":"Out of quota"}}}}'
"#
        ));
        let worked = lab.work(None, false, MINUTE).await.unwrap();
        assert_eq!(worked.stop.as_deref(), Some("error"));
        assert_eq!(worked.said, "Half of it.\n\nOut of quota");
    }

    #[tokio::test]
    async fn a_link_that_leaves_the_folder_is_not_inside_it() {
        let lab = lab(&format!(
            r#"{SESSION}
ln -s /etc elsewhere
asks 1 "{{\"toolCallId\":\"c1\",\"title\":\"Write\",\"kind\":\"edit\",\"locations\":[{{\"path\":\"$PWD/elsewhere/new\"}}]}}"
asks 2 "{{\"toolCallId\":\"c2\",\"title\":\"Write\",\"kind\":\"edit\",\"locations\":[{{\"path\":\"$PWD/../out\"}}]}}"
asks 3 "{{\"toolCallId\":\"c3\",\"title\":\"Write\",\"kind\":\"edit\",\"locations\":[{{\"path\":\"$PWD/new/deep\"}}]}}"
{DONE}"#
        ));
        lab.work(Some(false), false, MINUTE).await.unwrap();
        assert_eq!(lab.answers(), ["no", "no", "yes"]);
    }
}
