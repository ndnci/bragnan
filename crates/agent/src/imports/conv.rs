//! Conversations of other agents: OpenClaw and Claude Code transcripts (JSON lines), Hermes
//! Agent's `state.db` (SQLite) and ChatGPT's `conversations.json`. Only what the person and the
//! assistant said is kept; tool calls, tool results and hidden messages are not.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::{Duration, Instant};

use bragnan_core::redact::mask_secret_lines;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Conversations read from one archive, at most.
pub const MAX_CONVERSATIONS: usize = 5_000;
/// Messages kept per conversation, at most.
pub const MAX_MESSAGES: usize = 10_000;
/// The messages table's limit.
const MAX_CONTENT: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    OpenclawJsonl,
    ClaudeJsonl,
    HermesDb,
    ChatgptJson,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Agent,
}

#[derive(Debug, Clone)]
pub struct Message {
    pub role: Role,
    pub text: String,
    pub at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone)]
pub struct Conversation {
    /// Stable per source (`<platform>:<id>`): the same conversation is not imported twice.
    pub key: String,
    pub title: Option<String>,
    pub started: Option<OffsetDateTime>,
    pub messages: Vec<Message>,
}

fn clean(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let masked = mask_secret_lines(t);
    Some(masked.chars().take(MAX_CONTENT).collect())
}

