//! A request while the assistant works on it: its actions as they happen, its answer as it is written, and
//! what it asks, answered where one writes.

use std::io::Write as _;

use anyhow::Result;
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::http::{Client, part};
use crate::show::{self, Ink, clean, short};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub id: String,
    pub title: String,
    pub risk: String,
    pub summary: String,
    pub can_remember: bool,
    pub site: Option<String>,
}

impl Approval {
    /// As `/api/v1/approvals` lists it.
    pub fn listed(a: &Value) -> Option<Self> {
        Some(Self {
            id: text(&a["id"])?,
            title: text(&a["title"])?,
            risk: text(&a["risk"]).unwrap_or_else(|| "sensitive".into()),
            summary: text(&a["summary"]).unwrap_or_default(),
            can_remember: a["can_remember"] == true,
            site: text(&a["site"]),
        })
    }
}

/// What the events said so far, as on the phone (`packages/client/src/run.ts`).
#[derive(Debug, Default)]
pub struct Run {
    pub status: String,
    pub text: String,
    pub error: Option<String>,
    /// The limit it waits at, with what it found.
    pub limit: Option<String>,
    steps: Vec<(String, String)>,
    pub approvals: Vec<Approval>,
}

/// What just happened that is worth a line.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    Nothing,
    Started(String),
    Ended {
        title: String,
        summary: String,
        failed: bool,
    },
    /// The answer grew, or was replaced.
    Text,
    /// It waits for the person, or is over.
    Stop,
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

impl Run {
    pub fn over(&self) -> bool {
        matches!(self.status.as_str(), "succeeded" | "failed" | "cancelled")
    }

    pub fn hear(&mut self, event: &str, data: &Value) -> News {
        if event == "message.delta" {
            let Some(piece) = data["text"].as_str() else {
                return News::Nothing;
            };
            if data["whole"] == true {
                piece.clone_into(&mut self.text);
            } else {
                self.text.push_str(piece);
            }
            return News::Text;
        }
        let p = &data["payload"];
        match event {
            "message.created" if p["role"] != "user" => match text(&p["content"]) {
                Some(whole) if !whole.is_empty() => {
                    self.text = whole;
                    News::Text
                }
                _ => News::Nothing,
            },
            "step.created" if p["kind"] != "model" => {
                let Some(id) = text(&p["step_id"]) else {
                    return News::Nothing;
                };
                if self.steps.iter().any(|(s, _)| *s == id) {
                    return News::Nothing;
                }
                let title = text(&p["title"]).or_else(|| text(&p["tool"])).unwrap_or_default();
                self.steps.push((id, title.clone()));
                News::Started(title)
            }
            "step.updated" => {
                let step = self.steps.iter().find(|(id, _)| p["step_id"] == id.as_str());
                let failed = p["status"] == "failed";
                match (step, p["status"].as_str()) {
                    (Some((_, title)), Some("succeeded" | "failed")) => News::Ended {
                        title: title.clone(),
                        summary: text(&p["summary"]).unwrap_or_default(),
                        failed,
                    },
                    _ => News::Nothing,
                }
            }
            "approval.requested" => {
                let Some(id) = text(&p["approval_id"]) else {
                    return News::Nothing;
                };
                if self.approvals.iter().any(|a| a.id == id) {
                    return News::Nothing;
                }
                self.approvals.push(Approval {
                    id,
                    title: text(&p["title"]).or_else(|| text(&p["tool"])).unwrap_or_default(),
                    risk: text(&p["risk"]).unwrap_or_else(|| "sensitive".into()),
                    summary: text(&p["summary"]).unwrap_or_default(),
                    can_remember: p["can_remember"] == true,
                    site: text(&p["site"]),
                });
                News::Stop
            }
            "approval.resolved" => {
                self.approvals.retain(|a| p["approval_id"] != a.id.as_str());
                News::Nothing
            }
            "run.choices" if p["limit"] == true => {
                self.limit = text(&p["reason"]);
                News::Nothing
            }
            "run.status" => {
                let Some(status) = text(&p["status"]) else {
                    return News::Nothing;
                };
                self.status = status;
                if let Some(message) = text(&p["error"]["message"]) {
                    self.error = Some(message);
                }
                if self.status != "paused" {
                    self.limit = None;
                }
                if self.over() || self.status == "paused" {
                    News::Stop
                } else {
                    News::Nothing
                }
            }
            _ => News::Nothing,
        }
    }
}

