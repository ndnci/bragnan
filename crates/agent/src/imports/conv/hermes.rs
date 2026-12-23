//! Hermes Agent's `state.db` (read at its schema 35, and older ones: a column that is not there is
//! empty). A long conversation is several `sessions` there: when its context is full, Hermes ends
//! the session and goes on in a child, under another title, with a copy of the last messages. Such
//! a chain is one conversation here. A copy keeps the time of its original, which tells it from a
//! person writing "yes" twice.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::Connection;
use serde_json::Value;

use super::sqlite::{columns, flag, number, open, select, text};
use super::{Attachment, Conversation, Kind, Turns, attachment, unix};

/// Structured content is this mark, then JSON.
const JSON_MARK: &str = "\0json:";
/// What Hermes writes around the summary of what no longer fits.
const SUMMARY_HEAD: &str = "[CONTEXT COMPACTION";
const SUMMARY_END: &str = "--- END OF CONTEXT SUMMARY";
const PRIOR_HEAD: &str = "[PRIOR CONTEXT";
/// A request written again after a summary, for the model only.
const RESTATED: &str = "[STILL IN PROGRESS";
/// Words of the person that arrived while it was working.
const STEER_OPEN: &str = "[OUT-OF-BAND USER MESSAGE";
const STEER_CLOSE: &str = "[/OUT-OF-BAND USER MESSAGE]";
/// A skill the person called: its whole text is put before their words.
const SKILL_CALLED: &str = "[IMPORTANT: The user has invoked the ";
const SKILL_WORDS: &str = "The user has provided the following instruction alongside the skill invocation: ";
const BUNDLE_WORDS: &str = "\nUser instruction: ";
const BUNDLE_BODY: &str = "\n\n[Loaded as part of the ";
const RUNTIME_NOTE: &str = "\n\n[Runtime note:";
const SKILL_LOADED: &str = "[IMPORTANT: The \"";
const SKILL_LOADED_MARK: &str = "\" skill is auto-loaded.";
const SKILL_LOADED_END: &str = "then run them with the terminal tool using the absolute path.";

struct Session {
    id: String,
    title: Option<String>,
    source: String,
    parent: Option<String>,
    started: f64,
    ended: Option<f64>,
    end: Option<String>,
    config: Value,
}

impl Session {
    fn marked(&self, name: &str, parent: &str) -> bool {
        self.config.get(name).and_then(Value::as_str) == Some(parent)
    }
}

fn sessions(conn: &Connection) -> Result<Vec<Session>, String> {
    let have = columns(conn, "sessions")?;
    if !have.contains("id") {
        return Err("no sessions".into());
    }
    let sql = format!(
        "SELECT {} FROM sessions ORDER BY {}",
        select(
            &have,
            &[
                "id",
                "title",
                "source",
                "created_source",
                "parent_session_id",
                "started_at",
                "ended_at",
                "end_reason",
                "model_config",
            ],
        ),
        if have.contains("started_at") {
            "started_at, id"
        } else {
            "id"
        },
    );
    let mut s = conn.prepare(&sql).map_err(|e| e.to_string())?;
    s.query_map([], |r| {
        let source = text(r, 2).unwrap_or_default();
        let created = text(r, 3).unwrap_or_default();
        Ok(Session {
            id: text(r, 0).unwrap_or_default(),
            title: text(r, 1),
            // Where it came from is written once; `source` may change with where it is read.
            source: if matches!(created.as_str(), "cron" | "kanban") {
                created
            } else {
                source
            },
            parent: text(r, 4).filter(|p| !p.is_empty()),
            started: number(r, 5).unwrap_or(0.0),
            ended: number(r, 6),
            end: text(r, 7),
            config: text(r, 8)
                .and_then(|c| serde_json::from_str(&c).ok())
                .unwrap_or(Value::Null),
        })
    })
    .and_then(Iterator::collect)
    .map_err(|e| e.to_string())
}

/// What a session is to its parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    /// The same conversation, further on.
    Continues,
    Branch,
    /// The same chat, another conversation.
    Another,
    Helper,
}

