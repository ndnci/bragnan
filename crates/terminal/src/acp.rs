//! Bragnan in a code editor (ADR-0213): the editor starts `bragnan acp` and speaks the Agent Client Protocol
//! with it, one JSON message per line. The standard output carries nothing else.
//!
//! It is the same talk as `bragnan ask`: a request on the instance, followed here. What the editor offers to
//! an agent of its own, reading and writing files or running commands, is not used: Bragnan works on this
//! computer only through what the person allowed (ADR-0144).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Result, anyhow, bail};
use bragnan_paired::http::{Client, Refused, part};
use bragnan_paired::store::Store;
use bragnan_views::live;
use reqwest::Method;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::run::{self, Approval, News, Printed, Run};
use crate::show::{self, clean, short};
use crate::talk;

/// The version of the protocol spoken here.
const VERSION: u32 = 1;
/// Characters one message takes (`MAX_INPUT_CHARS` in crates/agent/src/runs.rs).
const LONGEST: usize = 32_000;

const NOT_PAIRED: i64 = -32000;
const NO_SESSION: i64 = -32002;
const NOT_JSON: i64 = -32700;
const NOT_NOW: i64 = -32600;
const NO_METHOD: i64 = -32601;
const WRONG: i64 = -32602;
const FAILED: i64 = -32603;

/// The way to the editor: what is written to it, and what it was asked.
struct Editor {
    out: mpsc::UnboundedSender<Value>,
    asked: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    next: AtomicU64,
}

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Editor {
    fn send(&self, mut message: Value) {
        message["jsonrpc"] = "2.0".into();
        self.out.send(message).ok();
    }

    fn answer(&self, id: &Value, result: Value) {
        self.send(json!({ "id": id, "result": result }));
    }

    fn refuse(&self, id: &Value, code: i64, why: &str) {
        self.send(json!({ "id": id, "error": { "code": code, "message": why } }));
    }

    fn update(&self, session: &str, update: Value) {
        self.send(
            json!({ "method": "session/update", "params": { "sessionId": session, "update": update } }),
        );
    }

    fn says(&self, session: &str, text: &str) {
        let content = json!({ "type": "text", "text": text });
        self.update(
            session,
            json!({ "sessionUpdate": "agent_message_chunk", "content": content }),
        );
    }

    fn thinks(&self, session: &str, text: &str) {
        let content = json!({ "type": "text", "text": format!("{}\n\n", text.trim()) });
        self.update(
            session,
            json!({ "sessionUpdate": "agent_thought_chunk", "content": content }),
        );
    }

    fn ask(&self, method: &str, params: Value) -> (u64, oneshot::Receiver<Value>) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (answered, answer) = oneshot::channel();
        held(&self.asked).insert(id, answered);
        self.send(json!({ "id": id, "method": method, "params": params }));
        (id, answer)
    }

    /// What it was asked has its answer elsewhere.
    fn withdraw(&self, id: u64) {
        if held(&self.asked).remove(&id).is_some() {
            self.send(json!({ "method": "$/cancel_request", "params": { "requestId": id } }));
        }
    }

    /// An answer to something asked from here.
    fn heard(&self, message: &Value) {
        let asked = message["id"]
            .as_u64()
            .and_then(|id| held(&self.asked).remove(&id));
        if let Some(asked) = asked {
            asked.send(message["result"].clone()).ok();
        }
    }
}

/// A conversation of the editor.
struct Session {
    folder: String,
    conversation: Option<String>,
    /// Stops the message being answered, when there is one.
    working: Option<Arc<Notify>>,
}

type Sessions = Arc<Mutex<HashMap<String, Session>>>;