/// How much of a text being written can be laid out for good: whole blocks, outside of code.
pub fn whole_blocks(text: &str) -> usize {
    let (mut at, mut ready, mut code) = (0, 0, false);
    for line in text.split_inclusive('\n') {
        let bare = line.trim();
        if bare.starts_with("```") || bare.starts_with("~~~") {
            code = !code;
        }
        at += line.len();
        if bare.is_empty() && !code && line.ends_with('\n') {
            ready = at;
        }
    }
    ready
}

/// The answer, printed block by block.
#[derive(Default)]
struct Printed(String);

impl Printed {
    /// What of `text` is not printed yet; all of it when what was printed changed since.
    fn rest<'a>(&mut self, text: &'a str, done: bool) -> (&'a str, bool) {
        let upto = if done { text.len() } else { whole_blocks(text) };
        let (from, again) = if text.starts_with(&self.0) {
            (self.0.len(), false)
        } else if done {
            (0, true)
        } else {
            return ("", false);
        };
        if upto <= from {
            return ("", false);
        }
        text[..upto].clone_into(&mut self.0);
        (&text[from..upto], again)
    }
}

pub struct Look<'a> {
    pub ink: Ink,
    pub locale: &'a str,
    /// Its actions, as they happen.
    pub steps: bool,
    /// Nothing of the answer: it is for `--json`.
    pub quiet: bool,
}

/// How following a request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Done,
    Failed,
    /// It waits for the person: in their inbox, or paused.
    Waits,
    /// Ctrl+C: it goes on alone.
    Left,
}

/// Follows a request to its end, or to what nobody here can answer. Ctrl+C leaves it to work alone.
pub async fn follow(client: &mut Client, id: &str, look: &Look<'_>) -> Result<(Run, End)> {
    let site = client.site().to_owned();
    let (mut run, mut after, mut printed) = (Run::default(), None, Printed::default());
    let id = part(id);
    let path = format!("/api/v1/runs/{id}/events/stream");
    let print = |printed: &mut Printed, text: &str, done: bool| {
        if look.quiet {
            return;
        }
        let (part, again) = printed.rest(text, done);
        if again {
            eprintln!("{}", look.ink.quiet("The answer was corrected. All of it again:"));
        }
        if !part.trim().is_empty() {
            print!("{}", show::answer(part, look.locale, &site, look.ink));
            if !done {
                println!();
            }
            std::io::stdout().flush().ok();
        }
    };
    loop {
        let heard = client.follow(&path, &mut after, |event, data| match run.hear(event, data) {
            News::Nothing => false,
            News::Started(title) => {
                if look.steps {
                    eprintln!("{}", look.ink.quiet(&format!("· {}", short(&title, 100))));
                }
                false
            }
            News::Ended {
                title,
                summary,
                failed,
            } => {
                if look.steps && failed {
                    let line = format!("  {}: {}", short(&title, 60), short(&summary, 160));
                    eprintln!("{}", look.ink.warning(&line));
                }
                false
            }
            News::Text => {
                // In a file or a pipe, the answer is written once, as it ended.
                if look.ink.0 {
                    print(&mut printed, &run.text, false);
                }
                false
            }
            News::Stop => true,
        });
        tokio::select! {
            heard = heard => heard?,
            _ = tokio::signal::ctrl_c() => return Ok((run, End::Left)),
        }
        if run.over() {
            print(&mut printed, &run.text, true);
            if let Some(why) = run.error.as_deref().filter(|_| run.status == "failed") {
                eprintln!("{}", look.ink.warning(&clean(why)));
            }
            if run.status == "cancelled" {
                eprintln!("{}", look.ink.warning("This request was cancelled."));
            }
            let end = if run.status == "succeeded" {
                End::Done
            } else {
                End::Failed
            };
            return Ok((run, end));
        }
        // The events tell all that happened since the start: what they ask may be answered since.
        if run.status == "paused" {
            let now = client.get(&format!("/api/v1/runs/{id}")).await?;
            if now["status"] != "paused" {
                continue;
            }
            print(&mut printed, &run.text, true);
            if !ask::someone() || !go_on(client, &id, &run, look).await? {
                return Ok((run, End::Waits));
            }
            continue;
        }
        let waiting = client.get("/api/v1/approvals").await?;
        let waits = |a: &Approval| {
            waiting
                .as_array()
                .is_some_and(|all| all.iter().any(|w| w["id"] == a.id.as_str()))
        };
        run.approvals.retain(waits);
        if run.approvals.is_empty() {
            continue;
        }
        if !ask::someone() {
            return Ok((run, End::Waits));
        }
        for approval in std::mem::take(&mut run.approvals) {
            if !decide(client, &approval, look.ink).await? {
                return Ok((run, End::Waits));
            }
        }
    }
}

