//! Conversations of other agents, read into one shape whatever they were kept in (ADR-0055,
//! ADR-0135). What was said is kept as it was written, code and layout included. What the other
//! agent did to answer (tools, reasoning, files) goes with the answer it led to, to be shown
//! folded. What it only wrote for its model (summaries, scaffolding) is left out, and counted.

mod blocks;
mod chatgpt;
mod claude_code;
mod hermes;
mod hosted;
pub mod json;
pub mod openclaw;
mod selfhosted;
pub mod sqlite;
mod tree;
mod turns;

use std::path::Path;

use bragnan_core::redact::looks_like_secret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub use turns::Turns;

/// What stands for a hidden line, as everywhere else in Bragnan.
const REDACTED: &str = "[REDACTED]";
/// The longest text of one message (the table's own limit). A longer one becomes several.
pub const MAX_CONTENT: usize = 100_000;
/// The longest input or result of one tool that is kept with an answer. The whole of it stays in
/// the original, and the step says that it was cut.
pub const MAX_STEP: usize = 50_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// One stream in a file, compressed or not.
    OpenclawJsonl,
    /// The database of one agent.
    OpenclawDb,
    ClaudeJsonl,
    HermesDb,
    ChatgptJson,
    Claude,
    Deepseek,
    Grok,
    /// Mistral's.
    Vibe,
    Perplexity,
    Gemini,
    WebuiJson,
    WebuiDb,
    Librechat,
    Lobehub,
    Khoj,
    ChatboxJson,
    ChatboxLines,
    Goose,
    JanLines,
    JanDb,
    Anythingllm,
    Nanobot,
    Zeroclaw,
    Nullclaw,
    Picoclaw,
    Nanoclaw,
    Openbot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Agent,
}

/// What a conversation is for the other agent. Only what a person took part in is a conversation
/// here too; the rest goes with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Chat,
    /// Went another way from a point of its parent.
    Branch,
    /// Work the agent gave to a helper of its own.
    Helper,
    /// Something it ran by itself (a schedule, a board).
    Automation,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Chat => "chat",
            Kind::Branch => "branch",
            Kind::Helper => "helper",
            Kind::Automation => "automation",
        }
    }

    /// Whether a person took part in it: only that is read to learn from.
    pub fn is_of_a_person(self) -> bool {
        matches!(self, Kind::Chat | Kind::Branch)
    }
}

/// One thing the other agent did on its way to an answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ImportedStep)]
pub struct Step {
    /// The tool, as the other agent named it.
    pub tool: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
    /// The input or the result was longer than what is kept here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

/// A file or a picture of a message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ImportedAttachment)]
pub struct Attachment {
    pub name: String,
    /// Where the other agent had it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Its copy in Files, once imported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<uuid::Uuid>,
    /// The file itself, when the conversation holds it.
    #[serde(skip)]
    pub data: Option<Vec<u8>>,
}

/// What goes with a message besides its text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ImportedExtra)]
pub struct Extra {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
}

impl Extra {
    pub fn is_empty(&self) -> bool {
        *self == Extra::default()
    }
}

#[derive(Debug, Clone)]
pub struct Message {
    pub role: Role,
    pub text: String,
    pub at: Option<OffsetDateTime>,
    pub extra: Extra,
}

/// What was seen in a conversation and is not among its messages, counted: nothing is left out
/// without a word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ImportedAside)]
pub struct Aside {
    /// Copies of a message already there (a long conversation continued in another record).
    pub copies: usize,
    /// Messages the person had undone in the other agent, or answers another one took the place of.
    pub undone: usize,
    /// Notes the other agent wrote for its model only: summaries, reminders, scaffolding.
    pub internal: usize,
    /// Lines hidden because they looked like a password or a key.
    pub masked: usize,
    /// Messages the other agent names, whose text is not in what was given.
    #[serde(default)]
    pub missing: usize,
}

impl std::ops::AddAssign for Aside {
    fn add_assign(&mut self, o: Self) {
        self.copies += o.copies;
        self.undone += o.undone;
        self.internal += o.internal;
        self.masked += o.masked;
        self.missing += o.missing;
    }
}

#[derive(Debug, Clone, Default)]
pub struct Conversation {
    /// Stable per source (`<platform>:<id>`): the same conversation is not imported twice.
    pub key: String,
    pub title: Option<String>,
    pub started: Option<OffsetDateTime>,
    pub messages: Vec<Message>,
    pub kind: Kind,
    /// The key of the conversation it came from, for a branch or a helper.
    pub parent: Option<String>,
    /// Where it took place, as the other agent names it (`telegram`, `cli`…).
    pub channel: Option<String>,
    /// The records of the other agent it was put together from.
    pub records: usize,
    pub aside: Aside,
}

/// Hides what looks like a password or a key, line by line, and nothing else: a message is never
/// lost because one of its lines was hidden. Returns the text and how many lines were hidden.
pub fn mask(text: &str) -> (String, usize) {
    if !looks_like_secret(text) {
        return (text.to_owned(), 0);
    }
    let mut hidden = 0;
    let mut in_key = false;
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let opens = line.contains("-----BEGIN") && line.contains("PRIVATE KEY");
        let closes = line.contains("-----END") && line.contains("PRIVATE KEY");
        if opens || in_key || closes {
            hidden += 1;
            if opens || !in_key {
                out.push(REDACTED.to_owned());
            }
            in_key = (in_key || opens) && !closes;
        } else if looks_like_secret(line) {
            hidden += 1;
            out.push(REDACTED.to_owned());
        } else {
            out.push(line.to_owned());
        }
    }
    // A number split over two lines: both go.
    for i in 1..out.len() {
        if looks_like_secret(&format!("{}\n{}", out[i - 1], out[i])) {
            hidden += 2;
            out[i - 1] = REDACTED.to_owned();
            out[i] = REDACTED.to_owned();
        }
    }
    let joined = out.join("\n");
    if looks_like_secret(&joined) {
        return (REDACTED.to_owned(), text.lines().count());
    }
    (joined, hidden)
}