/// Answers the editor until it closes the conversation. What is still being worked on goes on alone.
pub async fn serve(store: &Store) -> Result<()> {
    let (out, mut messages) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::task::spawn_blocking(move || {
        while let Some(message) = messages.blocking_recv() {
            println!("{message}");
        }
    });
    let editor = Arc::new(Editor {
        out,
        asked: Mutex::default(),
        next: AtomicU64::new(1),
    });
    let sessions: Sessions = Arc::default();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut turns = tokio::task::JoinSet::new();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            editor.refuse(&Value::Null, NOT_JSON, "this is not JSON");
            continue;
        };
        if let Some(turn) = hear(store, &editor, &sessions, &message) {
            turns.spawn(turn);
        }
        while turns.try_join_next().is_some() {}
    }
    turns.shutdown().await;
    drop(editor);
    writer.await?;
    Ok(())
}

/// One message of the editor. A question to the assistant is work of its own, given back.
fn hear(
    store: &Store,
    editor: &Arc<Editor>,
    sessions: &Sessions,
    message: &Value,
) -> Option<impl Future<Output = ()> + Send + 'static> {
    let Some(method) = message["method"].as_str() else {
        editor.heard(message);
        return None;
    };
    let (id, params) = (&message["id"], &message["params"]);
    let session = params["sessionId"].as_str().unwrap_or_default();
    match method {
        "session/cancel" => {
            if let Some(stop) = held(sessions).get(session).and_then(|s| s.working.clone()) {
                stop.notify_one();
            }
        }
        // Another notification: nothing here needs it, and it takes no answer.
        _ if id.is_null() => {}
        "initialize" => editor.answer(id, about(params)),
        "authenticate" => match store.load() {
            Ok(_) => editor.answer(id, json!({})),
            Err(why) => editor.refuse(id, NOT_PAIRED, &format!("{why:#}")),
        },
        "session/new" => match store.load() {
            Ok(_) => {
                let mut sessions = held(sessions);
                let name = format!("{}-{}", std::process::id(), sessions.len() + 1);
                let opened = Session {
                    folder: clean(params["cwd"].as_str().unwrap_or_default()),
                    conversation: None,
                    working: None,
                };
                sessions.insert(name.clone(), opened);
                editor.answer(id, json!({ "sessionId": name }));
            }
            Err(why) => editor.refuse(id, NOT_PAIRED, &format!("{why:#}")),
        },
        "session/prompt" => {
            let mut open = held(sessions);
            let Some(kept) = open.get_mut(session) else {
                editor.refuse(id, NO_SESSION, "there is no such conversation");
                return None;
            };
            if kept.working.is_some() {
                editor.refuse(id, NOT_NOW, "the message before is still being answered");
                return None;
            }
            let folder = kept.conversation.is_none().then_some(kept.folder.as_str());
            let Some(text) = message_of(&params["prompt"], folder) else {
                editor.refuse(id, WRONG, "there is nothing to read in this message");
                return None;
            };
            let stop = Arc::new(Notify::new());
            kept.working = Some(stop.clone());
            let turn = Turn {
                editor: editor.clone(),
                sessions: sessions.clone(),
                session: session.to_owned(),
                site: String::new(),
                locale: String::new(),
                run: Run::default(),
                written: Printed::default(),
                steps: HashSet::new(),
            };
            let conversation = kept.conversation.clone();
            let (store, id) = (store.clone(), id.clone());
            return Some(turn.answer(store, id, text, conversation, stop));
        }
        _ => editor.refuse(
            id,
            NO_METHOD,
            &format!("Bragnan does not do {}", short(method, 60)),
        ),
    }
    None
}

/// Who answers, and what it can do.
fn about(params: &Value) -> Value {
    // An editor that can opens a terminal to pair this computer. In another, one does it oneself.
    let methods = if params["clientCapabilities"]["auth"]["terminal"] == true {
        json!([{
            "id": "pair", "type": "terminal", "name": "Pair this computer",
            "description": "With the link of My Bragnan, Devices, Pair a device, Terminal", "args": ["--pair"],
        }])
    } else {
        json!([])
    };
    json!({
        "protocolVersion": VERSION,
        "agentInfo": { "name": "bragnan", "title": "Bragnan", "version": env!("CARGO_PKG_VERSION") },
        "agentCapabilities": {
            "loadSession": false,
            "promptCapabilities": { "image": false, "audio": false, "embeddedContext": true },
        },
        "authMethods": methods,
    })
}