/// A mark counts only when it names this parent: a continuation inherits the marks of what it
/// continues.
fn edge(child: &Session, parent: &Session) -> Edge {
    if child.marked("_delegate_from", &parent.id) {
        return Edge::Helper;
    }
    if child.marked("_branched_from", &parent.id) {
        return Edge::Branch;
    }
    if child.marked("_reset_from", &parent.id) {
        return Edge::Another;
    }
    let end = parent.end.as_deref().unwrap_or_default();
    if end == "compression" && (child.source != "tool" || parent.source == "tool") {
        return Edge::Continues;
    }
    if matches!(child.source.as_str(), "tool" | "subagent") {
        return Edge::Helper;
    }
    if end == "branched" && parent.ended.is_none_or(|e| child.started >= e) {
        return Edge::Branch;
    }
    // A new conversation of the same chat, or one whose tie to its parent is not known: it is shown.
    Edge::Another
}

struct Row {
    role: String,
    content: Option<String>,
    at: Option<f64>,
    tool_call_id: Option<String>,
    tool_calls: Option<String>,
    tool_name: Option<String>,
    reasoning: Option<String>,
    items: Option<String>,
    summary: bool,
    active: bool,
    compacted: bool,
    sidecar: Option<String>,
    display: Option<String>,
    metadata: Option<String>,
    uid: Option<String>,
}

fn rows(conn: &Connection, have: &HashSet<String>, session: &str) -> Result<Vec<Row>, String> {
    // In the order they were written: a clock may go back.
    let sql = format!(
        "SELECT {} FROM messages WHERE session_id = ?1 ORDER BY id",
        select(
            have,
            &[
                "role",
                "content",
                "timestamp",
                "tool_call_id",
                "tool_calls",
                "tool_name",
                "reasoning_content",
                "reasoning",
                "codex_message_items",
                "_compressed_summary",
                "active",
                "compacted",
                "api_content",
                "display_kind",
                "display_metadata",
                "message_uid",
            ],
        ),
    );
    let no_active = !have.contains("active");
    let mut s = conn.prepare_cached(&sql).map_err(|e| e.to_string())?;
    s.query_map([session], |r| {
        Ok(Row {
            role: text(r, 0).unwrap_or_default(),
            content: text(r, 1),
            at: number(r, 2),
            tool_call_id: text(r, 3).filter(|i| !i.is_empty()),
            tool_calls: text(r, 4),
            tool_name: text(r, 5),
            reasoning: text(r, 6).filter(|t| !t.trim().is_empty()).or_else(|| text(r, 7)),
            items: text(r, 8),
            summary: flag(r, 9),
            active: no_active || flag(r, 10),
            compacted: flag(r, 11),
            sidecar: text(r, 12),
            display: text(r, 13).filter(|d| !d.is_empty()),
            metadata: text(r, 14),
            uid: text(r, 15).filter(|u| !u.is_empty()),
        })
    })
    .and_then(Iterator::collect)
    .map_err(|e| e.to_string())
}

/// The words and the pictures of a stored content.
fn decode(content: &str) -> (String, Vec<Attachment>) {
    let Some(json) = content.strip_prefix(JSON_MARK) else {
        return (content.to_owned(), Vec::new());
    };
    match serde_json::from_str::<Value>(json) {
        Ok(v) => parts(&v),
        // Unreadable, but not lost.
        Err(_) => (json.to_owned(), Vec::new()),
    }
}

fn parts(v: &Value) -> (String, Vec<Attachment>) {
    match v {
        Value::String(s) => (s.clone(), Vec::new()),
        Value::Array(list) => {
            let (mut words, mut files) = (Vec::new(), Vec::new());
            for p in list {
                if let Some(t) = p.as_str().or_else(|| p.get("text").and_then(Value::as_str)) {
                    words.push(t.to_owned());
                    continue;
                }
                let source = [
                    "image_url",
                    "input_image",
                    "image",
                    "url",
                    "path",
                    "file_path",
                    "source",
                ]
                .iter()
                .filter_map(|k| p.get(*k))
                .find_map(|s| {
                    s.as_str()
                        .or_else(|| s.get("url").and_then(Value::as_str))
                        .or_else(|| s.get("path").and_then(Value::as_str))
                });
                if let Some(s) = source {
                    files.push(attachment(s));
                }
            }
            (words.join("\n\n"), files)
        }
        Value::Object(o) => o
            .get("content")
            .or_else(|| o.get("text"))
            .map(parts)
            .unwrap_or_default(),
        Value::Null => (String::new(), Vec::new()),
        other => (other.to_string(), Vec::new()),
    }
}

