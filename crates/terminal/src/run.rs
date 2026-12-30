//! A request while the assistant works on it: its actions as they happen, its answer as it is written, and
//! what it asks, answered where one writes.

// cspell:ignore yrhan yrhaon

use std::io::Write as _;

use anyhow::Result;
use bragnan_core::blocks::Blocked;
use bragnan_views::live;
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::show::{self, Ink, clean, short};
use bragnan_paired::http::{Client, part};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub id: String,
    /// The request it belongs to, when the list says it.
    pub run: Option<String>,
    pub title: String,
    pub risk: String,
    pub summary: String,
    pub can_remember: bool,
    /// The connected service it goes to, and whether everything of it can be allowed for good (ADR-0225).
    pub service: Option<(String, bool)>,
    /// The automation that asks, and will again at each run (ADR-0268).
    pub automation: Option<String>,
    /// Asked because of an address that nobody gave: a longer answer is about any address.
    pub address: bool,
    /// Asked because of a doubt: a longer answer means no second look.
    pub doubt: bool,
    pub site: Option<String>,
    /// Why it asks beyond its own rule, when that needs care.
    pub why: Option<String>,
    /// Those asked at the same time share it.
    pub batch: String,
    pub search_missing: bool,
    /// What a connected service asks, instead of an approval (ADR-0164).
    pub question: Option<Value>,
}

/// Why it asks whatever was allowed before (ADR-0195, ADR-0196).
fn why(a: &Value) -> Option<String> {
    let detail = text(&a["reason_detail"]);
    Some(match (a["reason"].as_str()?, detail.as_deref()) {
        ("secret", Some("private_key")) => "It would send a private key.".into(),
        ("secret", Some("card")) => "It would send the number of a payment card.".into(),
        ("secret", _) => "It would send the key of a service.".into(),
        ("trap", _) => "This request read a text made to steer Bragnan: look closely at what leaves.".into(),
        ("second_opinion", Some(why)) => {
            format!("A second look found that it may not be what you asked: {why}")
        }
        ("second_opinion", None) => "Nothing could check that this is what you asked.".into(),
        ("own_check", Some(why)) => format!("A check asks you: {why}"),
        ("own_check_failed", Some(name)) => {
            format!("The check “{name}” did not work, so you decide.")
        }
        _ => return None,
    })
}

impl Approval {
    /// As `/api/v1/approvals` lists it.
    pub fn listed(a: &Value) -> Option<Self> {
        Some(Self::read(text(&a["id"])?, text(&a["title"])?, a))
    }

    /// What the list and the event say alike.
    fn read(id: String, title: String, a: &Value) -> Self {
        Self {
            title,
            risk: text(&a["risk"]).unwrap_or_else(|| "sensitive".into()),
            summary: text(&a["summary"]).unwrap_or_default(),
            can_remember: a["can_remember"] == true,
            service: text(&a["service"]["name"]).map(|name| (name, a["service"]["always"] == true)),
            automation: text(&a["automation"]),
            address: a["reason"] == "unknown_address",
            doubt: a["reason"] == "second_opinion",
            site: text(&a["site"]),
            why: why(a),
            batch: text(&a["batch_id"]).unwrap_or_else(|| id.clone()),
            search_missing: a["search_missing"] == true,
            run: text(&a["run_id"]),
            question: a.get("question").filter(|q| q.is_object()).cloned(),
            id,
        }
    }
}

/// A request that joined another topic by itself, or could (ADR-0116).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filed {
    pub title: String,
    /// Where it was before: its id and its title.
    pub from: Option<(String, String)>,
    /// The title of a topic of its own.
    pub apart: Option<String>,
    /// The topic it could go to, and its id when there is one.
    pub proposed: Option<(Option<String>, String)>,
}

impl Filed {
    /// What `context.routed` says, when there is something to undo or to accept.
    fn read(p: &Value) -> Option<Self> {
        let filed = Self {
            title: text(&p["title"])?,
            from: text(&p["from"]["id"]).zip(text(&p["from"]["title"])),
            apart: text(&p["apart"]),
            proposed: text(&p["proposed"]["title"]).map(|title| (text(&p["proposed"]["context_id"]), title)),
        };
        (filed.from.is_some() || filed.apart.is_some() || filed.proposed.is_some()).then_some(filed)
    }