/// A text without the blank lines around it. The spaces of its first line stay: they may be code.
fn trimmed(text: &str) -> &str {
    let end = text.trim_end();
    let mut start = 0;
    for (i, line) in end.split_inclusive('\n').scan(0, |at, l| {
        let i = *at;
        *at += l.len();
        Some((i, l))
    }) {
        start = i;
        if !line.trim().is_empty() {
            break;
        }
    }
    &end[start.min(end.len())..]
}

/// A text too long for one message, cut between lines; a block of code cut in two is closed and
/// opened again.
pub fn pieces(text: &str, max: usize) -> Vec<String> {
    if text.chars().count() <= max {
        return vec![text.to_owned()];
    }
    let room = max.saturating_sub(100).max(1);
    let mut out = Vec::new();
    let (mut now, mut len) = (String::new(), 0usize);
    let mut fence: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let mut rest = line;
        loop {
            let size = rest.chars().count();
            if len + size <= room {
                now.push_str(rest);
                len += size;
                break;
            }
            if len == 0 {
                // One line longer than a message.
                let at = rest.char_indices().nth(room).map_or(rest.len(), |(i, _)| i);
                now.push_str(&rest[..at]);
                rest = &rest[at..];
            }
            if fence.is_some() {
                if !now.ends_with('\n') {
                    now.push('\n');
                }
                now.push_str("```");
            }
            out.push(std::mem::take(&mut now));
            len = 0;
            if let Some(open) = &fence {
                now.push_str(open);
                now.push('\n');
            }
            if rest.is_empty() {
                break;
            }
        }
        let t = line.trim();
        if t.starts_with("```") {
            fence = match fence {
                Some(_) => None,
                None => Some(t.chars().take(60).collect()),
            };
        }
    }
    if !now.trim().is_empty() {
        out.push(now);
    }
    out
}

/// A text cut to `MAX_STEP` characters, and whether it was.
fn step_text(text: &str) -> (String, bool) {
    match text.char_indices().nth(MAX_STEP) {
        Some((at, _)) => (text[..at].to_owned(), true),
        None => (text.to_owned(), false),
    }
}

fn title_of(messages: &[Message]) -> Option<String> {
    messages
        .iter()
        .find(|m| m.role == Role::User && !m.text.trim().is_empty())
        .map(|m| {
            let line = m.text.trim().lines().next().unwrap_or_default();
            line.chars().take(80).collect()
        })
}

fn iso(v: &Value) -> Option<OffsetDateTime> {
    match v {
        Value::String(s) => OffsetDateTime::parse(s, &Rfc3339).ok(),
        Value::Number(n) => n.as_f64().and_then(unix),
        _ => None,
    }
}

/// Seconds (or milliseconds, for large values) since 1970.
fn unix(f: f64) -> Option<OffsetDateTime> {
    let secs = if f > 1e11 { f / 1000.0 } else { f };
    if !secs.is_finite() || secs <= 0.0 {
        return None;
    }
    OffsetDateTime::from_unix_timestamp_nanos((secs * 1e9) as i128).ok()
}

/// The last part of a path, whatever system it comes from.
fn base_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

/// The file inside a `data:` address, and a name for it.
fn data_url(url: &str) -> Option<(String, Vec<u8>)> {
    use base64::Engine as _;
    let rest = url.strip_prefix("data:")?;
    let (head, body) = rest.split_once(',')?;
    let mime = head.strip_suffix(";base64")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .ok()?;
    Some((format!("image.{}", extension(mime)), bytes))
}

fn extension(mime: &str) -> &str {
    match mime.split(';').next().unwrap_or_default().trim() {
        "image/jpeg" => "jpg",
        "image/svg+xml" => "svg",
        "audio/mpeg" => "mp3",
        "text/plain" => "txt",
        m => m
            .rsplit('/')
            .next()
            .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or("bin"),
    }
}

/// A picture given by an address, by a path or whole.
fn attachment(source: &str) -> Attachment {
    if let Some((name, data)) = data_url(source) {
        return Attachment {
            name,
            data: Some(data),
            ..Attachment::default()
        };
    }
    let path = source.strip_prefix("file://").unwrap_or(source);
    Attachment {
        name: base_name(path.split(['?', '#']).next().unwrap_or(path)),
        path: Some(path.chars().take(1000).collect()),
        ..Attachment::default()
    }
}

