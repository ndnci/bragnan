//! Talking to the assistant: once, or in a conversation.

use std::io::{IsTerminal as _, Read as _};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail, ensure};
use reqwest::Method;
use rustyline::error::ReadlineError;
use serde_json::{Value, json};

use crate::run::{End, Filed, Look, Run, follow};
use crate::show::{Ink, Proposed, choices, clean, short};
use crate::things::{self, Out, json_text, pick, rows, text};
use crate::{ask, places};
use bragnan_core::reference;
use bragnan_paired::http::{Client, Refused, part};
use bragnan_paired::store::{Store, private};

/// What goes with a message.
#[derive(Debug, Default, Clone)]
pub struct With {
    pub files: Vec<PathBuf>,
    pub topic: Option<String>,
    pub new: bool,
    pub deep: bool,
    /// How much the next message is thought about; without it, as usual.
    pub think: Option<Think>,
    /// The person's other requests let the next message go first.
    pub urgent: bool,
    /// The next answer is gone over before it is given.
    pub check: bool,
    /// A quick answer to the next message, with less checked.
    pub fast: bool,
    /// What the assistant does in the conversation is accepted beforehand; `None`: as it is.
    pub accept: Option<bool>,
    /// The next message is a goal: other turns follow by themselves until it is reached.
    pub goal: bool,
    /// The most the next request may spend, in the currency of the instance.
    pub budget: Option<f64>,
    /// How long the next request may work, in minutes.
    pub minutes: Option<i32>,
    pub model: Option<String>,
    /// The conversation started with it is private.
    pub private: Option<Private>,
    /// The assistant gets to know the person.
    pub introduction: bool,
    /// The request whose message this one says in other words.
    pub edits: Option<String>,
    /// Nothing of what the person gives every request (`bragnan settings set usual-…`).
    pub plain: bool,
}

/// How much a message is thought about before it is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Think {
    /// Answered at once, with no thinking or as little as the model allows
    Quick,
    /// Thought about longer than usual: slower, and it costs more
    Deep,
}

impl Think {
    /// As the API says it.
    fn said(self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Deep => "deep",
        }
    }
}

/// What a private conversation may use of the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Private {
    /// Answered with what Bragnan knows of you; nothing is remembered
    Memory,
    /// Nothing about you is given to the model
    Blank,
}

impl Private {
    /// As the API says it.
    fn said(self) -> &'static str {
        match self {
            Self::Memory => "with_memory",
            Self::Blank => "blank",
        }
    }
}

/// The private conversations that are still there, or deletes one or all of them.
pub async fn private_talks(client: &mut Client, delete: Option<&str>, all: bool, out: Out) -> Result<()> {
    const PATH: &str = "/api/v1/private-requests";
    if all {
        client.call(Method::DELETE, PATH, None).await?;
        out.done(&json!({ "deleted": "all" }), "Deleted, all of them.");
        return Ok(());
    }
    let there = client.get(PATH).await?;
    let list = rows(&there["conversations"]);
    if let Some(said) = delete {
        let one = pick(list, said, "conversation_id", "conversation_id")?;
        let id = text(one, "conversation_id");
        client
            .call(Method::DELETE, &format!("{PATH}/{}", part(id)), None)
            .await?;
        out.done(&json!({ "deleted": id }), "Deleted.");
        return Ok(());
    }
    let table = list
        .iter()
        .map(|c| {
            let how = if text(c, "private") == "blank" {
                "blank"
            } else {
                "memory"
            };
            vec![
                things::tail(text(c, "conversation_id")),
                things::when(c, "last_at"),
                things::when(c, "deleted_at"),
                how.to_owned(),
            ]
        })
        .collect();
    out.list(
        &there,
        &["ID", "LAST MESSAGE", "DELETED", "HOW"],
        table,
        "No private conversation is left.",
    );
    Ok(())
}

/// How `ask` ended, for a script.
pub const FAILED: u8 = 1;
pub const WAITS: u8 = 3;
pub const LEFT: u8 = 130;

/// The most a pipe can add to a message; more is a file.
const PIPED_BYTES: u64 = 64 * 1024;

pub async fn topic(client: &mut Client, said: &str) -> Result<(String, String)> {
    let all = client.get("/api/v1/memory/contexts?limit=200").await?;
    let one = pick(rows(&all), said, "id", "title")?;
    Ok((text(one, "id").to_owned(), clean(text(one, "title"))))
}