    pub fn said(&self) -> String {
        let title = clean(&self.title);
        match (&self.proposed, &self.from) {
            (Some((_, to)), _) => format!(
                "This looks like another topic: “{}”. /move files it there.",
                clean(to)
            ),
            (_, Some((_, from))) => format!(
                "Filed under “{title}”. /move puts it back under “{}”.",
                clean(from)
            ),
            _ => format!("Filed under “{title}”. /move gives it a topic of its own."),
        }
    }

    /// Where `/move` alone sends it.
    pub fn back(&self) -> Value {
        match (&self.proposed, &self.from) {
            (Some((Some(id), _)), _) | (None, Some((id, _))) => json!({ "context_id": id }),
            (Some((None, title)), _) => json!({ "title": title }),
            _ => json!({ "title": self.apart.as_deref().unwrap_or(&self.title) }),
        }
    }
}

/// What the events said so far, as on the phone (`packages/client/src/run.ts`).
#[derive(Debug, Default)]
pub struct Run {
    pub status: String,
    pub text: String,
    pub error: Option<String>,
    /// What the model failed at, in plain words, when it is why.
    pub trouble: Option<&'static str>,
    /// The pictures its model could not read, and which one reads them (ADR-0145).
    pub unseen: Option<String>,
    /// The limit it waits at, with what it found.
    pub limit: Option<String>,
    /// It lets an urgent request go first (ADR-0172), and goes on by itself.
    gives_way: bool,
    steps: Vec<(String, String)>,
    pub approvals: Vec<Approval>,
    /// The settings it proposed to change (ADR-0140).
    pub proposals: Vec<String>,
    /// The results a connected server shows in a screen of its own (ADR-0165).
    pub screens: Vec<String>,
    /// Where it was filed by itself, or could be.
    pub filed: Option<Filed>,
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
    /// A step waits for a place: for what, and what can be done (ADR-0142).
    Waits(String),
    /// What it thought, or said before its actions (ADR-0236): what was written is no answer any more.
    Aloud {
        thought: bool,
        text: String,
    },
    /// The answer grew, or was replaced.
    Text,
    /// It waits for the person, or is over.
    Stop,
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

/// What is told of the check of an answer before it is given (ADR-0237): its points, what is corrected, what is left.
fn checked(p: &Value) -> Option<String> {
    let all = |key: &str, only: bool| -> Vec<String> {
        p["points"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|point| !only || point["holds"] == false)
            .filter_map(|point| text(&point[key]))
            .collect()
    };
    let wrong = || all("why", true).join(" ");
    match p["state"].as_str()? {
        "writing" => Some(format!("It will check: {}", all("text", false).join(" "))),
        "correcting" => Some(format!("To correct: {}", wrong())),
        "done" if all("text", true).is_empty() => {
            Some("Checked: the answer respects each of these points.".to_owned())
        }
        "done" => Some(format!("Checked, and still not right: {}", wrong())),
        "unavailable" => Some("No model could check the answer: it is given as it is.".to_owned()),
        _ => None,
    }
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
            "run.aloud" => {
                let thought = p["kind"] == "thought";
                if !thought {
                    self.text.clear();
                }
                text(&p["text"]).map_or(News::Nothing, |mut text| {
                    if p["cut"] == true {
                        text.push('…');
                    }
                    News::Aloud { thought, text }
                })
            }
            "run.check" => checked(p).map_or(News::Nothing, |text| News::Aloud { thought: true, text }),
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
                if p["subject"]["kind"] == "proposal"
                    && let Some(id) = text(&p["subject"]["id"])
                    && !self.proposals.contains(&id)
                {
                    self.proposals.push(id);
                }
                if p["subject"]["kind"] == "mcp_screen"
                    && let Some(id) = text(&p["subject"]["id"])
                    && !self.screens.contains(&id)
                {
                    self.screens.push(id);
                }
                match (step, p["status"].as_str()) {
                    (Some((_, title)), Some("succeeded" | "failed")) => News::Ended {
                        title: title.clone(),
                        summary: text(&p["summary"]).unwrap_or_default(),
                        failed,
                    },
                    _ => serde_json::from_value::<Blocked>(p["blocked"].clone())
                        .map_or(News::Nothing, |b| News::Waits(b.plainly())),
                }
            }
            "approval.requested" => {
                let Some(id) = text(&p["approval_id"]) else {
                    return News::Nothing;
                };
                if self.approvals.iter().any(|a| a.id == id) {
                    return News::Nothing;
                }
                let title = text(&p["title"]).or_else(|| text(&p["tool"])).unwrap_or_default();
                self.approvals.push(Approval::read(id, title, p));
                News::Stop
            }
            "approval.resolved" => {
                self.approvals.retain(|a| p["approval_id"] != a.id.as_str());
                News::Nothing
            }
            "context.routed" => {
                self.filed = Filed::read(p);
                News::Nothing
            }
            "pictures.unseen" => {
                self.unseen = Some(crate::trouble::unseen(p));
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
                if matches!(self.status.as_str(), "queued" | "running") {
                    // Taken up again: why it had failed is over too.
                    self.error = None;
                    self.trouble = None;
                }
                if let Some(message) = text(&p["error"]["message"]) {
                    self.error = Some(message);
                    self.trouble = p["error"]["code"].as_str().and_then(crate::trouble::plainly);
                }
                if self.status != "paused" {
                    self.limit = None;
                }
                let gave_way = std::mem::replace(
                    &mut self.gives_way,
                    p["gives_way_to"].is_object() || p["waits_for"].is_object(),
                );
                if self.gives_way {
                    // It goes on by itself: it is followed all the same.
                    if gave_way {
                        return News::Nothing;
                    }
                    if let Some(other) = text(&p["waits_for"]["request"]) {
                        return News::Waits(format!(
                            "It waits for the result of another request ({}), and goes on by itself then.",
                            short(&other, 80)
                        ));
                    }
                    let first = text(&p["gives_way_to"]["request"]).unwrap_or_default();
                    return News::Waits(format!(
                        "It lets an urgent request go first ({}), and goes on by itself after it.",
                        short(&first, 80)
                    ));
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
pub struct Printed(String);

impl Printed {
    /// What of a text that is no answer any more was not printed as one.
    pub fn left<'a>(&self, text: &'a str) -> &'a str {
        text.strip_prefix(self.0.as_str()).unwrap_or(text)
    }

    /// What of `text` is not printed yet; all of it when what was printed changed since.
    pub fn rest<'a>(&mut self, text: &'a str, done: bool) -> (&'a str, bool) {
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

/// What comes before the first view that reads an API: it has its data once the answer is whole.
pub fn before_live(text: &str) -> &str {
    live::all(text).first().map_or(text, |l| &text[..l.range.start])
}

/// What the live views of an answer show now (ADR-0138), each asked once. One the person has to allow, or
/// whose API does not answer, is left for the app, which says why.
pub async fn readings(client: &mut Client, id: &str, text: &str) -> Vec<(live::Live, Value)> {
    let mut read = Vec::new();
    for view in live::all(text) {
        let asked = json!({ "name": view.name, "body": view.body.to_string(), "why": "opened" });
        let Ok(found) = client.post(&format!("/api/v1/runs/{id}/live"), &asked).await else {
            continue;
        };
        if found["data"].is_object() {
            read.push((view, found["data"].clone()));
        }
    }
    read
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
    let print = |printed: &mut Printed, text: &str, done: bool, read: &[(live::Live, Value)]| {
        if look.quiet {
            return;
        }
        let (part, again) = printed.rest(if done { text } else { before_live(text) }, done);
        let part = &live::with_data(part, |l| {
            read.iter()
                .find(|(view, _)| view.name == l.name && view.body == l.body)
                .map(|(_, data)| data.clone())
        });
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
            News::Waits(why) => {
                if look.steps {
                    eprintln!("  {}", look.ink.warning(&why));
                }
                false
            }
            News::Aloud { thought, text } => {
                let printed = if thought {
                    Printed::default()
                } else {
                    std::mem::take(&mut printed)
                };
                if look.steps {
                    let line = if thought {
                        format!("  {}", short(&text, 300))
                    } else {
                        clean(printed.left(&text)).trim().to_owned()
                    };
                    if !line.trim().is_empty() {
                        eprintln!("{}", look.ink.quiet(&line));
                    }
                }
                false
            }
            News::Text => {
                // In a file or a pipe, the answer is written once, as it ended.
                if look.ink.0 {
                    print(&mut printed, &run.text, false, &[]);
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
            let read = match look.quiet {
                true => Vec::new(),
                false => readings(client, &id, &run.text).await,
            };
            print(&mut printed, &run.text, true, &read);
            if let Some(why) = run.error.as_deref().filter(|_| run.status == "failed") {
                match run.trouble {
                    Some(plain) => {
                        eprintln!("{}", look.ink.warning(plain));
                        eprintln!("{}", look.ink.quiet(crate::trouble::ANOTHER));
                        eprintln!(
                            "{}",
                            look.ink.quiet(&format!("The original error: {}", clean(why)))
                        );
                    }
                    None => eprintln!("{}", look.ink.warning(&clean(why))),
                }
            }
            if let Some(unseen) = &run.unseen {
                eprintln!("{}", look.ink.warning(&clean(unseen)));
            }
            if run.status == "cancelled" {
                eprintln!("{}", look.ink.warning("This request was cancelled."));
            }
            if !look.quiet {
                if !run.screens.is_empty() {
                    let said =
                        format!("There is a screen to see with this answer: {site}/requests/{id}/answer");
                    eprintln!("{}", look.ink.quiet(&said));
                }
                crate::proposals::offer(client, &run.proposals, look.ink).await?;
            }
            let end = if run.status == "succeeded" {
                End::Done
            } else {
                End::Failed
            };
            return Ok((run, end));
        }
        // The events tell all that happened since the start: what they ask may be answered since.
        if run.status == "paused" && !run.gives_way {
            let now = client.get(&format!("/api/v1/runs/{id}")).await?;
            if now["status"] != "paused" {
                continue;
            }
            print(&mut printed, &run.text, true, &[]);
            if !ask::someone() || !go_on(client, &id, &run, look).await? {
                return Ok((run, End::Waits));
            }
            continue;
        }
        let waiting = client.get("/api/v1/approvals").await?;
        // All those of the request: the events stop at the first of the ones asked together.
        run.approvals = listed(&waiting, Some(&id));
        if run.approvals.is_empty() {
            continue;
        }
        if !ask::someone() {
            return Ok((run, End::Waits));
        }
        if !decide_all(client, std::mem::take(&mut run.approvals), look.ink).await? {
            return Ok((run, End::Waits));
        }
    }
}

/// What waits for the person, the oldest first; only for the request `run` when it is given.
pub fn listed(waiting: &Value, run: Option<&str>) -> Vec<Approval> {
    let mut all: Vec<Approval> = waiting
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| run.is_none_or(|id| w["run_id"] == id))
        .filter_map(Approval::listed)
        .collect();
    all.reverse();
    all
}

/// An answer: what is sent, or one question for each of those asked together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Allow(&'static str),
    /// The same for everything of the connected service.
    AllowService(&'static str),
    /// The same for everything, for a time.
    AllowAll(&'static str),
    Refuse,
    OneByOne,
    /// A message instead: what waits is not done, and the request goes on with it.
    Words,
}

/// The ways approvals asked together can be answered: a key, what it does, what is sent.
pub fn ways(asked: &[Approval]) -> Vec<(char, String, Said)> {
    let Some(first) = asked.first() else {
        return Vec::new();
    };
    let several = asked.len() > 1;
    let mut ways = vec![(
        'y',
        if several { "allow these" } else { "allow this time" }.to_owned(),
        Said::Allow("once"),
    )];
    if first.can_remember {
        let what = if first.address {
            "any address".to_owned()
        } else if first.doubt {
            format!("“{}”, without a second look,", short(&clean(&first.title), 60))
        } else {
            format!("“{}”", short(&clean(&first.title), 60))
        };
        ways.push((
            'r',
            format!("allow {what} until this request ends"),
            Said::Allow("request"),
        ));
        ways.push(('h', format!("allow {what} for an hour"), Said::Allow("hour")));
        if let Some(name) = &first.automation {
            ways.push((
                'j',
                format!(
                    "allow {what} at every run of the automation “{}”",
                    short(&clean(name), 60)
                ),
                Said::Allow("automation"),
            ));
            ways.push((
                'k',
                format!("allow {what} in all your automations"),
                Said::Allow("automations"),
            ));
        }
        ways.push(('a', format!("always allow {what}"), Said::Allow("always")));
        if let Some((name, always)) = first.service.as_ref().filter(|_| !first.doubt) {
            let all = format!("everything with “{}”", short(&clean(name), 60));
            ways.push((
                'e',
                format!("allow {all} until this request ends"),
                Said::AllowService("request"),
            ));
            ways.push((
                'f',
                format!("allow {all} for an hour"),
                Said::AllowService("hour"),
            ));
            if *always {
                ways.push((
                    'g',
                    format!("always allow {all}, except what it says destroys something"),
                    Said::AllowService("always"),
                ));
            }
        }
        for (key, how, until) in [
            ('t', "request", "until this request ends"),
            ('u', "hour", "for an hour"),
        ] {
            let all = format!("allow everything that can be allowed one by one {until}");
            ways.push((key, all, Said::AllowAll(how)));
        }
    }
    if several {
        ways.push(('o', "answer one by one".to_owned(), Said::OneByOne));
    }
    ways.push((
        'n',
        if several { "refuse these" } else { "refuse" }.to_owned(),
        Said::Refuse,
    ));
    if first.run.is_some() {
        ways.push(('m', "say something else instead".to_owned(), Said::Words));
    }
    ways
}

/// Asks about all that waits, those asked together at once. False when nobody answered.
pub async fn decide_all(client: &mut Client, mut waiting: Vec<Approval>, ink: Ink) -> Result<bool> {
    while let Some(batch) = waiting.first().map(|a| a.batch.clone()) {
        let (asked, others): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|a| a.batch == batch);
        waiting = others;
        match decide(client, &asked, ink).await? {
            Some(Said::OneByOne) => {
                for one in asked {
                    match decide(client, std::slice::from_ref(&one), ink).await? {
                        None => return Ok(false),
                        // It settles all that waits in the request.
                        Some(Said::Words) => {
                            waiting.retain(|a| a.run != one.run);
                            break;
                        }
                        // It covers the others too.
                        Some(Said::Allow(how)) if how != "once" => break,
                        Some(Said::AllowService(_) | Said::AllowAll(_)) => break,
                        Some(_) => {}
                    }
                }
            }
            Some(Said::Words) => waiting.retain(|a| Some(&a.run) != asked.first().map(|a| &a.run)),
            Some(_) => {}
            None => return Ok(false),
        }
    }
    Ok(true)
}

/// What it is about, without the name of the action, which is above it already.
pub fn what(a: &Approval) -> &str {
    match a.summary.strip_prefix(a.title.as_str()) {
        Some("") => "",
        Some(rest) => rest.strip_prefix(':').map_or(a.summary.as_str(), str::trim),
        None => &a.summary,
    }
}

/// Asks about those asked together, and sends the answer. `None` when nobody answered.
async fn decide(client: &mut Client, asked: &[Approval], ink: Ink) -> Result<Option<Said>> {
    let Some(first) = asked.first() else {
        return Ok(Some(Said::Refuse));
    };
    if let Some(question) = &first.question {
        return reply(client, first, question, ink).await;
    }
    let title = short(&first.title, 120);
    let title = match asked.len() {
        1 => title,
        n => format!("{title} ({n})"),
    };
    eprintln!("\n{} {}", ink.warning("?"), ink.bold(&title));
    for a in asked {
        for line in clean(what(a)).lines() {
            eprintln!("  {line}");
        }
    }
    if let Some(why) = &first.why {
        for line in clean(why).lines() {
            eprintln!("  {}", ink.warning(line));
        }
    }
    if first.risk == "critical" {
        eprintln!(
            "  {}",
            ink.warning("This cannot be undone, or gives something important away.")
        );
    }
    if asked.iter().any(|a| a.search_missing) {
        eprintln!(
            "  It looks for pages without a search service: with one, it would ask much less.\n  \
             An administrator chooses one with: bragnan admin set web_search"
        );
    }
    let ways = ways(asked);
    for (key, what, _) in &ways {
        eprintln!("  [{key}] {what}");
    }
    loop {
        let Some(line) = ask::line("> ")? else {
            return Ok(None);
        };
        let Some((_, _, said)) = ways
            .iter()
            .find(|(key, ..)| line.eq_ignore_ascii_case(&key.to_string()))
        else {
            continue;
        };
        let body = match said {
            Said::OneByOne => return Ok(Some(Said::OneByOne)),
            Said::Words => match instead(client, first).await? {
                None => return Ok(None),
                Some(true) => return Ok(Some(Said::Words)),
                Some(false) => continue,
            },
            Said::Allow(how) => json!({ "approve": true, "remember": how, "all": asked.len() > 1 }),
            Said::AllowService(how) => {
                json!({ "approve": true, "remember": how, "service": true, "all": asked.len() > 1 })
            }
            Said::AllowAll(how) => {
                json!({ "approve": true, "remember": how, "everything": true, "all": asked.len() > 1 })
            }
            Said::Refuse => json!({ "approve": false, "all": asked.len() > 1 }),
        };
        return settle(client, &first.id, &body).await.map(|()| Some(*said));
    }
}

/// Asks for a message, and sends it to the request that waits: it settles all that waits there (ADR-0241). False when
/// nothing was written, `None` when nobody answered.
async fn instead(client: &mut Client, a: &Approval) -> Result<Option<bool>> {
    let Some(run) = &a.run else {
        return Ok(Some(false));
    };
    eprintln!("  What do you want instead? What waits is not done, and a message never allows anything.");
    let Some(words) = ask::line("> ")? else {
        return Ok(None);
    };
    if words.trim().is_empty() {
        return Ok(Some(false));
    }
    let path = format!("/api/v1/runs/{}/steer", part(run));
    client
        .call(Method::POST, &path, Some(&json!({ "text": words })))
        .await
        .map(|_| Some(true))
}

/// Sends an answer.
async fn settle(client: &mut Client, id: &str, body: &Value) -> Result<()> {
    let path = format!("/api/v1/approvals/{}/decide", part(id));
    match client.call(Method::POST, &path, Some(body)).await {
        Ok(_) => Ok(()),
        // Answered in the app meanwhile, or out of time: the request says what came of it.
        Err(e)
            if e.downcast_ref::<bragnan_paired::http::Refused>()
                .is_some_and(|r| r.status == 409) =>
        {
            eprintln!("  It was already answered elsewhere.");
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// Only the phone can answer what the assistant asks of it (ADR-0171): from here, the person says that it will not, or
/// that it did. What still waits after that is asked again.
async fn on_phone(client: &mut Client, a: &Approval, why: &str, ink: Ink) -> Result<Option<Said>> {
    eprintln!(
        "\n{} {}",
        ink.warning("?"),
        ink.bold("Your assistant asks your phone")
    );
    for line in why.lines() {
        eprintln!("  {line}");
    }
    eprintln!(
        "  Open the Bragnan app on your phone: it asks you there, and sends nothing before you say so."
    );
    loop {
        eprintln!(
            "  [Enter] once your phone has answered\n  [n] do not answer: the request goes on without it"
        );
        match ask::line("> ")?.as_deref() {
            Some("n" | "N") => {
                let body = json!({ "approve": false });
                return settle(client, &a.id, &body).await.map(|()| Some(Said::Refuse));
            }
            Some("") => return Ok(Some(Said::Allow("once"))),
            Some(_) => {}
            None => return Ok(None),
        }
    }
}

/// One line per field of what a service asks. `None` when nobody answered.
async fn reply(client: &mut Client, a: &Approval, question: &Value, ink: Ink) -> Result<Option<Said>> {
    let words = |v: &Value| clean(v.as_str().unwrap_or_default());
    if question["phone"].is_object() {
        return on_phone(client, a, &words(&question["phone"]["why"]), ink).await;
    }
    eprintln!(
        "\n{} {}",
        ink.warning("?"),
        ink.bold(&format!("{} asks you something", words(&question["server"])))
    );
    eprintln!("  Your answer is sent to this service: never write a password or a key.");
    let mut given = serde_json::Map::new();
    for q in question["questions"].as_array().into_iter().flatten() {
        for line in words(&q["message"]).lines() {
            eprintln!("  {line}");
        }
        if q["url"].is_string() {
            eprintln!(
                "  Open this page, do what it asks, then come back:\n  {}",
                words(&q["url"])
            );
        }
        let mut fields = serde_json::Map::new();
        for f in q["fields"].as_array().into_iter().flatten() {
            let said = loop {
                eprintln!("  {}", asked_of(f));
                let Some(line) = ask::line("> ")? else {
                    return Ok(None);
                };
                match value_of(f, &line) {
                    Ok(v) => break v,
                    Err(why) => eprintln!("  {}", ink.warning(why)),
                }
            };
            if let (Some(name), Some(v)) = (f["name"].as_str(), said) {
                fields.insert(name.to_owned(), v);
            }
        }
        if let Some(key) = q["key"].as_str() {
            given.insert(key.to_owned(), Value::Object(fields));
        }
    }
    loop {
        eprintln!("  [y] send it\n  [n] do not answer: the action stops");
        if a.run.is_some() {
            eprintln!("  [m] say something else instead");
        }
        let (body, said) = match ask::line("> ")?.as_deref() {
            Some("y" | "Y") => (json!({ "approve": true, "reply": given }), Said::Allow("once")),
            Some("n" | "N") => (json!({ "approve": false }), Said::Refuse),
            Some("m" | "M") => match instead(client, a).await? {
                None => return Ok(None),
                Some(true) => return Ok(Some(Said::Words)),
                Some(false) => continue,
            },
            Some(_) => continue,
            None => return Ok(None),
        };
        return settle(client, &a.id, &body).await.map(|()| Some(said));
    }
}

/// A field in one line: its name, how it is written, what can be picked, and what is taken by itself.
fn asked_of(f: &Value) -> String {
    let words = |v: &Value| clean(v.as_str().unwrap_or_default());
    let mut line = words(&f["title"]);
    let about = words(&f["description"]);
    if !about.is_empty() {
        line += &format!(" — {about}");
    }
    let choices: Vec<String> = f["choices"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, c)| format!("{}) {}", i + 1, words(&c["title"])))
        .collect();
    let how = match f["kind"].as_str().unwrap_or_default() {
        "date" => "YYYY-MM-DD".to_owned(),
        "date_time" => "YYYY-MM-DDTHH:MM:SSZ".to_owned(),
        "switch" => "y or n".to_owned(),
        "choice" => choices.join("  "),
        "choices" => format!("{}  (several: 1,2)", choices.join("  ")),
        _ => String::new(),
    };
    if !how.is_empty() {
        line += &format!(" [{how}]");
    }
    match &f["default"] {
        Value::Null if f["required"] != true => line + " (optional)",
        Value::Null => line,
        Value::String(s) => format!("{line} (by default: {})", clean(s)),
        other => format!("{line} (by default: {})", clean(&other.to_string())),
    }
}

/// What was typed, as the service expects it. Nothing: what it proposes, or nothing at all.
fn value_of(f: &Value, line: &str) -> Result<Option<Value>, &'static str> {
    let line = line.trim();
    if line.is_empty() {
        return match &f["default"] {
            Value::Null if f["required"] == true => Err("An answer is needed here."),
            Value::Null => Ok(None),
            by_default => Ok(Some(by_default.clone())),
        };
    }
    let picked = |n: &str| {
        let at = n.trim().parse::<usize>().ok()?.checked_sub(1)?;
        f["choices"].get(at).map(|c| c["value"].clone())
    };
    let unknown = "Give its number.";
    Ok(Some(match f["kind"].as_str().unwrap_or_default() {
        "switch" => match line.to_ascii_lowercase().as_str() {
            "y" | "yes" => json!(true),
            "n" | "no" => json!(false),
            _ => return Err("Answer y or n."),
        },
        "integer" => json!(line.parse::<i64>().map_err(|_| "A whole number is needed.")?),
        "number" => json!(line.parse::<f64>().map_err(|_| "A number is needed.")?),
        "choice" => picked(line).ok_or(unknown)?,
        "choices" => Value::Array(
            line.split(',')
                .map(picked)
                .collect::<Option<Vec<_>>>()
                .ok_or(unknown)?,
        ),
        _ => json!(line),
    }))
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
    fn where_a_request_was_filed_can_be_undone_or_accepted() {
        let mut run = Run::default();
        let mut hear = |p: Value| {
            run.hear("context.routed", &json!({ "payload": p }));
            run.filed.clone()
        };
        assert_eq!(hear(json!({ "title": "Car", "created": true })), None);
        let moved = hear(json!({ "title": "Car", "from": { "id": "1", "title": "Holidays" } })).unwrap();
        assert!(moved.said().contains("back under “Holidays”"));
        assert_eq!(moved.back(), json!({ "context_id": "1" }));
        let joined = hear(json!({ "title": "Car", "apart": "Winter tyres" })).unwrap();
        assert_eq!(joined.back(), json!({ "title": "Winter tyres" }));
        let could =
            hear(json!({ "title": "Holidays", "proposed": { "context_id": "2", "title": "Car" } })).unwrap();
        assert!(could.said().contains("another topic: “Car”"));
        assert_eq!(could.back(), json!({ "context_id": "2" }));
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
        // It waits for a place, then has it.
        let waits = json!({ "step_id": "1", "status": "running",
                            "blocked": { "kind": "sandbox_programs", "used": 2, "limit": 2 } });
        assert!(matches!(heard(&mut run, "step.updated", waits), News::Waits(w) if w.contains("2 of 2")));
        let works = json!({ "step_id": "1", "status": "running", "blocked": null });
        assert_eq!(heard(&mut run, "step.updated", works), News::Nothing);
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
        let keys = |a: &[Approval]| ways(a).iter().map(|w| w.0).collect::<String>();
        assert_eq!(keys(&run.approvals), "yn");
        let asked = json!({ "approval_id": "b", "can_remember": true, "site": "a.example",
                            "reason": "unknown_address" });
        heard(&mut run, "approval.requested", asked);
        assert_eq!(keys(&run.approvals[1..]), "yrhatun");
        // Beyond this time, it is about any address, not about that site.
        assert!(ways(&run.approvals[1..])[1].1.contains("any address"));
        heard(&mut run, "approval.resolved", json!({ "approval_id": "a" }));
        assert_eq!(run.approvals.len(), 1);
        // With a connected service: this action, or everything of it.
        let mut asked = json!({ "approval_id": "c", "title": "Shop: Change", "risk": "critical", "can_remember": true,
                                "service": { "name": "Shop", "always": true } });
        heard(&mut run, "approval.requested", asked.clone());
        // cspell:ignore yrhatun yrhaefgtun yrhaeftun yrhatuonm
        assert_eq!(keys(&run.approvals[1..]), "yrhaefgtun");
        assert!(ways(&run.approvals[1..])[4].1.contains("everything with “Shop”"));
        asked["approval_id"] = json!("d");
        asked["service"]["always"] = json!(false);
        heard(&mut run, "approval.requested", asked.clone());
        assert_eq!(keys(&run.approvals[2..]), "yrhaeftun");
        // Asked by an automation: in all its runs, or in all automations, and nowhere else.
        let one = Approval::listed(&json!({ "id": "f", "title": "Shop: Change", "can_remember": true,
                                            "automation": "Mentions" }));
        let its = ways(&[one.unwrap()]);
        assert!(
            its.iter()
                .any(|w| w.0 == 'j' && w.1.contains("every run of the automation “Mentions”"))
        );
        assert!(
            its.iter()
                .any(|w| w.0 == 'k' && w.1.contains("in all your automations"))
        );
        // After a doubt, the service is not the question.
        asked["approval_id"] = json!("e");
        asked["reason"] = json!("second_opinion");
        heard(&mut run, "approval.requested", asked);
        assert_eq!(keys(&run.approvals[3..]), "yrhatun");
        assert!(ways(&run.approvals[3..])[3].1.contains("without a second look"));
    }

    #[test]
    fn those_asked_together_are_answered_at_once_or_one_by_one() {
        let waiting = json!([
            { "id": "b", "run_id": "r", "batch_id": "a", "title": "Open", "can_remember": true },
            { "id": "a", "run_id": "r", "batch_id": "a", "title": "Open", "can_remember": true },
            { "id": "z", "run_id": "other", "batch_id": "z", "title": "Pay", "risk": "critical" },
        ]);
        let mine = listed(&waiting, Some("r"));
        assert_eq!(mine.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        let ways = ways(&mine);
        assert_eq!(ways.iter().map(|w| w.0).collect::<String>(), "yrhatuonm");
        assert_eq!(ways[0].1, "allow these");
        assert_eq!(listed(&waiting, None).len(), 3);
    }

    #[test]
    fn an_answer_stops_before_what_it_reads_from_an_api() {
        let said = "Your orders:\n\n";
        let source = r#"{"source": {"api": "shop", "path": "/orders"}}"#;
        let live = format!("{said}```view:table\n{source}\n```\n\nThat is all.\n\n");
        assert_eq!(before_live(&live), said);
        assert_eq!(before_live(said), said);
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