/// Gives each conversation of a file to `each`, one at a time; `each` returns `false` to stop.
pub fn read(format: Format, path: &Path, each: &mut dyn FnMut(Conversation) -> bool) -> Result<(), String> {
    match format {
        Format::OpenclawJsonl => openclaw::transcript(path, each),
        Format::OpenclawDb => openclaw::database(path, each),
        Format::ClaudeJsonl => claude_code::read(path, each),
        Format::HermesDb => hermes::read(path, each),
        Format::ChatgptJson => chatgpt::read(path, each),
        Format::Claude => hosted::claude(path, each),
        Format::Deepseek => hosted::deepseek(path, each),
        Format::Grok => hosted::grok(path, each),
        Format::Vibe => hosted::vibe(path, each),
        Format::Perplexity => hosted::perplexity(path, each),
        Format::Gemini => hosted::gemini(path, each),
        Format::WebuiJson => selfhosted::webui_json(path, each),
        Format::WebuiDb => selfhosted::webui_db(path, each),
        Format::Librechat => selfhosted::librechat(path, each),
        Format::Lobehub => selfhosted::lobehub(path, each),
        Format::Khoj => selfhosted::khoj(path, each),
        Format::ChatboxJson => selfhosted::chatbox_json(path, each),
        Format::ChatboxLines => selfhosted::chatbox_lines(path, each),
        Format::Goose => selfhosted::goose(path, each),
        Format::JanLines => selfhosted::jan_lines(path, each),
        Format::JanDb => selfhosted::jan_db(path, each),
        Format::Anythingllm => selfhosted::anythingllm(path, each),
        Format::Nanobot => selfhosted::nanobot(path, each),
        Format::Zeroclaw => {
            let names = Some(("session_metadata", "session_key"));
            selfhosted::rows_of_messages(path, "zeroclaw", "sessions", "session_key", names, each)
        }
        Format::Nullclaw => {
            selfhosted::rows_of_messages(path, "nullclaw", "messages", "session_id", None, each)
        }
        Format::Picoclaw => selfhosted::picoclaw(path, each),
        Format::Nanoclaw => selfhosted::nanoclaw(path, each),
        Format::Openbot => selfhosted::openbot(path, each),
    }
}

/// Every conversation of a file.
#[cfg(test)]
pub(crate) fn read_all(format: Format, path: &Path) -> Result<Vec<Conversation>, String> {
    let mut out = Vec::new();
    read(format, path, &mut |c| {
        out.push(c);
        true
    })?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod testing {
    #![allow(clippy::unwrap_used)]

    /// A file of a test, in a folder of its own.
    pub fn file(name: &str, text: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bragnan-conv-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn only_the_line_that_holds_a_secret_is_hidden() {
        let (text, hidden) = mask("Use this:\napi_key: sk-abcdefghijklmnop1234\nthen run it.");
        assert_eq!(hidden, 1);
        assert_eq!(text, format!("Use this:\n{REDACTED}\nthen run it."));

        let key = "Here is my key\n-----BEGIN PRIVATE KEY-----\nAAAA\nBBBB\n-----END PRIVATE KEY-----\nand a question";
        let (text, hidden) = mask(key);
        assert_eq!(text, format!("Here is my key\n{REDACTED}\nand a question"));
        assert_eq!(hidden, 4);
    }

    #[test]
    fn the_spaces_of_code_stay() {
        assert_eq!(trimmed("\n\n    let a = 1;\n    a\n\n"), "    let a = 1;\n    a");
        assert_eq!(trimmed("  \n "), "");
        assert_eq!(trimmed(""), "");
        assert_eq!(trimmed("one"), "one");
    }

    #[test]
    fn a_long_text_is_cut_between_lines_and_its_code_stays_code() {
        let code: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let text = format!("Look:\n```rust\n{code}```\nDone.");
        let parts = pieces(&text, 400);
        assert!(parts.len() > 2);
        for p in &parts {
            assert!(p.chars().count() <= 400, "{}", p.chars().count());
            assert_eq!(p.matches("```").count() % 2, 0, "{p}");
        }
        let all = parts.join("\n");
        for i in 0..100 {
            assert_eq!(all.matches(&format!("line {i}\n")).count(), 1, "{i}");
        }
        assert!(all.contains("Done."));
        // One endless line is cut too, and nothing of it is lost.
        let long = "é".repeat(1000);
        assert_eq!(pieces(&long, 400).concat(), long);
    }

    #[test]
    fn a_picture_is_kept_whole_or_by_its_path() {
        let a = attachment("data:image/png;base64,AAEC");
        assert_eq!(
            (a.name.as_str(), a.data.as_deref()),
            ("image.png", Some(&[0u8, 1, 2][..]))
        );
        let a = attachment("file:///home/x/.hermes/images/cat.jpg");
        assert_eq!(a.name, "cat.jpg");
        assert_eq!(a.path.as_deref(), Some("/home/x/.hermes/images/cat.jpg"));
    }
}