fn title_of(messages: &[Message]) -> Option<String> {
    messages.iter().find(|m| m.role == Role::User).map(|m| {
        let line = m.text.lines().next().unwrap_or_default();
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

/// The text of a message's content: a string, or the `text` parts of a list.
fn text_of(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => clean(s),
        Value::Array(parts) => {
            let texts: Vec<&str> = parts
                .iter()
                .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect();
            clean(&texts.join("\n\n"))
        }
        _ => None,
    }
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn finish(
    key: String,
    title: Option<String>,
    started: Option<OffsetDateTime>,
    mut messages: Vec<Message>,
) -> Option<Conversation> {
    if messages.is_empty() {
        return None;
    }
    messages.truncate(MAX_MESSAGES);
    let title = title
        .map(|t| t.trim().chars().take(200).collect::<String>())
        .filter(|t| !t.is_empty())
        .or_else(|| title_of(&messages));
    let started = started.or_else(|| messages.iter().find_map(|m| m.at));
    Some(Conversation {
        key: key.chars().take(300).collect(),
        title,
        started,
        messages,
    })
}

fn lines(path: &Path) -> Result<impl Iterator<Item = Value>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    Ok(BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str::<Value>(&l).ok()))
}

/// An OpenClaw transcript: a `session` header, then `message` entries.
fn openclaw(path: &Path) -> Result<Vec<Conversation>, String> {
    let mut id = stem(path);
    let mut started = None;
    let mut messages = Vec::new();
    for v in lines(path)? {
        match v.get("type").and_then(Value::as_str) {
            Some("session") => {
                if let Some(i) = v.get("id").and_then(Value::as_str) {
                    id = i.to_owned();
                }
                started = v.get("timestamp").and_then(iso);
            }
            Some("message") => {
                let Some(m) = v.get("message") else { continue };
                let role = match m.get("role").and_then(Value::as_str) {
                    Some("user") => Role::User,
                    Some("assistant") => Role::Agent,
                    _ => continue,
                };
                let Some(text) = m.get("content").and_then(text_of) else {
                    continue;
                };
                let at = v
                    .get("timestamp")
                    .and_then(iso)
                    .or_else(|| m.get("timestamp").and_then(iso));
                messages.push(Message { role, text, at });
            }
            _ => {}
        }
    }
    Ok(finish(format!("openclaw:{id}"), None, started, messages)
        .into_iter()
        .collect())
}

/// A Claude Code transcript: `user` and `assistant` lines (tool results, meta and side chains
/// skipped), and an optional `summary` line for the title.
fn claude(path: &Path) -> Result<Vec<Conversation>, String> {
    let mut id = stem(path);
    let mut title = None;
    let mut messages = Vec::new();
    for v in lines(path)? {
        let kind = v.get("type").and_then(Value::as_str);
        if kind == Some("summary") {
            title = v.get("summary").and_then(Value::as_str).map(str::to_owned);
            continue;
        }
        let role = match kind {
            Some("user") => Role::User,
            Some("assistant") => Role::Agent,
            _ => continue,
        };
        if v.get("isMeta") == Some(&Value::Bool(true)) || v.get("isSidechain") == Some(&Value::Bool(true)) {
            continue;
        }
        if let Some(s) = v.get("sessionId").and_then(Value::as_str) {
            id = s.to_owned();
        }
        let Some(text) = v.get("message").and_then(|m| m.get("content")).and_then(text_of) else {
            continue;
        };
        messages.push(Message {
            role,
            text,
            at: v.get("timestamp").and_then(iso),
        });
    }
    Ok(finish(format!("claude_code:{id}"), title, None, messages)
        .into_iter()
        .collect())
}

/// ChatGPT's export: each conversation is a tree of messages; the branch shown last
/// (`current_node` up to the root) is the conversation.
fn chatgpt(path: &Path) -> Result<Vec<Conversation>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let all: Value = serde_json::from_reader(BufReader::new(f)).map_err(|e| e.to_string())?;
    let Value::Array(list) = all else {
        return Err("not a list".into());
    };
    let mut out = Vec::new();
    for (n, c) in list.iter().enumerate().take(MAX_CONVERSATIONS) {
        let Some(mapping) = c.get("mapping").and_then(Value::as_object) else {
            continue;
        };
        let mut chain = Vec::new();
        let mut node = c.get("current_node").and_then(Value::as_str).map(str::to_owned);
        while let Some(id) = node.take() {
            if chain.len() > 100_000 {
                break;
            }
            let Some(entry) = mapping.get(&id) else { break };
            chain.push(entry);
            node = entry.get("parent").and_then(Value::as_str).map(str::to_owned);
        }
        chain.reverse();
        let mut messages = Vec::new();
        for entry in chain {
            let Some(m) = entry.get("message").filter(|m| !m.is_null()) else {
                continue;
            };
            let hidden = m
                .pointer("/metadata/is_visually_hidden_from_conversation")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let role = match m.pointer("/author/role").and_then(Value::as_str) {
                Some("user") => Role::User,
                Some("assistant") => Role::Agent,
                _ => continue,
            };
            let content_type = m.pointer("/content/content_type").and_then(Value::as_str);
            if hidden || !matches!(content_type, Some("text" | "multimodal_text")) {
                continue;
            }
            let parts: Vec<&str> = m
                .pointer("/content/parts")
                .and_then(Value::as_array)
                .map(|p| p.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let Some(text) = clean(&parts.join("\n\n")) else {
                continue;
            };
            messages.push(Message {
                role,
                text,
                at: m.get("create_time").and_then(iso),
            });
        }
        let id = c
            .get("conversation_id")
            .or_else(|| c.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{n}"));
        let title = c.get("title").and_then(Value::as_str).map(str::to_owned);
        out.extend(finish(
            format!("chatgpt:{id}"),
            title,
            c.get("create_time").and_then(iso),
            messages,
        ));
    }
    Ok(out)
}

/// Hermes Agent's `state.db`: `sessions` and their `messages`. The file comes from elsewhere:
/// it is opened without triggers, views, extensions or attached databases, statements may only
/// read, and every one is cut short after a few seconds. It is the import's own copy, so SQLite
/// may apply a write-ahead log (`state.db-wal`) found next to it.
fn hermes(path: &Path) -> Result<Vec<Conversation>, String> {
    use rusqlite::config::DbConfig;
    use rusqlite::{Connection, OpenFlags};
    let mut conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(|e| e.to_string())?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .and_then(|_| conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false))
        .and_then(|_| conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false))
        .and_then(|_| conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false))
        .and_then(|_| conn.pragma_update(None, "query_only", true))
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    conn.progress_handler(10_000, Some(move || start.elapsed() > Duration::from_secs(20)))
        .map_err(|e| e.to_string())?;
    let has_title: bool = conn
        .prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'title'")
        .and_then(|mut s| s.exists([]))
        .map_err(|e| e.to_string())?;
    let sql = if has_title {
        "SELECT id, title, started_at FROM sessions ORDER BY started_at LIMIT 5000"
    } else {
        "SELECT id, NULL, started_at FROM sessions ORDER BY started_at LIMIT 5000"
    };
    let sessions: Vec<(String, Option<String>, Option<f64>)> = conn
        .prepare(sql)
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT role, content, timestamp FROM messages WHERE session_id = ?1
             ORDER BY timestamp, id LIMIT 10000",
        )
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (id, title, started) in sessions {
        let rows: Vec<(String, Option<String>, Option<f64>)> = stmt
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            .map_err(|e| e.to_string())?;
        let messages = rows
            .into_iter()
            .filter_map(|(role, content, at)| {
                let role = match role.as_str() {
                    "user" => Role::User,
                    "assistant" => Role::Agent,
                    _ => return None,
                };
                Some(Message {
                    role,
                    text: clean(content.as_deref()?)?,
                    at: at.and_then(unix),
                })
            })
            .collect();
        out.extend(finish(
            format!("hermes:{id}"),
            title,
            started.and_then(unix),
            messages,
        ));
    }
    Ok(out)
}