pub async fn topics(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get("/api/v1/memory/contexts?limit=200").await?;
    let table = rows(&all)
        .iter()
        .map(|c| {
            let active = clean(text(c, "last_active_at")).chars().take(10).collect();
            vec![things::tail(text(c, "id")), active, short(text(c, "title"), 80)]
        })
        .collect();
    out.list(&all, &["ID", "ACTIVE", "TOPIC"], table, "No topic yet.");
    Ok(())
}

/// A model in a list, with the day its service stops it.
fn named(m: &Value) -> String {
    let (name, ends) = (clean(text(m, "model")), clean(text(m, "ends")));
    if ends.is_empty() {
        name
    } else {
        format!("{name} (ends {ends})")
    }
}

/// The model a person names, as the API wants it.
pub async fn model(client: &mut Client, said: &str) -> Result<Value> {
    let choice = client.get("/api/v1/models/choice").await?;
    ensure!(
        choice["allowed"] == true,
        "choosing a model is turned off on this Bragnan"
    );
    let models = rows(&choice["models"]);
    ensure!(!models.is_empty(), "no model can be chosen here");
    let one = pick(models, said, "model", "model").with_context(|| {
        let all: Vec<String> = models.iter().map(named).collect();
        format!("models: {}", all.join(", "))
    })?;
    Ok(json!({ "provider_id": one["provider_id"], "model": one["model"] }))
}

/// Sends a message; the ids of its request and of its conversation.
pub async fn say(
    client: &mut Client,
    message: &str,
    with: &With,
    conversation: Option<&str>,
) -> Result<(String, String)> {
    let mut attachments = Vec::new();
    for path in &with.files {
        let kept = things::send(client, path, None, "&for_message=true").await?;
        attachments.push(kept["id"].clone());
    }
    let mut body = json!({
        "text": message, "attachments": attachments, "new_topic": with.new, "research": with.deep,
        "thinking": with.think.map(Think::said), "urgent": with.urgent, "check": with.check, "fast": with.fast,
        "goal": with.goal,
        "accept_all": with.accept,
        "conversation_id": conversation, "private": with.private.map(Private::said),
        "introduction": with.introduction, "edits": with.edits, "usual": !with.plain,
        "budget_micros": with.budget.map(micros), "time_limit_min": with.minutes,
    });
    if let Some(said) = &with.topic {
        body["context_id"] = topic(client, said).await?.0.into();
    }
    if let Some(said) = &with.model {
        body["model"] = model(client, said).await?;
    }
    let made = client.post("/api/v1/runs", &body).await?;
    let run = &made["run"];
    ensure!(run["id"].is_string(), "the server's answer cannot be read");
    if text(run, "advice") == "urgent" && std::io::stderr().is_terminal() {
        eprintln!(
            "In a hurry? To let it go before your others: bragnan requests urgent {}",
            things::tail(text(run, "id"))
        );
    }
    Ok((
        text(run, "id").to_owned(),
        text(run, "conversation_id").to_owned(),
    ))
}

/// An amount as the API counts it: in millionths.
#[allow(clippy::cast_possible_truncation)] // An amount of money, far from the limits of the type.
fn micros(amount: f64) -> i64 {
    (amount * 1e6).round() as i64
}

/// An amount of money above zero, with a point or a comma.
pub fn amount(said: &str) -> Result<f64, String> {
    let read = said.replace(',', ".").parse::<f64>().ok();
    read.filter(|a| a.is_finite() && *a > 0.0)
        .ok_or_else(|| "an amount above zero, as 2 or 0.50".to_owned())
}

/// `2`, or `2 30`: an amount, and minutes.
fn budget(said: &str) -> Option<(f64, Option<i32>)> {
    let mut parts = said.split_whitespace();
    let amount = amount(parts.next()?).ok()?;
    let minutes = parts.next().map(str::parse::<i32>).transpose().ok()?;
    (minutes.is_none_or(|m| m > 0) && parts.next().is_none()).then_some((amount, minutes))
}

/// The person's language, for what the server's words say in an answer.
pub async fn language(client: &mut Client) -> Result<String> {
    let me = client.get("/api/v1/me").await?;
    Ok(text(&me["user"], "locale").to_owned())
}

/// The message, with what a pipe gives below it.
pub fn whole(said: &str) -> Result<String> {
    if std::io::stdin().is_terminal() {
        return Ok(said.trim().to_owned());
    }
    let mut piped = String::new();
    std::io::stdin()
        .take(PIPED_BYTES + 1)
        .read_to_string(&mut piped)
        .context("what the pipe gives is not text: send it as a file with --file")?;
    ensure!(
        piped.len() as u64 <= PIPED_BYTES,
        "that is a lot for a message: put it in a file and send it with --file"
    );
    Ok(joined(said, &piped))
}