/// The message as one text: what the person wrote, then what the editor puts with it, cut to what a message
/// takes. What the person wrote is never cut: a message too long is refused by the instance, which says so.
fn message_of(prompt: &Value, folder: Option<&str>) -> Option<String> {
    let blocks = prompt.as_array()?;
    let mut said = String::new();
    let mut with: Vec<(String, String)> = Vec::new();
    for block in blocks {
        match block["type"].as_str() {
            Some("text") => said.push_str(block["text"].as_str().unwrap_or_default()),
            Some("resource_link") => {
                if let Some(uri) = block["uri"].as_str() {
                    said.push_str(&short(uri, 500));
                }
            }
            Some("resource") => {
                let from = &block["resource"];
                let name = short(from["uri"].as_str().unwrap_or_default(), 500);
                match from["text"].as_str() {
                    Some(text) => {
                        said.push_str(&name);
                        with.push((name, text.to_owned()));
                    }
                    None => said.push_str(&format!("{name} (not a text: it was not sent)")),
                }
            }
            _ => {}
        }
    }
    let mut said = said.trim().to_owned();
    if said.is_empty() {
        return None;
    }
    if let Some(folder) = folder.filter(|f| !f.is_empty()) {
        said += &format!(
            "\n\n(Written in my code editor, in the folder {} of this computer.)",
            short(folder, 500)
        );
    }
    for (name, text) in with {
        // Longer than any fence inside.
        let mut fence = "```".to_owned();
        while text.contains(&fence) {
            fence.push('`');
        }
        let around = name.chars().count() + 2 * fence.len() + 60;
        let room = LONGEST.saturating_sub(said.chars().count() + around);
        let long = text.chars().count();
        let kept: String = text.chars().take(room).collect();
        said += &format!("\n\n{name}\n{fence}\n{}\n{fence}", kept.trim_end());
        if long > room {
            said += &format!("\n({} more characters were not sent)", long - room);
        }
    }
    Some(said)
}

/// A message being answered.
struct Turn {
    editor: Arc<Editor>,
    sessions: Sessions,
    session: String,
    site: String,
    locale: String,
    run: Run,
    written: Printed,
    /// The steps the editor shows as under way.
    steps: HashSet<String>,
}

impl Turn {
    async fn answer(
        mut self,
        store: Store,
        id: Value,
        text: String,
        conversation: Option<String>,
        stop: Arc<Notify>,
    ) {
        let ended = self.work(store, &text, conversation, &stop).await;
        // The next message may come as soon as this one has its answer.
        if let Some(session) = held(&self.sessions).get_mut(&self.session) {
            session.working = None;
        }
        match ended {
            Ok(reason) => self.editor.answer(&id, json!({ "stopReason": reason })),
            Err(why) => self.editor.refuse(&id, FAILED, &clean(&format!("{why:#}"))),
        }
    }