/// The answer of a model whose words are only in its own items.
fn from_items(items: &str) -> String {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(items) else {
        return String::new();
    };
    list.iter()
        .filter_map(|i| i.get("content"))
        .map(|c| parts(c).0)
        .filter(|t| !t.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn steer(text: &str) -> Option<String> {
    let from = text.find(STEER_OPEN)?;
    let body = &text[from..];
    // The opening mark ends with its bracket, on its first line.
    let start = body.find(']').map(|i| i + 1)?;
    let end = body.find(STEER_CLOSE).filter(|e| *e >= start)?;
    let words = body[start..end].trim();
    (!words.is_empty()).then(|| words.to_owned())
}

/// What the person typed, without the skill Hermes put around it.
fn typed(text: &str) -> String {
    if let Some(rest) = text.strip_prefix(SKILL_CALLED) {
        let name = rest.split('"').nth(1).unwrap_or_default();
        let command = if name.starts_with('/') || name.is_empty() {
            name.to_owned()
        } else {
            format!("/{name}")
        };
        let words = if let Some(i) = text
            .find(BUNDLE_WORDS)
            .filter(|_| text.contains(" skill bundle,"))
        {
            let w = &text[i + BUNDLE_WORDS.len()..];
            w.split(BUNDLE_BODY).next().unwrap_or(w)
        } else if let Some(i) = text.rfind(SKILL_WORDS) {
            let w = &text[i + SKILL_WORDS.len()..];
            w.split(RUNTIME_NOTE).next().unwrap_or(w)
        } else {
            ""
        };
        let said = format!("{command} {}", words.trim());
        return if said.trim().is_empty() {
            text.to_owned()
        } else {
            said.trim().to_owned()
        };
    }
    if text.starts_with(SKILL_LOADED)
        && text.contains(SKILL_LOADED_MARK)
        && let Some(i) = text.rfind(SKILL_LOADED_END)
    {
        // The note may end with a bracket of its own.
        let words = text[i + SKILL_LOADED_END.len()..].trim_start_matches(']').trim();
        if !words.is_empty() {
            return words.to_owned();
        }
    }
    text.to_owned()
}

/// The messages already read of a conversation, to recognize their copies.
#[derive(Default)]
struct Seen {
    rows: HashSet<(String, String, u64, String)>,
    results: HashSet<String>,
}

impl Seen {
    /// Whether the row is new.
    fn first(&mut self, r: &Row, words: &str) -> bool {
        let at = r.at.unwrap_or(0.0).to_bits();
        if r.role == "tool" {
            let id = r
                .tool_call_id
                .clone()
                .or_else(|| r.uid.clone())
                .map(|i| format!("{i}@{}", if r.tool_call_id.is_some() { 0 } else { at }));
            if let Some(id) = id {
                return self.results.insert(id);
            }
        }
        // Without a time, two messages that read the same may both be real.
        if r.at.is_none() {
            return true;
        }
        let calls = calls(r).into_iter().map(|c| c.0).collect::<Vec<_>>().join(",");
        self.rows
            .insert((r.role.clone(), words.trim().to_owned(), at, calls))
    }
}

/// The tools an answer called: their id, name and input.
fn calls(r: &Row) -> Vec<(String, String, String)> {
    let Some(Ok(Value::Array(list))) = r.tool_calls.as_deref().map(serde_json::from_str::<Value>) else {
        return Vec::new();
    };
    list.iter()
        .map(|c| {
            let f = c.get("function").unwrap_or(c);
            let input = match f.get("arguments").or_else(|| f.get("input")) {
                Some(Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
                None => String::new(),
            };
            let word = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_owned();
            (
                word(c.get("id").or_else(|| c.get("call_id"))),
                word(f.get("name")),
                input,
            )
        })
        .collect()
}

fn add(t: &mut Turns, seen: &mut Seen, r: &Row, model: Option<&str>) {
    if !r.active && !r.compacted {
        t.aside.undone += 1;
        return;
    }
    let model_only = r
        .metadata
        .as_deref()
        .and_then(|m| serde_json::from_str::<Value>(m).ok())
        .and_then(|m| m.get("model_only").cloned())
        .is_some_and(|v| v != Value::Bool(false) && v != Value::from(0));
    if model_only {
        t.aside.internal += 1;
        return;
    }
    let at = r.at.and_then(unix);
    let (mut words, files) = r.content.as_deref().map(decode).unwrap_or_default();
    let summary = r.summary || words.trim_start().starts_with(SUMMARY_HEAD);
    match r.role.as_str() {
        "user" => {
            if summary || words.trim_start().starts_with(PRIOR_HEAD) {
                t.aside.internal += 1;
                // The next request may have been written after the summary, in the same message.
                let Some(rest) = words
                    .rfind(SUMMARY_END)
                    .and_then(|i| words[i..].split_once('\n'))
                    .map(|(_, rest)| rest.trim().to_owned())
                    .filter(|rest| !rest.is_empty())
                else {
                    return;
                };
                words = rest;
            }
            if words.trim_start().starts_with(RESTATED) {
                t.aside.internal += 1;
                return;
            }
            match r.display.as_deref() {
                None => words = typed(&words),
                Some("steer") => {
                    words = steer(&words)
                        .or_else(|| r.sidecar.as_deref().and_then(steer))
                        .unwrap_or(words);
                }
                // Written by Hermes, not by the person.
                Some(_) => {
                    t.aside.internal += 1;
                    return;
                }
            }
            if seen.first(r, &words) {
                t.user(&words, at, files);
            } else {
                t.aside.copies += 1;
            }
        }
        "assistant" => {
            if summary || r.display.as_deref() == Some("hidden") {
                t.aside.internal += 1;
                return;
            }
            if words.trim().is_empty()
                && let Some(items) = &r.items
            {
                words = from_items(items);
            }
            if !seen.first(r, &words) {
                t.aside.copies += 1;
                return;
            }
            if let Some(thought) = &r.reasoning {
                t.thought(thought);
            }
            for f in files {
                t.made(f);
            }
            t.agent(&words, at, model);
            for (id, name, input) in calls(r) {
                t.call(&id, &name, &input);
            }
        }
        "tool" => {
            if !seen.first(r, &words) {
                t.aside.copies += 1;
                return;
            }
            for f in files {
                t.made(f);
            }
            let id = r.tool_call_id.as_deref().unwrap_or_default();
            t.result(id, r.tool_name.as_deref(), &words, false);
        }
        // The instructions of the agent, kept with its settings.
        _ => t.aside.internal += 1,
    }
}

pub fn read(path: &Path, each: &mut dyn FnMut(Conversation) -> bool) -> Result<(), String> {
    let conn = open(path)?;
    let all = sessions(&conn)?;
    let have = columns(&conn, "messages")?;
    let models = columns(&conn, "sessions")?.contains("model");
    let by_id: HashMap<&str, usize> = all.iter().enumerate().map(|(i, s)| (s.id.as_str(), i)).collect();
    let parent_of = |i: usize| -> Option<usize> {
        let p = *by_id.get(all[i].parent.as_deref()?)?;
        (p != i).then_some(p)
    };

    // The child each session goes on in. When it was tried several times, the one that went
    // furthest; the others are ways not taken, kept as branches.
    let mut next: HashMap<usize, usize> = HashMap::new();
    for (i, s) in all.iter().enumerate() {
        let Some(p) = parent_of(i) else { continue };
        if edge(s, &all[p]) != Edge::Continues {
            continue;
        }
        let rank = |x: usize| {
            (
                all[x].end.as_deref() == Some("compression"),
                all[x].ended.is_none(),
            )
        };
        match next.get(&p) {
            Some(old) if rank(*old) > rank(i) => {}
            _ => {
                next.insert(p, i);
            }
        }
    }
    let continued: HashSet<usize> = next.values().copied().collect();
    // The first session of the conversation a session belongs to.
    let first_of = |mut i: usize| {
        for _ in 0..all.len() {
            match parent_of(i) {
                Some(p) if next.get(&p) == Some(&i) => i = p,
                _ => break,
            }
        }
        i
    };

    let mut done: HashSet<usize> = HashSet::new();
    let order = (0..all.len())
        .filter(|i| !continued.contains(i))
        // Sessions that only point at each other have no first one: each is read all the same.
        .chain(0..all.len());
    for root in order {
        if done.contains(&root) {
            continue;
        }
        let mut chain = Vec::new();
        let mut at = Some(root);
        while let Some(i) = at {
            if !done.insert(i) {
                break;
            }
            chain.push(i);
            at = next.get(&i).copied();
        }
        let s = &all[root];
        let mut kind = if matches!(s.source.as_str(), "cron" | "kanban") {
            Kind::Automation
        } else {
            Kind::Chat
        };
        let mut parent = None;
        if let Some(p) = parent_of(root) {
            let from = match edge(s, &all[p]) {
                Edge::Branch | Edge::Continues => Some(Kind::Branch),
                Edge::Helper => Some(Kind::Helper),
                Edge::Another => None,
            };
            if let Some(k) = from {
                kind = k;
                parent = Some(format!("hermes:{}", all[first_of(p)].id));
            }
        } else if matches!(s.source.as_str(), "tool" | "subagent") {
            kind = Kind::Helper;
        }

        let mut turns = Turns::default();
        let mut seen = Seen::default();
        for i in &chain {
            let id = &all[*i].id;
            let model: Option<String> = if models {
                conn.query_row("SELECT model FROM sessions WHERE id = ?1", [id], |r| {
                    Ok(text(r, 0))
                })
                .unwrap_or_default()
            } else {
                None
            };
            for r in rows(&conn, &have, id)? {
                add(&mut turns, &mut seen, &r, model.as_deref());
            }
        }
        let made = turns.finish(Conversation {
            key: format!("hermes:{}", s.id),
            // The first title is the person's or the first words; the later ones add a number.
            title: chain
                .iter()
                .find_map(|i| all[*i].title.clone().filter(|t| !t.trim().is_empty())),
            started: unix(s.started),
            kind,
            parent,
            channel: Some(s.source.clone()).filter(|c| !c.is_empty()),
            records: chain.len(),
            ..Conversation::default()
        });
        if let Some(c) = made
            && !each(c)
        {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::super::{Format, Role, read_all};
    use super::*;

    const TABLES: &str = "
        CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT NOT NULL, created_source TEXT, session_key TEXT,
            model TEXT, model_config TEXT, parent_session_id TEXT, started_at REAL NOT NULL, ended_at REAL,
            end_reason TEXT, title TEXT);
        CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, role TEXT NOT NULL,
            content TEXT, tool_call_id TEXT, tool_calls TEXT, tool_name TEXT, timestamp REAL NOT NULL,
            reasoning TEXT, reasoning_content TEXT, codex_message_items TEXT,
            _compressed_summary INTEGER NOT NULL DEFAULT 0, active INTEGER NOT NULL DEFAULT 1,
            compacted INTEGER NOT NULL DEFAULT 0, api_content TEXT, display_kind TEXT, display_metadata TEXT,
            message_uid TEXT);";

    fn db(sql: &str) -> Vec<Conversation> {
        let p = super::super::testing::file("state.db", "");
        std::fs::remove_file(&p).unwrap();
        let c = Connection::open(&p).unwrap();
        c.execute_batch(TABLES).unwrap();
        c.execute_batch(sql).unwrap();
        drop(c);
        let out = read_all(Format::HermesDb, &p).unwrap();
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
        out
    }

    fn texts(c: &Conversation) -> Vec<&str> {
        c.messages.iter().map(|m| m.text.as_str()).collect()
    }

    #[test]
    fn a_conversation_cut_in_three_is_one() {
        let all = db("
            INSERT INTO sessions (id, source, started_at, ended_at, end_reason, title) VALUES
                ('a', 'telegram', 100, 200, 'compression', 'The garden'),
                ('b', 'telegram', 200, 300, 'compression', 'The garden #2'),
                ('c', 'telegram', 300, NULL, NULL, 'The garden #3');
            UPDATE sessions SET parent_session_id = 'a' WHERE id = 'b';
            UPDATE sessions SET parent_session_id = 'b' WHERE id = 'c';
            INSERT INTO messages (session_id, role, content, timestamp, _compressed_summary) VALUES
                ('a', 'user', 'What can I plant?', 101, 0), ('a', 'assistant', 'Tomatoes.', 102, 0),
                ('a', 'user', 'yes', 103, 0), ('a', 'assistant', 'Good.', 104, 0),
                ('b', 'user', '[CONTEXT COMPACTION — REFERENCE ONLY] earlier…', 200, 1),
                ('b', 'user', 'yes', 103, 0), ('b', 'assistant', 'Good.', 104, 0),
                ('b', 'user', 'yes', 210, 0), ('b', 'assistant', 'And basil.', 211, 0),
                ('c', 'assistant', 'And basil.', 211, 0), ('c', 'user', 'Thanks', 301, 0);");
        assert_eq!(all.len(), 1, "one conversation, not three");
        let c = &all[0];
        assert_eq!(
            texts(c),
            [
                "What can I plant?",
                "Tomatoes.",
                "yes",
                "Good.",
                "yes",
                "And basil.",
                "Thanks"
            ]
        );
        assert_eq!(c.title.as_deref(), Some("The garden"));
        assert_eq!((c.key.as_str(), c.records), ("hermes:a", 3));
        assert_eq!((c.aside.copies, c.aside.internal, c.aside.undone), (3, 1, 0));
        assert_eq!(c.channel.as_deref(), Some("telegram"));
        assert_eq!(c.kind, Kind::Chat);
    }

    #[test]
    fn a_branch_a_helper_and_a_new_chat_are_told_apart() {
        let all = db(r#"
            INSERT INTO sessions (id, source, session_key, started_at, ended_at, end_reason, parent_session_id, model_config) VALUES
                ('a', 'cli', 'k', 100, 200, 'compression', NULL, NULL),
                ('b', 'cli', 'k', 150, NULL, NULL, 'a', '{"_branched_from":"a"}'),
                ('h', 'subagent', 'k', 160, NULL, NULL, 'a', '{"_delegate_from":"a"}'),
                ('c', 'cli', 'k', 200, 300, 'session_reset', 'a', NULL),
                ('d', 'cli', 'k', 300, NULL, NULL, 'c', '{"_reset_from":"c"}'),
                ('e', 'cli', 'k', 400, NULL, NULL, 'b', '{"_branched_from":"a"}'),
                ('j', 'cron', NULL, 500, NULL, NULL, NULL, NULL);
            INSERT INTO messages (session_id, role, content, timestamp)
                SELECT id, 'user', 'in ' || id, started_at FROM sessions;"#);
        let find = |k: &str| all.iter().find(|c| c.key == format!("hermes:{k}")).unwrap();
        assert_eq!(texts(find("a")), ["in a", "in c"]);
        assert_eq!(
            (find("b").kind, find("b").parent.as_deref()),
            (Kind::Branch, Some("hermes:a"))
        );
        assert_eq!(
            (find("h").kind, find("h").parent.as_deref()),
            (Kind::Helper, Some("hermes:a"))
        );
        assert_eq!((find("d").kind, find("d").parent.as_deref()), (Kind::Chat, None));
        // An inherited mark names another session: it does not make a branch.
        assert_eq!(find("e").kind, Kind::Chat);
        assert_eq!(find("j").kind, Kind::Automation);
        assert_eq!(all.len(), 6);
    }

    #[test]
    fn what_was_archived_in_place_comes_once_and_what_was_undone_does_not() {
        let all = db("
            INSERT INTO sessions (id, source, started_at) VALUES ('a', 'cli', 100);
            INSERT INTO messages (session_id, role, content, timestamp, active, compacted) VALUES
                ('a', 'user', 'First', 101, 0, 1), ('a', 'assistant', '    code', 102, 0, 1),
                ('a', 'user', 'A mistake', 103, 0, 0),
                ('a', 'assistant', '    code', 102, 1, 0), ('a', 'user', 'Next', 104, 1, 0);");
        assert_eq!(texts(&all[0]), ["First", "    code", "Next"]);
        assert_eq!((all[0].aside.copies, all[0].aside.undone), (1, 1));
    }

    #[test]
    fn tools_reasoning_pictures_and_hidden_answers_are_read() {
        let all = db(r#"
            INSERT INTO sessions (id, source, model, started_at) VALUES ('a', 'cli', 'x/model', 100);
            INSERT INTO messages (session_id, role, content, timestamp, tool_calls, tool_call_id, tool_name, reasoning, codex_message_items) VALUES
                ('a', 'user', char(0) || 'json:[{"type":"text","text":"Look"},{"type":"image_url","image_url":{"url":"/home/me/.hermes/images/cat.png"}}]', 101, NULL, NULL, NULL, NULL, NULL),
                ('a', 'assistant', '', 102, '[{"id":"t1","function":{"name":"terminal","arguments":"{\"command\":\"ls\"}"}}]', NULL, NULL, 'Let me see.', NULL),
                ('a', 'tool', 'cat.png', 103, NULL, 't1', 'terminal', NULL, NULL),
                ('a', 'assistant', NULL, 104, NULL, NULL, NULL, NULL, '[{"type":"message","content":[{"type":"output_text","text":"A cat."}]}]');"#);
        let m = &all[0].messages;
        assert_eq!(texts(&all[0]), ["Look", "A cat."]);
        assert_eq!(m[0].extra.attachments[0].name, "cat.png");
        let extra = &m[1].extra;
        assert_eq!(extra.thinking.as_deref(), Some("Let me see."));
        assert_eq!(extra.model.as_deref(), Some("x/model"));
        assert_eq!(extra.steps[0].tool, "terminal");
        assert_eq!(extra.steps[0].input, r#"{"command":"ls"}"#);
        assert_eq!(extra.steps[0].output.as_deref(), Some("cat.png"));
    }

    #[test]
    fn only_the_words_of_the_person_are_theirs() {
        let all = db(r#"
            INSERT INTO sessions (id, source, started_at) VALUES ('a', 'cli', 100);
            INSERT INTO messages (session_id, role, content, timestamp, display_kind, api_content, display_metadata) VALUES
                ('a', 'user', '[IMPORTANT: The user has invoked the "recipes" skill. The full skill content is loaded below.]' || char(10) || 'A very long skill' || char(10) || 'The user has provided the following instruction alongside the skill invocation: a cake' || char(10) || char(10) || '[Runtime note: x]', 101, NULL, NULL, NULL),
                ('a', 'user', '[OUT-OF-BAND USER MESSAGE — a direct message]' || char(10) || 'without eggs' || char(10) || '[/OUT-OF-BAND USER MESSAGE]', 102, 'steer', NULL, NULL),
                ('a', 'user', 'A process ended', 103, 'notification', NULL, NULL),
                ('a', 'user', 'For the model', 104, NULL, NULL, '{"model_only": true}'),
                ('a', 'user', '[CONTEXT COMPACTION — REFERENCE ONLY] …' || char(10) || '--- END OF CONTEXT SUMMARY — respond to the message below, not the summary above ---' || char(10) || char(10) || 'And a pie?', 105, NULL, NULL, NULL),
                ('a', 'system', 'You are Hermes', 106, NULL, NULL, NULL);"#);
        assert_eq!(texts(&all[0]), ["/recipes a cake", "without eggs", "And a pie?"]);
        assert!(all[0].messages.iter().all(|m| m.role == Role::User));
        assert_eq!(all[0].aside.internal, 4);
    }

    #[test]
    fn an_old_version_without_those_columns_is_read_too() {
        let p = super::super::testing::file("state.db", "");
        std::fs::remove_file(&p).unwrap();
        let c = Connection::open(&p).unwrap();
        c.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, started_at REAL);
             CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, timestamp REAL);
             INSERT INTO sessions VALUES ('s', 100);
             INSERT INTO messages VALUES (1, 's', 'user', 'Hello', 101), (2, 's', 'assistant', 'Hi', 102);",
        )
        .unwrap();
        drop(c);
        let all = read_all(Format::HermesDb, &p).unwrap();
        assert_eq!(texts(&all[0]), ["Hello", "Hi"]);
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }

    #[test]
    fn sessions_that_point_at_each_other_do_not_go_round() {
        let all = db("
            INSERT INTO sessions (id, source, started_at, end_reason, parent_session_id) VALUES
                ('a', 'cli', 100, 'compression', 'b'), ('b', 'cli', 200, 'compression', 'a');
            INSERT INTO messages (session_id, role, content, timestamp) VALUES
                ('a', 'user', 'One', 101), ('b', 'user', 'Two', 201);");
        assert_eq!(all.len(), 1);
        assert_eq!(texts(&all[0]), ["One", "Two"]);
    }
}