fn joined(said: &str, piped: &str) -> String {
    let (said, piped) = (said.trim(), piped.trim_end());
    if said.is_empty() || piped.trim().is_empty() {
        return format!("{said}{}", piped.trim());
    }
    // Longer than any fence inside.
    let mut fence = "```".to_owned();
    while piped.contains(&fence) {
        fence.push('`');
    }
    format!("{said}\n\n{fence}\n{piped}\n{fence}")
}

fn code(end: End) -> u8 {
    match end {
        End::Done => 0,
        End::Failed => FAILED,
        End::Waits => WAITS,
        End::Left => LEFT,
    }
}

/// How to do here what an answer proposes with a button in the app (ADR-0230). `talking`: in a conversation.
fn advised(answer: &str, request: &str, talking: bool) -> Option<String> {
    Some(match (bragnan_views::advised(answer)?, talking) {
        ("think", true) => "To let it think longer: /think deep, then your message".to_owned(),
        ("think", false) => "To let it think longer: bragnan ask --think deep MESSAGE".to_owned(),
        ("research", true) => "For a deep research: /deep, then your message".to_owned(),
        ("research", false) => "For a deep research: bragnan ask --deep MESSAGE".to_owned(),
        ("goal", true) => "To have it go on by itself until it is done: /goal, then your message".to_owned(),
        ("goal", false) => {
            "To have it go on by itself until it is done: bragnan ask --goal MESSAGE".to_owned()
        }
        ("automate", _) => "To have it come by itself: ask for it, with a day and an hour".to_owned(),
        _ => format!(
            "To ask other models: bragnan requests compare {} --model NAME",
            things::tail(request)
        ),
    })
}

/// Follows a request to its end, and says what is left to do.
pub async fn watch(client: &mut Client, id: &str, steps: bool, out: Out) -> Result<u8> {
    let locale = language(client).await?;
    let look = Look {
        ink: out.ink,
        locale: &locale,
        steps: steps && !out.json,
        quiet: out.json,
    };
    let (run, end) = follow(client, id, &look).await?;
    if out.json {
        println!(
            "{}",
            json_text(&json!({ "run_id": id, "status": run.status, "text": run.text, "error": run.error }))
        );
    }
    let short = things::tail(id);
    match end {
        End::Left => eprintln!(
            "\nIt goes on without this terminal. To come back to it: bragnan requests follow {short}"
        ),
        End::Waits if run.status == "paused" => eprintln!("It is paused: bragnan requests resume {short}"),
        End::Waits => eprintln!("It waits for your answer: bragnan inbox --answer"),
        End::Failed if matches!(run.status.as_str(), "failed" | "cancelled") => {
            eprintln!("To go on with it: bragnan requests retry {short}");
        }
        End::Done if !out.json => {
            if let Some(how) = advised(&run.text, id, false) {
                eprintln!("{}", out.ink.quiet(&how));
            }
        }
        End::Done | End::Failed => {}
    }
    Ok(code(end))
}

pub async fn once(client: &mut Client, said: &str, with: &With, detach: bool, out: Out) -> Result<u8> {
    let message = whole(said)?;
    ensure!(
        !message.is_empty(),
        "say what you want, such as: bragnan ask \"What is on today?\""
    );
    let (id, _) = say(client, &message, with, None).await?;
    if detach {
        out.done(
            &json!({ "run_id": id }),
            &format!("Asked. Its answer: bragnan requests follow {}", things::tail(&id)),
        );
        return Ok(0);
    }
    watched(client, &id, out).await
}

/// Follows a request that another command started, until its answer.
pub async fn watched(client: &mut Client, id: &str, out: Out) -> Result<u8> {
    watch(client, id, std::io::stderr().is_terminal(), out).await
}

/// A language as somebody says it: its code, or its English name.
fn spoken(said: &str) -> Result<&'static str> {
    let said = said.trim();
    reference::languages()
        .find(|l| l.code.eq_ignore_ascii_case(said) || l.name.eq_ignore_ascii_case(said))
        .map(|l| l.code.as_str())
        .with_context(|| {
            format!(
                "no language “{}”: say its English name, or its code of two letters",
                clean(said)
            )
        })
}