    async fn work(
        &mut self,
        store: Store,
        text: &str,
        conversation: Option<String>,
        stop: &Notify,
    ) -> Result<&'static str> {
        let mut client = Client::open(store)?;
        self.site = client.site().to_owned();
        self.locale = talk::language(&mut client).await?;
        let with = talk::With {
            new: conversation.is_none(),
            ..talk::With::default()
        };
        let (id, conversation) = talk::say(&mut client, text, &with, conversation.as_deref()).await?;
        if let Some(session) = held(&self.sessions).get_mut(&self.session) {
            session.conversation = Some(conversation);
        }
        let id = part(&id);
        let path = format!("/api/v1/runs/{id}/events/stream");
        let (mut after, mut stopped) = (None, false);
        let mut told = HashSet::new();
        loop {
            if !self.rests() {
                let heard = client.follow(&path, &mut after, |event, data| self.hear(event, data));
                tokio::select! {
                    heard = heard => heard?,
                    () = stop.notified(), if !stopped => {
                        stopped = true;
                        cancel(&mut client, &id).await?;
                        continue;
                    }
                }
            }
            if self.run.over() {
                return self.end(&mut client, &id, stopped).await;
            }
            if self.run.status == "paused" {
                // The events tell all that happened since the start: it may be at work again.
                let now = client.get(&format!("/api/v1/runs/{id}")).await?;
                if now["status"] != "paused" {
                    self.run.status = "running".into();
                    continue;
                }
                self.write(true, &[]);
                let why = self.run.limit.as_deref().map(clean).unwrap_or_default();
                self.says(&format!(
                    "{why}\n\nThis request is paused. Say in the app how it goes on: {}/requests/{id}",
                    self.site
                ));
                return Ok("end_turn");
            }
            while !self.rests() && !stopped {
                let waiting = client.get("/api/v1/approvals").await?;
                let next = run::listed(&waiting, Some(&id))
                    .into_iter()
                    .find(|a| told.insert(a.id.clone()));
                let Some(asked) = next else { break };
                if asked.risk == "critical" || asked.question.is_some() {
                    self.elsewhere(&asked);
                    continue;
                }
                stopped = self
                    .permission(&mut client, &path, &mut after, &asked, stop)
                    .await?;
                if stopped {
                    cancel(&mut client, &id).await?;
                }
            }
        }
    }

    /// Nothing more comes by itself.
    fn rests(&self) -> bool {
        self.run.over() || self.run.status == "paused"
    }

    fn says(&self, text: &str) {
        self.editor.says(&self.session, &format!("{}\n\n", text.trim()));
    }

    /// One event of the request. True when there is something to do before the next.
    fn hear(&mut self, event: &str, data: &Value) -> bool {
        let news = self.run.hear(event, data);
        let step = data["payload"]["step_id"].as_str().unwrap_or_default().to_owned();
        let told = |text: &str| json!([{ "type": "content", "content": { "type": "text", "text": text } }]);
        match news {
            News::Started(title) => {
                let update = json!({
                    "sessionUpdate": "tool_call", "toolCallId": step, "title": short(&title, 100),
                    "kind": "other", "status": "in_progress",
                });
                self.editor.update(&self.session, update);
                self.steps.insert(step);
            }
            News::Ended { summary, failed, .. } => {
                let update = json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": step,
                    "status": if failed { "failed" } else { "completed" }, "content": told(&short(&summary, 500)),
                });
                self.editor.update(&self.session, update);
                self.steps.remove(&step);
            }
            News::Waits(why) => {
                let update = json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": step, "content": told(&clean(&why)),
                });
                self.editor.update(&self.session, update);
            }
            News::Aloud { thought: true, text } => self.editor.thinks(&self.session, &clean(&text)),
            // What was not told of it as the answer; the answer itself starts after it.
            News::Aloud { thought: false, text } => {
                let written = std::mem::take(&mut self.written);
                let left = clean(written.left(&text));
                if !left.trim().is_empty() {
                    self.says(&left);
                }
            }
            News::Text => self.write(false, &[]),
            News::Stop => return true,
            News::Nothing => {}
        }
        false
    }

    /// What of the answer is new, by whole blocks: a view cannot be told before it is whole.
    fn write(&mut self, done: bool, read: &[(live::Live, Value)]) {
        let text = if done {
            self.run.text.as_str()
        } else {
            run::before_live(&self.run.text)
        };
        let (piece, again) = self.written.rest(text, done);
        let piece = live::with_data(piece, |l| {
            read.iter()
                .find(|(view, _)| view.name == l.name && view.body == l.body)
                .map(|(_, data)| data.clone())
        });
        if piece.trim().is_empty() {
            return;
        }
        if again {
            self.says("---\n\nThe answer was corrected. All of it again:");
        }
        self.says(&clean(&show::plain(&piece, &self.locale, &self.site)));
    }

    /// Only the app answers this. An editor can be set to say yes to everything by itself, so what cannot be
    /// undone is never asked there; and it has no form for what a service or the phone is asked.
    fn elsewhere(&self, asked: &Approval) {
        let phone = asked.question.as_ref().is_some_and(|q| q["phone"].is_object());
        let what = if phone {
            "It asks your phone: open the Bragnan app there.".to_owned()
        } else {
            format!("Answer in the app: {}/inbox/{}", self.site, part(&asked.id))
        };
        self.says(&format!(
            "**It waits for you: {}**\n\n{}\n\n{what}",
            short(&asked.title, 120),
            about_it(asked)
        ));
    }

    /// Asks the person in the editor, for this time only. An answer given in the app meanwhile counts too.
    /// True when the editor stopped the request instead.
    async fn permission(
        &mut self,
        client: &mut Client,
        path: &str,
        after: &mut Option<String>,
        asked: &Approval,
        stop: &Notify,
    ) -> Result<bool> {
        let call = format!("approval-{}", asked.id);
        let params = json!({
            "sessionId": self.session,
            "toolCall": {
                "toolCallId": call, "title": short(&asked.title, 120), "kind": "other", "status": "pending",
                "content": [{ "type": "content", "content": { "type": "text", "text": about_it(asked) } }],
            },
            "options": [
                { "optionId": "allow", "name": "Allow this time", "kind": "allow_once" },
                { "optionId": "refuse", "name": "Refuse", "kind": "reject_once" },
            ],
        });
        let (question, answer) = self.editor.ask("session/request_permission", params);
        let mut settled = false;
        let elsewhere = client.follow(path, after, |event, data| {
            self.hear(event, data);
            settled = event == "approval.resolved" && data["payload"]["approval_id"] == asked.id.as_str();
            settled || self.rests()
        });
        let outcome = tokio::select! {
            answer = answer => Some(answer.unwrap_or_default()),
            heard = elsewhere => {
                heard?;
                None
            }
            () = stop.notified() => {
                self.editor.withdraw(question);
                return Ok(true);
            }
        };
        let Some(outcome) = outcome else {
            self.editor.withdraw(question);
            self.close(&call, true, "It was answered elsewhere.");
            return Ok(false);
        };
        let allowed = match outcome["outcome"]["optionId"].as_str() {
            Some("allow") => true,
            Some("refuse") => false,
            // The question was closed, or the editor cannot ask: it still waits in the app.
            _ => {
                self.elsewhere(asked);
                return Ok(false);
            }
        };
        let body = json!({ "approve": allowed, "remember": "once" });
        let decide = format!("/api/v1/approvals/{}/decide", part(&asked.id));
        match client.call(Method::POST, &decide, Some(&body)).await {
            Ok(_) if allowed => self.close(&call, true, "Allowed."),
            Ok(_) => self.close(&call, false, "Refused."),
            Err(e) if already(&e) => self.close(&call, true, "It was answered elsewhere."),
            Err(e) => return Err(e),
        }
        Ok(false)
    }

    fn close(&self, call: &str, done: bool, said: &str) {
        let update = json!({
            "sessionUpdate": "tool_call_update", "toolCallId": call,
            "status": if done { "completed" } else { "failed" },
            "content": [{ "type": "content", "content": { "type": "text", "text": said } }],
        });
        self.editor.update(&self.session, update);
    }

    /// The rest of the answer, and what is only in the app.
    async fn end(&mut self, client: &mut Client, id: &str, stopped: bool) -> Result<&'static str> {
        for step in std::mem::take(&mut self.steps) {
            let update =
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": step, "status": "failed" });
            self.editor.update(&self.session, update);
        }
        let read = run::readings(client, id, &self.run.text).await;
        self.write(true, &read);
        if let Some(unseen) = &self.run.unseen {
            self.says(&clean(unseen));
        }
        if !self.run.screens.is_empty() {
            self.says(&format!(
                "There is a screen to see with this answer: {}/requests/{id}/answer",
                self.site
            ));
        }
        if !self.run.proposals.is_empty() {
            self.says(&format!(
                "It proposes to change a setting. You decide in the app: {}/requests/{id}",
                self.site
            ));
        }
        if stopped || self.run.status == "cancelled" {
            return Ok("cancelled");
        }
        if self.run.status == "failed" {
            let why = self.run.error.as_deref().unwrap_or("the request failed");
            match self.run.trouble {
                Some(plain) => bail!("{plain} The original error: {why}"),
                None => return Err(anyhow!("{why}")),
            }
        }
        Ok("end_turn")
    }
}