/// Reads the conversations of one file.
pub fn read(format: Format, path: &Path) -> Result<Vec<Conversation>, String> {
    let mut out = match format {
        Format::OpenclawJsonl => openclaw(path),
        Format::ClaudeJsonl => claude(path),
        Format::HermesDb => hermes(path),
        Format::ChatgptJson => chatgpt(path),
    }?;
    out.truncate(MAX_CONVERSATIONS);
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn file(name: &str, text: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bragnan-conv-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    #[test]
    fn claude_code_keeps_what_was_said_only() {
        let p = file(
            "abc.jsonl",
            concat!(
                r#"{"type":"summary","summary":"Fix the build"}"#,
                "\n",
                r#"{"type":"user","sessionId":"s1","timestamp":"2026-11-02T10:00:00Z","message":{"role":"user","content":"Why does it fail?"}}"#,
                "\n",
                r#"{"type":"assistant","sessionId":"s1","timestamp":"2026-11-02T10:00:05Z","message":{"role":"assistant","content":[{"type":"text","text":"A missing file."},{"type":"tool_use","name":"Read"}]}}"#,
                "\n",
                r#"{"type":"user","sessionId":"s1","message":{"role":"user","content":[{"type":"tool_result","content":"secret output"}]}}"#,
                "\n",
                r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"<command>"}}"#,
                "\nnot json\n",
                r#"{"type":"user","sessionId":"s1","message":{"role":"user","content":"my api_key: sk-abcdefghijklmnop1234"}}"#,
            ),
        );
        let c = read(Format::ClaudeJsonl, &p).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].key, "claude_code:s1");
        assert_eq!(c[0].title.as_deref(), Some("Fix the build"));
        let texts: Vec<&str> = c[0].messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts[..2], ["Why does it fail?", "A missing file."]);
        assert_eq!(texts.len(), 3);
        assert!(!texts[2].contains("sk-abc"), "{}", texts[2]);
        assert_eq!(c[0].started.unwrap().unix_timestamp(), 1_793_613_600);
    }

    #[test]
    fn chatgpt_follows_the_branch_shown_last() {
        let p = file(
            "conversations.json",
            r#"[{"title":"Trip","create_time":1700000000.5,"conversation_id":"c1","current_node":"d",
                "mapping":{
                  "r":{"message":null,"parent":null},
                  "s":{"message":{"author":{"role":"system"},"content":{"content_type":"text","parts":[""]}},"parent":"r"},
                  "a":{"message":{"author":{"role":"user"},"create_time":1700000001,"content":{"content_type":"text","parts":["Plan a trip"]}},"parent":"s"},
                  "b":{"message":{"author":{"role":"assistant"},"content":{"content_type":"text","parts":["Old answer"]}},"parent":"a"},
                  "c":{"message":{"author":{"role":"assistant"},"content":{"content_type":"text","parts":["Where to?"]}},"parent":"a"},
                  "d":{"message":{"author":{"role":"tool"},"content":{"content_type":"text","parts":["x"]}},"parent":"c"}}}]"#,
        );
        let c = read(Format::ChatgptJson, &p).unwrap();
        assert_eq!(c[0].key, "chatgpt:c1");
        assert_eq!(c[0].title.as_deref(), Some("Trip"));
        let texts: Vec<&str> = c[0].messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["Plan a trip", "Where to?"]);
    }

    #[test]
    fn openclaw_reads_session_and_messages() {
        let p = file(
            "f.jsonl",
            concat!(
                r#"{"type":"session","id":"oc1","timestamp":"2026-10-01T08:00:00Z","cwd":"/home/x"}"#,
                "\n",
                r#"{"type":"message","id":"1","timestamp":"2026-10-01T08:00:01Z","message":{"role":"user","content":[{"type":"text","text":"Remind me"}]}}"#,
                "\n",
                r#"{"type":"message","id":"2","message":{"role":"toolResult","content":"x"}}"#,
                "\n",
                r#"{"type":"message","id":"3","message":{"role":"assistant","content":"Done","timestamp":1759305602000}}"#,
            ),
        );
        let c = read(Format::OpenclawJsonl, &p).unwrap();
        assert_eq!(c[0].key, "openclaw:oc1");
        assert_eq!(c[0].title.as_deref(), Some("Remind me"));
        assert_eq!(c[0].messages.len(), 2);
        assert_eq!(c[0].messages[1].at.unwrap().unix_timestamp(), 1_759_305_602);
    }
}