/// Says in another language what somebody says: these words, or a line at a time until the last one.
pub async fn interpret(
    client: &mut Client,
    from: Option<&str>,
    to: &str,
    said: &str,
    out: Out,
) -> Result<u8> {
    let to = spoken(to)?;
    let from = match from {
        Some(from) => spoken(from)?.to_owned(),
        None => language(client).await?,
    };
    ensure!(from != to, "choose two different languages");
    let mut talk: Option<String> = None;
    if !said.trim().is_empty() || !std::io::stdin().is_terminal() {
        let words = whole(said)?;
        ensure!(!words.is_empty(), "say what to interpret");
        return interpreted(client, &from, to, &words, &mut talk, out).await;
    }
    if !out.json {
        eprintln!("{}", out.ink.quiet("One line at a time. An empty line ends it."));
    }
    loop {
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line)? == 0 || line.trim().is_empty() {
            return Ok(0);
        }
        let ended = interpreted(client, &from, to, line.trim(), &mut talk, out).await?;
        if ended != 0 {
            return Ok(ended);
        }
    }
}

/// One thing said. `talk` is the conversation of what was said before.
async fn interpreted(
    client: &mut Client,
    from: &str,
    to: &str,
    words: &str,
    talk: &mut Option<String>,
    out: Out,
) -> Result<u8> {
    let asked = json!({ "text": words, "from": from, "to": to, "conversation_id": talk });
    let begun = client.post("/api/v1/voice/interpret", &asked).await?;
    *talk = Some(text(&begun["run"], "conversation_id").to_owned());
    watch(client, text(&begun["run"], "id"), false, out).await
}

/// The answers of several models to the message of a request, one after the other, with what each one cost.
pub async fn compare(
    client: &mut Client,
    said: Option<&str>,
    models: &[String],
    keep: Option<usize>,
    out: Out,
) -> Result<()> {
    let run = things::request(client, said).await?;
    let path = format!("/api/v1/runs/{}/compare", part(&run));
    if !models.is_empty() {
        let mut asked = Vec::new();
        for said in models {
            asked.push(model(client, said).await?);
        }
        client.post(&path, &json!({ "models": asked })).await?;
        if !out.json {
            eprintln!("{}", out.ink.quiet("They answer. This takes a moment."));
        }
    }
    let mut answers = client.get(&path).await?;
    if let Some(number) = keep {
        let one = number
            .checked_sub(1)
            .and_then(|n| rows(&answers).get(n))
            .with_context(|| format!("there is no answer {number}"))?;
        ensure!(text(one, "status") == "succeeded", "this answer is not there yet");
        let id = text(one, "run_id");
        client
            .call(Method::POST, &format!("/api/v1/runs/{}/version", part(id)), None)
            .await?;
        out.done(one, "The conversation goes on from this answer.");
        return Ok(());
    }
    let over = |a: &Value| matches!(text(a, "status"), "succeeded" | "failed" | "cancelled");
    // Ctrl+C leaves: they answer all the same.
    while !models.is_empty() && !rows(&answers).iter().all(over) {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        answers = client.get(&path).await?;
    }
    if out.json {
        println!("{}", json_text(&answers));
        return Ok(());
    }
    for (n, a) in rows(&answers).iter().enumerate() {
        let name = match text(a, "model") {
            "" => "your usual model".to_owned(),
            name => clean(name),
        };
        let tokens =
            a["tokens_in"].as_i64().unwrap_or_default() + a["tokens_out"].as_i64().unwrap_or_default();
        let facts = format!(
            "{}. {name} · {:.4} · {tokens} tokens · {} s{}",
            n + 1,
            a["spent_micros"].as_f64().unwrap_or_default() / 1e6,
            a["worked_ms"].as_i64().unwrap_or_default() / 1000,
            if a["waits"] == true {
                ""
            } else {
                " · in the conversation"
            }
        );
        eprintln!("{}", out.ink.quiet(&facts));
        if text(a, "status") == "succeeded" {
            let id = text(a, "run_id");
            let answer = client.get(&format!("/api/v1/runs/{}/answer", part(id))).await?;
            println!("{}\n", clean(text(&answer, "markdown")));
        } else {
            eprintln!("{}\n", clean(text(a, "status")).replace('_', " "));
        }
    }
    if rows(&answers).len() > 1 {
        let short = things::tail(&run);
        eprintln!("To go on with one: bragnan requests compare {short} --keep NUMBER");
    }
    Ok(())
}

// ── A conversation ──────────────────────────────────────────────────────────

/// What `/start` asks. This program speaks English; the answer does not have to.
const START: &str = "I do not know where to begin. Get to know me, in the language of my account.";