/// The ways an approval can be answered: a key, what it does, what is sent.
pub fn ways(a: &Approval) -> Vec<(char, String, Option<&'static str>)> {
    let mut ways = vec![('y', "allow once".to_owned(), Some("once"))];
    if let Some(site) = &a.site {
        ways.push((
            's',
            format!("allow {} for this request", clean(site)),
            Some("site"),
        ));
    }
    if a.can_remember {
        ways.push(('d', "allow for a day".to_owned(), Some("day")));
        ways.push(('a', "always allow".to_owned(), Some("always")));
    }
    ways.push(('n', "refuse".to_owned(), None));
    ways
}

/// Asks, and sends the answer. False when nobody answered.
pub async fn decide(client: &mut Client, a: &Approval, ink: Ink) -> Result<bool> {
    eprintln!("\n{} {}", ink.warning("?"), ink.bold(&short(&a.title, 120)));
    for line in clean(&a.summary).lines() {
        eprintln!("  {line}");
    }
    if a.risk == "critical" {
        eprintln!(
            "  {}",
            ink.warning("This cannot be undone, or gives something important away.")
        );
    }
    let ways = ways(a);
    for (key, what, _) in &ways {
        eprintln!("  [{key}] {what}");
    }
    loop {
        let Some(said) = ask::line("> ")? else {
            return Ok(false);
        };
        let Some((_, _, remember)) = ways
            .iter()
            .find(|(key, ..)| said.eq_ignore_ascii_case(&key.to_string()))
        else {
            continue;
        };
        let body = json!({ "approve": remember.is_some(), "remember": remember });
        let path = format!("/api/v1/approvals/{}/decide", part(&a.id));
        return match client.call(Method::POST, &path, Some(&body)).await {
            Ok(_) => Ok(true),
            // Answered in the app meanwhile, or out of time: the request says what came of it.
            Err(e)
                if e.downcast_ref::<crate::http::Refused>()
                    .is_some_and(|r| r.status == 409) =>
            {
                eprintln!("  It was already answered elsewhere.");
                Ok(true)
            }
            Err(e) => Err(e),
        };
    }
}