/// What it is about, why it asks, and what is at stake.
fn about_it(asked: &Approval) -> String {
    let mut lines = vec![clean(run::what(asked))];
    lines.extend(asked.why.as_deref().map(clean));
    if asked.risk == "critical" {
        lines.push("This cannot be undone, or gives something important away.".into());
    }
    lines.retain(|l| !l.trim().is_empty());
    lines.join("\n\n")
}

fn already(why: &anyhow::Error) -> bool {
    why.downcast_ref::<Refused>().is_some_and(|r| r.status == 409)
}

/// Stops the request. One that is over already says so in its events.
async fn cancel(client: &mut Client, id: &str) -> Result<()> {
    match client
        .post(&format!("/api/v1/runs/{id}/cancel"), &json!({}))
        .await
    {
        Err(e) if !already(&e) => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_message_holds_what_the_editor_puts_with_it() {
        let prompt = json!([
            { "type": "text", "text": "What does " },
            { "type": "resource_link", "uri": "file:///work/a.rs", "name": "a.rs" },
            { "type": "text", "text": " do with " },
            { "type": "resource", "resource": { "uri": "file:///work/b.md", "text": "```\nx\n```\n" } },
            { "type": "image", "data": "…" },
        ]);
        assert_eq!(
            message_of(&prompt, Some("/work")).unwrap(),
            "What does file:///work/a.rs do with file:///work/b.md\n\n\
             (Written in my code editor, in the folder /work of this computer.)\n\n\
             file:///work/b.md\n````\n```\nx\n```\n````"
        );
        assert_eq!(message_of(&json!([{ "type": "image" }]), Some("/work")), None);
        assert_eq!(message_of(&Value::Null, None), None);
    }

    #[test]
    fn a_long_file_is_cut_and_the_message_is_not() {
        let file =
            |text: String| json!({ "type": "resource", "resource": { "uri": "file:///a", "text": text } });
        let prompt =
            json!([{ "type": "text", "text": "Read " }, file("é".repeat(2 * LONGEST)), file("b".repeat(9))]);
        let made = message_of(&prompt, None).unwrap();
        assert!(made.starts_with("Read file:///a"));
        assert!(made.contains("more characters were not sent"));
        assert!(made.chars().count() <= LONGEST + 200, "{}", made.chars().count());
        let long = "a".repeat(LONGEST + 5);
        let prompt = json!([{ "type": "text", "text": long }]);
        assert_eq!(message_of(&prompt, None).unwrap(), long);
    }

    #[test]
    fn pairing_is_offered_to_an_editor_that_has_a_terminal() {
        assert_eq!(about(&json!({}))["authMethods"], json!([]));
        let can = json!({ "clientCapabilities": { "auth": { "terminal": true } } });
        assert_eq!(about(&can)["authMethods"][0]["args"], json!(["--pair"]));
    }
}