const HELP: &str = "\
/start          you do not know where to begin: your assistant gets to know you in a few questions
/new            the next message starts a new topic
/topic <name>   talk about this topic; without a name, let your assistant choose
/edit <message>  ask your last message again in these words: the answer starts from there
/back           return to the version of the conversation before your last /edit
/move [topic]   file the last request under another topic; without a name, undo or accept what was said
/attach <file>  send a file of this computer with the next message
/private [blank]  a private conversation from the next message; blank: without anything about you
/model <name>   the model of the next messages; without a name, your usual one
/deep           the next message is a deep research
/think <how>    quick: the next message is answered at once; deep: it is thought about longer, and costs more
/urgent         the next message cannot wait: your other requests stop, and go on by themselves after it
/accept [off]   in this conversation, your assistant stops asking before it acts, but for a few things such as paying
/check          the next answer is checked against what you asked, and corrected, before you get it
/fast [off]     a quick answer, with less checked: for the request at work, or else for the next message
/goal           the next message is a goal: your assistant goes on by itself, turn after turn, until it is reached
/plain          the next message goes without what you usually give your requests (bragnan settings)
/budget <amount> [minutes]  the most the next request may spend, and how long it may work
/stop           stop the last request
/sources        the pages the last answer comes from
/open [screen]  open the app, or one of its screens
/quit           leave (Ctrl+D). Requests go on without this terminal
Alone, the number of a proposed answer sends it. A \\ at the end of a line goes on to the next.";

/// What a line typed in a conversation is.
#[derive(Debug, PartialEq, Eq)]
enum Line<'a> {
    Nothing,
    Order(&'a str, &'a str),
    Say(String),
    /// A proposed answer that needs something before it is sent.
    Fill(Proposed),
}

fn read<'a>(line: &'a str, proposed: &[Proposed]) -> Line<'a> {
    let line = line.trim();
    if line.is_empty() {
        return Line::Nothing;
    }
    // A path or a fraction is a message: an order is one word of letters.
    if let Some(order) = line.strip_prefix('/') {
        let (name, rest) = order.split_once(char::is_whitespace).unwrap_or((order, ""));
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic()) {
            return Line::Order(name, rest.trim());
        }
    }
    let number = line.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
    match number.and_then(|n| proposed.get(n)) {
        Some(p) if p.asks.is_empty() => Line::Say(p.label.clone()),
        Some(p) => Line::Fill(p.clone()),
        None => Line::Say(line.to_owned()),
    }
}

/// A proposed answer with what the person gave for it, a line each; nothing when they gave nothing.
fn filled(chosen: &Proposed, given: &[String]) -> Option<String> {
    let lines: Vec<String> = chosen
        .asks
        .iter()
        .zip(given)
        .filter(|(_, g)| !g.trim().is_empty())
        .map(|(ask, g)| match ask.trim_end().ends_with([':', '?']) {
            true => format!("{} {}", ask.trim_end(), g.trim()),
            false => format!("{ask}: {}", g.trim()),
        })
        .collect();
    (!lines.is_empty()).then(|| format!("{}\n{}", chosen.label, lines.join("\n")))
}

struct Chat {
    with: With,
    locale: String,
    conversation: Option<String>,
    last: Option<String>,
    proposed: Vec<Proposed>,
    /// The last request before each message that was asked again, the latest last.
    versions: Vec<String>,
    /// Where the last message was filed by itself, or could be.
    filed: Option<Filed>,
}