/// A request that waits: at a limit, or because someone paused it. False when it stays so.
async fn go_on(client: &mut Client, id: &str, run: &Run, look: &Look<'_>) -> Result<bool> {
    let ink = look.ink;
    let Some(limit) = &run.limit else {
        eprintln!(
            "{}",
            ink.warning(&format!("It is paused. To go on: bragnan requests resume {id}"))
        );
        return Ok(false);
    };
    let which = match limit.as_str() {
        "time_limit" => "the time it may work",
        "request_budget" => "its budget",
        "cost_unknown" => "its budget, which cannot be followed since this model's cost is not known",
        "budget_exceeded" => "its tokens",
        "max_steps" => "its steps",
        _ => "its actions",
    };
    eprintln!(
        "\n{} It stopped at the limit of {which}, with what is above.",
        ink.warning("?")
    );
    eprintln!("  [m] give it as much again\n  [c] conclude with what it has\n  [n] leave it so");
    loop {
        match ask::line("> ")?.as_deref() {
            Some("m") => {
                let path = format!("/api/v1/runs/{id}/limits");
                client
                    .call(Method::PATCH, &path, Some(&json!({ "more": true })))
                    .await?;
                return Ok(true);
            }
            Some("c") => {
                client
                    .call(Method::POST, &format!("/api/v1/runs/{id}/conclude"), None)
                    .await?;
                return Ok(true);
            }
            Some("n") | None => return Ok(false),
            _ => {}
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    // cspell:ignore ysdan
    use super::*;

    fn heard(run: &mut Run, event: &str, payload: Value) -> News {
        run.hear(event, &json!({ "payload": payload }))
    }

    #[test]
    fn a_request_is_followed_to_its_end() {
        let mut run = Run::default();
        assert_eq!(run.hear("message.delta", &json!({ "text": "Hel" })), News::Text);
        run.hear("message.delta", &json!({ "text": "lo" }));
        assert_eq!(run.text, "Hello");
        // Somebody who comes in the middle gets all of it so far.
        run.hear("message.delta", &json!({ "text": "Hello, you", "whole": true }));
        assert_eq!(run.text, "Hello, you");
        let step = json!({ "step_id": "1", "kind": "tool", "title": "Search the web" });
        assert_eq!(
            heard(&mut run, "step.created", step.clone()),
            News::Started("Search the web".into())
        );
        assert_eq!(heard(&mut run, "step.created", step), News::Nothing);
        assert!(matches!(
            heard(
                &mut run,
                "step.updated",
                json!({ "step_id": "1", "status": "failed", "summary": "No" })
            ),
            News::Ended { failed: true, .. }
        ));
        // What the person adds is not the answer.
        heard(
            &mut run,
            "message.created",
            json!({ "role": "user", "content": "and more" }),
        );
        assert_eq!(run.text, "Hello, you");
        assert_eq!(
            heard(&mut run, "run.status", json!({ "status": "running" })),
            News::Nothing
        );
        assert_eq!(
            heard(&mut run, "run.status", json!({ "status": "succeeded" })),
            News::Stop
        );
        assert!(run.over());
    }

    #[test]
    fn an_approval_offers_only_what_it_can() {
        let mut run = Run::default();
        let asked = json!({ "approval_id": "a", "title": "Pay", "risk": "critical" });
        assert_eq!(heard(&mut run, "approval.requested", asked), News::Stop);
        let keys = |a: &Approval| ways(a).iter().map(|w| w.0).collect::<String>();
        assert_eq!(keys(&run.approvals[0]), "yn");
        let asked = json!({ "approval_id": "b", "can_remember": true, "site": "a.example" });
        heard(&mut run, "approval.requested", asked);
        assert_eq!(keys(&run.approvals[1]), "ysdan");
        heard(&mut run, "approval.resolved", json!({ "approval_id": "a" }));
        assert_eq!(run.approvals.len(), 1);
    }

    #[test]
    fn an_answer_is_printed_once_by_whole_blocks() {
        let mut printed = Printed::default();
        let text = "One.\n\n```\na\n\nb\n```\n\nEnd";
        assert_eq!(printed.rest(&text[..4], false).0, "");
        assert_eq!(printed.rest(&text[..14], false).0, "One.\n\n");
        assert_eq!(printed.rest(text, false).0, "```\na\n\nb\n```\n\n");
        assert_eq!(printed.rest(text, true), ("End", false));
        assert_eq!(printed.rest("Another", true), ("Another", true));
    }
}