impl Chat {
    /// False to leave.
    async fn order(&mut self, client: &mut Client, name: &str, rest: &str, ink: Ink) -> Result<bool> {
        let said = |text: &str| eprintln!("{}", ink.quiet(text));
        match name {
            "quit" | "exit" | "q" => return Ok(false),
            "help" => said(HELP),
            "private" => {
                self.with.private = Some(match rest {
                    "" | "memory" => Private::Memory,
                    "blank" => Private::Blank,
                    _ => bail!("/private, or /private blank"),
                });
                self.with.new = true;
                self.with.topic = None;
                said(
                    "The next message starts a private conversation: it is deleted by itself. /new leaves it.",
                );
            }
            "start" => {
                self.with = With {
                    new: true,
                    introduction: true,
                    model: self.with.model.take(),
                    ..With::default()
                };
                eprintln!("{}", ink.quiet(START));
                self.message(client, START, ink).await?;
            }
            "new" => {
                self.with.new = true;
                self.with.private = None;
                self.with.topic = None;
                said("The next message starts a new topic.");
            }
            "topic" if rest.is_empty() => {
                self.with.topic = None;
                said("Your assistant files your messages itself.");
            }
            "topic" => {
                let (id, title) = topic(client, rest).await?;
                self.with.topic = Some(id);
                self.with.new = false;
                said(&format!("About “{title}”."));
            }
            "move" => {
                let id = self.last.as_deref().context("nothing was asked here yet")?;
                let to = match (rest.is_empty(), &self.filed) {
                    (false, _) => match topic(client, rest).await {
                        Ok((topic, _)) => json!({ "context_id": topic }),
                        // Not one of theirs: a new one.
                        Err(_) => json!({ "title": rest }),
                    },
                    (true, Some(filed)) => filed.back(),
                    (true, None) => bail!("say where: /move TOPIC"),
                };
                let moved = client
                    .post(&format!("/api/v1/runs/{}/topic", part(id)), &to)
                    .await?;
                self.filed = None;
                said(&format!("Now under “{}”.", clean(text(&moved, "title"))));
            }
            "edit" => {
                let last = self.last.clone().context("nothing was asked here yet")?;
                ensure!(!rest.is_empty(), "say it in other words: /edit MESSAGE");
                self.with.edits = Some(last.clone());
                let sent = self.message(client, rest, ink).await;
                self.with.edits = None;
                if self.last.as_ref() != Some(&last) {
                    self.versions.push(last);
                }
                sent?;
            }
            "back" => {
                let id = self.versions.last().context("no message was changed here")?;
                client
                    .call(Method::POST, &format!("/api/v1/runs/{}/version", part(id)), None)
                    .await?;
                self.last = self.versions.pop();
                self.proposed.clear();
                self.filed = None;
                said("Back to the version before. What you ask now goes on from it.");
            }
            "attach" => {
                let path = Path::new(rest);
                ensure!(path.is_file(), "no such file: {}", clean(rest));
                self.with.files.push(path.to_owned());
                let n = self.with.files.len();
                if n == 1 {
                    said("It goes with your next message.");
                } else {
                    said(&format!(
                        "It goes with your next message, as file {n}: write “file {n}” to talk about it."
                    ));
                }
            }
            "model" if rest.is_empty() => {
                self.with.model = None;
                said("Your usual model.");
            }
            "model" => {
                let chosen = model(client, rest).await?;
                self.with.model = Some(text(&chosen, "model").to_owned());
                said(&format!(
                    "{} answers the next messages.",
                    clean(text(&chosen, "model"))
                ));
            }
            "deep" => {
                self.with.deep = true;
                said("The next message is a deep research.");
            }
            "urgent" => {
                self.with.urgent = true;
                said("The next message goes first; your other requests go on by themselves after it.");
            }
            "accept" => {
                let on = match rest {
                    "" => true,
                    "off" => false,
                    _ => bail!("say /accept or /accept off"),
                };
                match self.last.as_deref().filter(|_| self.conversation.is_some()) {
                    // What waits there goes on at once.
                    Some(id) => things::accept_all(client, id, on).await?,
                    None => self.with.accept = Some(on),
                }
                said(if on {
                    "In this conversation, your assistant acts without asking you, but for a few things such as paying. \
                     /accept off takes it back."
                } else {
                    "Your assistant asks you again before it acts."
                });
            }
            "check" => {
                self.with.check = true;
                said("The next answer is checked before you get it. It takes longer and costs more.");
            }
            "fast" => {
                let on = match rest {
                    "" => true,
                    "off" => false,
                    _ => bail!("say /fast or /fast off"),
                };
                let working = match self.last.as_deref() {
                    Some(id) => things::fast(client, id, on).await?,
                    None => false,
                };
                self.with.fast = on && !working;
                said(match (on, working) {
                    (true, true) => "It answers as soon as it can, with what it has found.",
                    (true, false) => "The next message gets a quick answer, with less checked.",
                    (false, true) => "It takes the time it needs.",
                    (false, false) => "The next message takes the time it needs.",
                });
            }
            "goal" => {
                self.with.goal = true;
                said(
                    "The next message is a goal: it goes on by itself until it is reached. bragnan goals: where it stands.",
                );
            }
            "plain" => {
                self.with.plain = true;
                said("The next message goes without what you usually give your requests.");
            }
            "think" => {
                let how = <Think as clap::ValueEnum>::from_str(rest, true)
                    .map_err(|_| anyhow::anyhow!("say /think quick or /think deep"))?;
                self.with.think = Some(how);
                said(match how {
                    Think::Quick => "The next message is answered at once, when the model allows it.",
                    Think::Deep => "The next message is thought about longer, when the model allows it.",
                });
            }
            "budget" => {
                let (amount, minutes) = budget(rest)
                    .context("say how much: /budget 2, or /budget 2 30 for 30 minutes at most")?;
                (self.with.budget, self.with.minutes) = (Some(amount), minutes);
                said(&match minutes {
                    Some(m) => {
                        format!("The next request spends {amount} at most, and works {m} minutes at most.")
                    }
                    None => format!("The next request spends {amount} at most."),
                });
            }
            "stop" => {
                let id = self.last.as_deref().context("nothing was asked here yet")?;
                client
                    .call(Method::POST, &format!("/api/v1/runs/{}/cancel", part(id)), None)
                    .await?;
                said("Stopped.");
            }
            "sources" => {
                let id = self.last.clone().context("nothing was asked here yet")?;
                things::sources(client, Some(&id), Out { json: false, ink }).await?;
            }
            "open" => {
                let url = format!("{}{}", client.site(), places::address(rest)?);
                if !places::open(&url)? {
                    said(&url);
                }
            }
            _ => bail!("no such order: /help lists them"),
        }
        Ok(true)
    }

    async fn message(&mut self, client: &mut Client, message: &str, ink: Ink) -> Result<()> {
        let (id, conversation) = say(client, message, &self.with, self.conversation.as_deref()).await?;
        self.conversation = Some(conversation);
        self.last = Some(id.clone());
        // These were for one message.
        self.with.files.clear();
        (self.with.new, self.with.deep, self.with.introduction) = (false, false, false);
        self.with.plain = false;
        (self.with.think, self.with.urgent) = (None, false);
        (self.with.check, self.with.goal, self.with.fast) = (false, false, false);
        // Its conversation keeps it.
        self.with.accept = None;
        (self.with.budget, self.with.minutes) = (None, None);
        let look = Look {
            ink,
            locale: &self.locale,
            steps: true,
            quiet: false,
        };
        let (run, end): (Run, End) = follow(client, &id, &look).await?;
        self.proposed = choices(&run.text, &self.locale);
        if let Some(filed) = &run.filed {
            eprintln!("{}", ink.quiet(&filed.said()));
        }
        self.filed.clone_from(&run.filed);
        match end {
            End::Left => eprintln!("\n{}", ink.quiet("It goes on. /stop stops it.")),
            End::Waits => eprintln!("{}", ink.quiet("It waits for you: bragnan inbox --answer")),
            End::Done | End::Failed => {
                if let Some(how) = advised(&run.text, &id, true) {
                    eprintln!("{}", ink.quiet(&how));
                }
            }
        }
        Ok(())
    }
}

pub async fn chat(client: &mut Client, store: &Store, with: With, ink: Ink) -> Result<()> {
    ensure!(
        ask::someone(),
        "a conversation needs a terminal: in a script, use `bragnan ask`"
    );
    let mut chat = Chat {
        locale: language(client).await?,
        with,
        conversation: None,
        last: None,
        proposed: Vec::new(),
        versions: Vec::new(),
        filed: None,
    };
    if let Some(said) = chat.with.topic.take() {
        chat.with.topic = Some(topic(client, &said).await?.0);
    }
    eprintln!(
        "{}",
        ink.quiet(&format!(
            "{}: /help lists what you can do, Ctrl+D leaves.",
            client.site()
        ))
    );
    let mut editor = rustyline::DefaultEditor::new()?;
    let history = store.beside("history");
    if !history.exists() {
        private().open(&history).ok();
    }
    editor.load_history(&history).ok();
    let mut before = String::new();
    loop {
        let prompt = if before.is_empty() { "› " } else { "… " };
        let line = match tokio::task::block_in_place(|| editor.readline(prompt)) {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => {
                before.clear();
                continue;
            }
            Err(ReadlineError::Eof) => break,
            Err(e) => return Err(e.into()),
        };
        if let Some(start) = line.strip_suffix('\\') {
            before.push_str(start);
            before.push('\n');
            continue;
        }
        let line = std::mem::take(&mut before) + &line;
        if !line.trim().is_empty() {
            editor.add_history_entry(line.trim()).ok();
            editor.append_history(&history).ok();
        }
        let done = match read(&line, &chat.proposed) {
            Line::Nothing => Ok(true),
            Line::Order(name, rest) => chat.order(client, name, rest, ink).await,
            // What the answer needs is asked first; nothing given, nothing is sent.
            Line::Fill(chosen) => {
                let mut given = Vec::new();
                for ask in &chosen.asks {
                    let prompt = format!("{}: ", clean(ask).trim_end_matches([':', ' ']));
                    match tokio::task::block_in_place(|| editor.readline(&prompt)) {
                        Ok(text) => given.push(text),
                        Err(_) => break,
                    }
                }
                match filled(&chosen, &given) {
                    Some(message) => {
                        let sent = chat.message(client, &message, ink).await;
                        println!();
                        sent.map(|()| true)
                    }
                    None => Ok(true),
                }
            }
            Line::Say(message) => {
                let sent = chat.message(client, &message, ink).await;
                println!();
                sent.map(|()| true)
            }
        };
        match done {
            Ok(true) => {}
            Ok(false) => break,
            // What was refused leaves the conversation open; without a session there is none.
            Err(e) if client.gone() => return Err(e),
            Err(e) => {
                let why = e
                    .downcast_ref::<Refused>()
                    .map_or_else(|| format!("{e:#}"), ToString::to_string);
                eprintln!("{}", ink.warning(&clean(&why)));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn each_advice_says_how_to_follow_it_here() {
        let told = |way: &str| {
            let answer =
                format!("Sunny.\n\n```view:advice\n{{\"way\": \"{way}\", \"why\": \"It helps.\"}}\n```");
            advised(&answer, "0193", true).unwrap_or_default()
        };
        assert!(told("think").contains("/think deep") && told("research").contains("/deep"));
        assert!(told("compare").contains("requests compare"));
        assert!(told("goal").contains("/goal"));
        assert!(told("automate").contains("a day and an hour"));
    }

    /// The same words do the same thing in every message box: contracts/commands.json has them all.
    #[test]
    fn the_orders_are_those_of_the_contract() {
        let contract: Value = serde_json::from_str(include_str!("../../../contracts/commands.json")).unwrap();
        let known: std::collections::BTreeSet<&str> = contract["commands"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["where"].as_array().unwrap().contains(&json!("terminal")))
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        // `/help` is what shows this list.
        let told = HELP
            .lines()
            .filter_map(|l| l.strip_prefix('/')?.split_whitespace().next())
            .chain(["help"])
            .collect();
        assert_eq!(known, told);
    }

    #[test]
    fn a_budget_is_an_amount_and_minutes() {
        assert_eq!(budget("2"), Some((2.0, None)));
        assert_eq!(budget("0,5 30"), Some((0.5, Some(30))));
        for wrong in ["", "a lot", "-1", "0", "2 0", "2 30 1", "inf"] {
            assert_eq!(budget(wrong), None, "{wrong}");
        }
        assert_eq!(micros(0.5), 500_000);
    }

    #[test]
    fn a_model_that_ends_says_when() {
        assert_eq!(
            named(&json!({ "model": "a", "ends": "2027-02-10" })),
            "a (ends 2027-02-10)"
        );
        assert_eq!(named(&json!({ "model": "a", "ends": null })), "a");
    }

    #[test]
    fn what_a_pipe_gives_stays_apart() {
        assert_eq!(joined("Why?", ""), "Why?");
        assert_eq!(joined("", "a question\n"), "a question");
        assert_eq!(joined("Why?", "error 1\n"), "Why?\n\n```\nerror 1\n```");
        assert_eq!(joined("Why?", "```\nx\n```"), "Why?\n\n````\n```\nx\n```\n````");
    }

    #[test]
    fn a_line_is_an_order_an_answer_or_a_message() {
        let answer = |label: &str, asks: &[&str]| Proposed {
            label: label.into(),
            asks: asks.iter().map(|a| (*a).to_owned()).collect(),
        };
        let mine = answer("Here is my address", &["Email", "Since when?"]);
        let proposed = [answer("Red", &[]), answer("Blue", &[]), mine.clone()];
        assert_eq!(read("3", &proposed), Line::Fill(mine.clone()));
        assert_eq!(
            filled(&mine, &["ada@example.test ".into(), "May".into()]).as_deref(),
            Some("Here is my address\nEmail: ada@example.test\nSince when? May")
        );
        assert_eq!(filled(&mine, &[" ".into()]), None);
        assert_eq!(read(" /topic The trip ", &[]), Line::Order("topic", "The trip"));
        assert_eq!(
            read("/etc/hosts is odd", &[]),
            Line::Say("/etc/hosts is odd".into())
        );
        assert_eq!(read("2", &proposed), Line::Say("Blue".into()));
        assert_eq!(read("4", &proposed), Line::Say("4".into()));
        assert_eq!(read("0", &proposed), Line::Say("0".into()));
        assert_eq!(read("  ", &proposed), Line::Nothing);
    }
}
