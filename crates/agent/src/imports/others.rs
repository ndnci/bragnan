//! Archives of the other assistants (ADR-0135), told by what their files hold: many use the same names
//! (`conversations.json`, `sessions.db`), and people rename what they download.

use std::collections::BTreeMap;
use std::io::{BufRead, Read};
use std::path::Path;

use serde_json::Value;

use super::conv::{Format, json, sqlite};
use super::scan::{Doc, Platform};
use super::stores::{self, Store};

/// Files looked into, at most: an export is a few of them, or thousands of the same.
const MAX_LOOKED: usize = 20_000;

fn ending(rel: &str) -> &str {
    rel.rsplit_once('.').map_or("", |(_, e)| e)
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn has(v: &Value, key: &str) -> bool {
    v.get(key).is_some()
}

/// What a file of conversations is, from what it holds.
fn of_json(full: &Path, name: &str) -> Option<(Platform, Format)> {
    let shape = json::shape(full);
    if let Some(c) = &shape.first {
        return Some(if has(c, "chat_messages") {
            (Platform::Claude, Format::Claude)
        } else if has(c, "mapping") {
            // The same tree as ChatGPT's, with its own dates.
            if has(c, "inserted_at") {
                (Platform::Deepseek, Format::Deepseek)
            } else {
                (Platform::Chatgpt, Format::ChatgptJson)
            }
        } else if has(c, "conversation_log") {
            (Platform::Khoj, Format::Khoj)
        } else if c.get("chat").is_some_and(Value::is_object) {
            (Platform::OpenWebui, Format::WebuiJson)
        } else if has(c, "conversationId") && (has(c, "messages") || has(c, "messagesTree")) {
            (Platform::Librechat, Format::Librechat)
        } else if has(c, "chatId") && (has(c, "contentChunks") || has(c, "content")) {
            (Platform::Mistral, Format::Vibe)
        } else if has(c, "time") && (has(c, "header") || has(c, "products")) {
            // One entry says what the list is: Google makes one for each of its products.
            (Platform::Gemini, Format::Gemini)
        } else {
            return None;
        });
    }
    let key = |k: &str| shape.keys.iter().any(|x| x == k);
    if name == "openbot-transfer.json" {
        Some((Platform::Openbot, Format::Openbot))
    } else if key("schemaHash") && key("data") {
        Some((Platform::Lobehub, Format::Lobehub))
    } else if key("conversationId") && (key("messages") || key("messagesTree")) {
        Some((Platform::Librechat, Format::Librechat))
    } else if key("chat-sessions-list")
        || shape.keys.iter().any(|k| k.starts_with("session:"))
        || (name == "session.json" && key("messages"))
    {
        Some((Platform::Chatbox, Format::ChatboxJson))
    } else if name.contains("grok") && key("conversations") {
        Some((Platform::Grok, Format::Grok))
    } else if key("conversations") {
        let mut first = None;
        let _ = json::elements(full, &["conversations"], |_, c| {
            first = Some(c);
            false
        });
        let c = first?;
        if has(&c, "entries") || has(&c, "context_uuid") {
            Some((Platform::Perplexity, Format::Perplexity))
        } else if has(&c, "responses") {
            Some((Platform::Grok, Format::Grok))
        } else if has(&c, "chat_messages") {
            Some((Platform::Claude, Format::Claude))
        } else if has(&c, "conversation_log") {
            Some((Platform::Khoj, Format::Khoj))
        } else {
            None
        }
    } else {
        None
    }
}

fn of_database(full: &Path, name: &str) -> Option<(Platform, Format)> {
    let conn = sqlite::open(full).ok()?;
    let holds = |table: &str, want: &[&str]| {
        sqlite::columns(&conn, table).is_ok_and(|have| want.iter().all(|w| have.contains(*w)))
    };
    // The most telling first: several of them have a table of messages.
    Some(if holds("messages", &["session_id", "tool_calls", "timestamp"]) {
        (Platform::Hermes, Format::HermesDb)
    } else if holds("workspace_chats", &["prompt", "response"]) {
        (Platform::Anythingllm, Format::Anythingllm)
    } else if holds("chat", &["chat", "user_id"]) {
        (Platform::OpenWebui, Format::WebuiDb)
    } else if holds("messages", &["session_id", "content_json"]) {
        (Platform::Goose, Format::Goose)
    } else if holds("messages", &["session_key", "record"]) {
        (Platform::Nanobot, Format::Nanobot)
    } else if holds("sessions", &["session_key", "role", "content"]) {
        (Platform::Zeroclaw, Format::Zeroclaw)
    } else if holds("messages", &["thread_id", "data"]) && holds("threads", &["data"]) {
        (Platform::Jan, Format::JanDb)
    } else if holds("messages_in", &["content"]) || holds("messages_out", &["content"]) {
        (Platform::Nanoclaw, Format::Nanoclaw)
    } else if name != "state.db" && holds("messages", &["session_id", "role", "content", "created_at"]) {
        (Platform::Nullclaw, Format::Nullclaw)
    } else {
        return None;
    })
}

fn of_lines(full: &Path, rel: &str) -> Option<(Platform, Format)> {
    let f = std::fs::File::open(full).ok()?;
    let mut line = String::new();
    // A line may hold a picture.
    std::io::BufReader::new(f.take(20 * 1024 * 1024))
        .read_line(&mut line)
        .ok()?;
    let v: Value = serde_json::from_str(&line).ok()?;
    if matches!(
        v.get("type").and_then(Value::as_str),
        Some("session" | "thread" | "message")
    ) && (has(&v, "threadId") || has(&v, "session") || has(&v, "activeThreadId"))
    {
        return Some((Platform::Chatbox, Format::ChatboxLines));
    }
    let says = has(&v, "role") && (has(&v, "content") || has(&v, "tool_calls"));
    if says && name_of(rel) == "messages.jsonl" && full.with_file_name("thread.json").exists() {
        return Some((Platform::Jan, Format::JanLines));
    }
    let meta = full.with_extension("meta.json");
    (says && (meta.exists() || rel.contains(".picoclaw/"))).then_some((Platform::Picoclaw, Format::Picoclaw))
}

fn of_file(dir: &Path, rel: &str) -> Option<(Platform, Format)> {
    let full = dir.join(rel);
    match ending(rel) {
        "json" => of_json(&full, name_of(rel)),
        "jsonl" => of_lines(&full, rel),
        "db" | "sqlite" | "sqlite3" => of_database(&full, name_of(rel)),
        _ => None,
    }
}

/// An archive told by what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub platform: Platform,
    /// Its folder in the archive (`""` for the archive's root).
    pub root: String,
    /// Its files of conversations.
    pub formats: BTreeMap<String, Format>,
}

/// Folders where a program keeps what is not a conversation.
fn beside(rel: &str) -> bool {
    rel.split('/').any(|p| {
        matches!(
            p,
            "node_modules" | ".git" | ".venv" | "venv" | "__pycache__" | "skills"
        )
    })
}

/// The folder all of an assistant's things are in, from one of its files.
fn home_of(platform: Platform, file: &str) -> String {
    let named = match platform {
        Platform::Nanobot => ".nanobot/",
        Platform::Zeroclaw => ".zeroclaw/",
        Platform::Nullclaw => ".nullclaw/",
        Platform::Picoclaw => ".picoclaw/",
        _ => {
            return file
                .rsplit_once('/')
                .map_or(String::new(), |(d, _)| format!("{d}/"));
        }
    };
    if let Some(at) = file.find(named) {
        return file[..at + named.len()].to_owned();
    }
    // The folder itself was archived, under another name or none.
    for inside in ["workspace/", "sessions/", "memory/", "data/"] {
        if let Some(at) = file
            .find(inside)
            .filter(|at| *at == 0 || file[..*at].ends_with('/'))
        {
            return file[..at].to_owned();
        }
    }
    file.rsplit_once('/')
        .map_or(String::new(), |(d, _)| format!("{d}/"))
}

/// Looks into the files of an archive. The assistant with the most conversations files is the one it comes from.
pub fn look(dir: &Path, files: &[String]) -> Option<Known> {
    let mut found: BTreeMap<&'static str, (Platform, BTreeMap<String, Format>)> = BTreeMap::new();
    for rel in files.iter().filter(|f| !beside(f)).take(MAX_LOOKED) {
        if let Some((platform, format)) = of_file(dir, rel) {
            found
                .entry(platform.as_str())
                .or_insert_with(|| (platform, BTreeMap::new()))
                .1
                .insert(rel.clone(), format);
        }
    }
    let (platform, mut formats) = found.into_values().max_by_key(|(_, f)| f.len())?;
    // Both sides of a conversation are read together, from the first file.
    formats.retain(|rel, f| {
        *f != Format::Nanoclaw
            || !rel.ends_with("outbound.db")
            || !dir.join(rel).with_file_name("inbound.db").exists()
    });
    let root = formats
        .keys()
        .map(|f| home_of(platform, f))
        .min_by_key(|d| (d.matches('/').count(), d.clone()))
        .unwrap_or_default();
    Some(Known {
        platform,
        root,
        formats,
    })
}

// ── What they remember, kept elsewhere than in a file of its own ─────────────

/// The longest document made of what a database or an export remembers.
const MAX_DOC: usize = 500_000;

fn doc(path: &str, part: &str, layer: &'static str, text: String) -> Option<Doc> {
    let text: String = text.trim().chars().take(MAX_DOC).collect();
    (!text.is_empty()).then(|| Doc {
        path: if part.is_empty() {
            path.to_owned()
        } else {
            format!("{path}#{part}")
        },
        layer,
        instructions: false,
        date: None,
        text,
    })
}

fn rows(conn: &rusqlite::Connection, table: &str, want: &[&str]) -> Vec<Vec<String>> {
    let read = || -> Result<Vec<Vec<String>>, String> {
        let have = sqlite::columns(conn, table)?;
        if want.first().is_none_or(|w| !have.contains(*w)) {
            return Ok(Vec::new());
        }
        let cols = sqlite::select(&have, want);
        let mut q = conn
            .prepare(&format!("SELECT {cols} FROM \"{table}\" ORDER BY rowid"))
            .map_err(|e| e.to_string())?;
        let mut found = q.query([]).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while let Some(r) = found.next().map_err(|e| e.to_string())? {
            out.push(
                (0..want.len())
                    .map(|i| sqlite::text(r, i).unwrap_or_default())
                    .collect(),
            );
        }
        Ok(out)
    };
    read().unwrap_or_default()
}

/// The memory held in a database: one line a memory, under its own words.
fn of_memories(full: &Path, rel: &str) -> Vec<Doc> {
    let Ok(conn) = sqlite::open(full) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // ZeroClaw and NullClaw: a key, its text and its category.
    let mut lines = String::new();
    for r in rows(&conn, "memories", &["content", "key", "category"]) {
        // What was said is with the conversations.
        if r[2] == "conversation" {
            continue;
        }
        let key = r[1].trim();
        lines.push_str(&if key.is_empty() {
            format!("- {}\n", r[0].trim())
        } else {
            format!("- {key}: {}\n", r[0].trim())
        });
    }
    out.extend(doc(rel, "memories", "semantic", lines));
    // Open WebUI.
    let kept: String = rows(&conn, "memory", &["content"])
        .iter()
        .map(|r| format!("- {}\n", r[0].trim()))
        .collect();
    out.extend(doc(rel, "memory", "semantic", kept));
    for (n, r) in rows(&conn, "note", &["data", "title"]).iter().enumerate() {
        let body = serde_json::from_str::<Value>(&r[0]).ok().and_then(|v| {
            v.pointer("/content/md")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
        if let Some(body) = body {
            out.extend(doc(
                rel,
                &format!("note {}", n + 1),
                "episodic",
                format!("# {}\n\n{body}", r[1]),
            ));
        }
    }
    out
}

fn text_of<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .unwrap_or_default()
        .trim()
}

/// Claude's projects and memory, beside its conversations.
fn of_claude(full: &Path, rel: &str) -> Vec<Doc> {
    let mut out = Vec::new();
    let _ = json::elements(full, &["projects", "memories"], |n, v| {
        let part = |what: &str| format!("{what} {}", n + 1);
        if v.get("docs").is_some() || v.get("prompt_template").is_some() {
            let mut text = format!(
                "# {}\n\n{}\n",
                text_of(&v, &["name"]),
                text_of(&v, &["description"])
            );
            let asked = text_of(&v, &["prompt_template"]);
            if !asked.is_empty() {
                text.push_str(&format!("\n## Instructions\n\n{asked}\n"));
            }
            for d in v.get("docs").and_then(Value::as_array).into_iter().flatten() {
                text.push_str(&format!(
                    "\n## {}\n\n{}\n",
                    text_of(d, &["filename"]),
                    text_of(d, &["content"])
                ));
            }
            out.extend(doc(rel, &part("project"), "semantic", text));
        }
        let known = text_of(&v, &["conversations_memory"]);
        out.extend(doc(rel, &part("memory"), "semantic", known.to_owned()));
        for m in v
            .get("memory_files")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = text_of(m, &["path"]);
            out.extend(doc(rel, name, "semantic", text_of(m, &["content"]).to_owned()));
        }
        true
    });
    out
}

/// What the assistants of an OpenBot archive are told and remember.
fn of_openbot(full: &Path, rel: &str) -> Vec<Doc> {
    let Ok(all) = json::whole(full) else {
        return Vec::new();
    };
    let listed = |key: &str| all.get(key).and_then(Value::as_array).into_iter().flatten();
    let mut out = Vec::new();
    for a in listed("agents").chain(listed("channels")) {
        let mut text = format!("# {}\n\n", text_of(a, &["name"]));
        for k in ["title", "description", "instructions"] {
            let t = text_of(a, &[k]);
            if !t.is_empty() {
                text.push_str(&format!("{t}\n\n"));
            }
        }
        let head = text.len();
        for m in ["memories", "archivedMemories"]
            .iter()
            .flat_map(|k| a.get(*k).and_then(Value::as_array).into_iter().flatten())
        {
            let t = m.as_str().unwrap_or_else(|| text_of(m, &["text"]));
            text.push_str(&format!("- {t}\n"));
        }
        if text.len() > head || !text_of(a, &["instructions"]).is_empty() {
            out.extend(doc(rel, text_of(a, &["name"]), "semantic", text));
        }
    }
    out
}

/// The documents a file holds besides conversations; empty for a file that has none.
pub fn remembered(platform: Platform, full: &Path, rel: &str) -> Vec<Doc> {
    let database = matches!(ending(rel), "db" | "sqlite" | "sqlite3");
    match platform {
        Platform::Zeroclaw | Platform::Nullclaw | Platform::OpenWebui if database => of_memories(full, rel),
        // `memory.json` and `memories.json`. cspell:ignore memor
        Platform::Claude if ending(rel) == "json" && (rel.contains("projects") || rel.contains("memor")) => {
            of_claude(full, rel)
        }
        Platform::Openbot if name_of(rel) == "openbot-transfer.json" => of_openbot(full, rel),
        _ => Vec::new(),
    }
}

/// What it ran by itself, in a file that holds other things too.
pub fn kept(platform: Platform, full: &Path, rel: &str) -> Option<Store> {
    let kind = match platform {
        Platform::Openbot if name_of(rel) == "openbot-transfer.json" => stores::Kind::OpenbotRoutines,
        Platform::Anythingllm if ending(rel) == "db" => stores::Kind::AnythingllmJobs,
        _ => return None,
    };
    stores::read(kind, full).ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::super::scan::{PLATFORMS, Scan, scan};
    use super::super::stores::When;
    use super::*;

    /// A folder with these files; a name that ends in `.db` or `.sqlite3` is given its SQL.
    fn folder(files: &[(&str, &str)]) -> (std::path::PathBuf, Vec<String>) {
        let dir = std::env::temp_dir().join(format!("bragnan-others-{}", uuid::Uuid::now_v7()));
        for (rel, text) in files {
            let full = dir.join(rel);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            if matches!(ending(rel), "db" | "sqlite3") {
                rusqlite::Connection::open(&full)
                    .unwrap()
                    .execute_batch(text)
                    .unwrap();
            } else {
                std::fs::write(&full, text).unwrap();
            }
        }
        (dir, files.iter().map(|(rel, _)| (*rel).to_owned()).collect())
    }

    fn read(files: &[(&str, &str)]) -> Scan {
        let (dir, names) = folder(files);
        let found = scan(&dir, &names, false).expect("recognised");
        std::fs::remove_dir_all(dir).unwrap();
        found
    }

    /// Each assistant's own shape, with one question and one answer.
    const SAMPLES: [(Platform, &[(&str, &str)]); 20] = [
        (Platform::Claude, &[("data/conversations.json", r#"[{"uuid":"c1","name":"Tea","created_at":"2026-05-01T10:00:00Z",
            "chat_messages":[{"uuid":"a","sender":"human","text":"Hi","content":[{"type":"text","text":"Hi"}],"created_at":"2026-05-01T10:00:00Z"},
            {"uuid":"b","sender":"assistant","text":"Hello","content":[{"type":"text","text":"Hello"}],"created_at":"2026-05-01T10:00:05Z","parent_message_uuid":"a"}]}]"#)]),
        (Platform::Deepseek, &[("conversations.json", r#"[{"id":"d1","title":"Tea","inserted_at":"2026-05-01T10:00:00Z","mapping":{
            "root":{"id":"root","parent":null,"children":["1"],"message":null},
            "1":{"id":"1","parent":"root","children":["2"],"message":{"inserted_at":"2026-05-01T10:00:00Z","fragments":[{"type":"REQUEST","content":"Hi"}]}},
            "2":{"id":"2","parent":"1","children":[],"message":{"inserted_at":"2026-05-01T10:00:09Z","fragments":[{"type":"RESPONSE","content":"Hello"}]}}}}]"#)]),
        (Platform::Grok, &[("ttl/30d/prod-grok-backend.json", r#"{"conversations":[{"conversation":{"id":"g1","title":"Tea","create_time":"2026-05-01T10:00:00Z"},
            "responses":[{"response":{"_id":"1","sender":"human","message":"Hi","create_time":{"$date":{"$numberLong":"1777629600000"}}}},
            {"response":{"_id":"2","sender":"ASSISTANT","message":"Hello","create_time":{"$date":{"$numberLong":"1777629601000"}}}}]}],"projects":[]}"#)]),
        (Platform::Mistral, &[("chat-1.json", r#"[{"id":"1","chatId":"1","role":"user","content":"Hi","contentChunks":null,"createdAt":"2026-05-01T10:00:00Z"},
            {"id":"2","chatId":"1","role":"assistant","content":"Hello","contentChunks":[{"type":"text","text":"Hello"}],"createdAt":"2026-05-01T10:00:04Z"}]"#)]),
        (Platform::Perplexity, &[("conversations-20260501_100000-ab12.json", r#"{"conversations":[{"context_uuid":"p1","context_title":"Hi","created_at":"2026-05-01T10:00:00Z",
            "entries":[{"entry_uuid":"e","query":"Hi","answer":"Hello","created_at":"2026-05-01T10:00:00Z"}]}]}"#)]),
        (Platform::Gemini, &[("Takeout/My Activity/Gemini Apps/MyActivity.json", r#"[{"header":"Gemini Apps","title":"Prompted Hi","time":"2026-05-01T10:00:00Z",
            "products":["Gemini Apps"],"safeHtmlItem":[{"html":"<p>Hello</p>"}]}]"#)]),
        (Platform::OpenWebui, &[("webui.db", "CREATE TABLE chat(id TEXT, user_id TEXT, title TEXT, chat TEXT, created_at INTEGER);
            CREATE TABLE memory(id TEXT, content TEXT);
            INSERT INTO memory VALUES ('m', 'Likes green tea');
            INSERT INTO chat VALUES ('w1', 'u', 'Tea', '{\"history\":{\"currentId\":\"2\",\"messages\":{
              \"1\":{\"id\":\"1\",\"parentId\":null,\"role\":\"user\",\"content\":\"Hi\",\"timestamp\":1777629600},
              \"2\":{\"id\":\"2\",\"parentId\":\"1\",\"role\":\"assistant\",\"content\":\"Hello\",\"timestamp\":1777629605}}}}', 1777629600);")]),
        (Platform::Librechat, &[("tea.json", r#"{"conversationId":"l1","title":"Tea","options":{},"messages":[
            {"messageId":"1","parentMessageId":"0","text":"Hi","isCreatedByUser":true,"createdAt":"2026-05-01T10:00:00Z"},
            {"messageId":"2","parentMessageId":"1","text":"Hello","isCreatedByUser":false,"sender":"GPT","createdAt":"2026-05-01T10:00:05Z"}]}"#)]),
        (Platform::Lobehub, &[("lobe.json", r#"{"data":{"topics":[{"id":"t","title":"Tea"}],"messages":[
            {"id":"2","topicId":"t","role":"assistant","content":"Hello","createdAt":"2026-05-01T10:00:05Z"},
            {"id":"1","topicId":"t","role":"user","content":"Hi","createdAt":"2026-05-01T10:00:00Z"}]},"mode":"postgres","schemaHash":"x"}"#)]),
        (Platform::Khoj, &[("khoj.json", r#"[{"title":"Tea","created_at":"2026-05-01 10:00:00","conversation_log":{"chat":[
            {"by":"you","message":"Hi","created":"2026-05-01 10:00:00"},{"by":"khoj","message":"Hello","created":"2026-05-01 10:00:05"}]}}]"#)]),
        (Platform::Chatbox, &[("chatbox.json", r#"{"chat-sessions-list":[{"id":"s"}],"session:s":{"id":"s","name":"Tea","messages":[
            {"id":"0","role":"system","contentParts":[{"type":"text","text":"Be kind"}]},
            {"id":"1","role":"user","contentParts":[{"type":"text","text":"Hi"}],"timestamp":1777629600000},
            {"id":"2","role":"assistant","contentParts":[{"type":"text","text":"Hello"}],"timestamp":1777629605000}]}}"#)]),
        (Platform::Anythingllm, &[("anythingllm.db", "CREATE TABLE workspaces(id INTEGER, name TEXT);
            CREATE TABLE workspace_chats(id INTEGER, workspaceId INTEGER, thread_id INTEGER, user_id INTEGER, prompt TEXT, response TEXT, createdAt INTEGER);
            CREATE TABLE scheduled_jobs(id INTEGER, name TEXT, prompt TEXT, schedule TEXT, enabled INTEGER);
            INSERT INTO workspaces VALUES (1, 'Tea');
            INSERT INTO scheduled_jobs VALUES (1, 'Brief', 'Say what is new', '0 7 * * *', 1);
            INSERT INTO workspace_chats VALUES (1, 1, NULL, NULL, 'Hi', '{\"text\":\"Hello\",\"type\":\"chat\"}', 1777629600000);")]),
        (Platform::Goose, &[("sessions/sessions.db", "CREATE TABLE sessions(id TEXT, name TEXT, created_at TEXT);
            CREATE TABLE messages(id INTEGER, session_id TEXT, role TEXT, content_json TEXT, created_timestamp INTEGER);
            INSERT INTO sessions VALUES ('g', 'Tea', '2026-05-01 10:00:00');
            INSERT INTO messages VALUES (1, 'g', 'user', '[{\"type\":\"text\",\"text\":\"Hi\"}]', 1777629600);
            INSERT INTO messages VALUES (2, 'g', 'assistant', '[{\"type\":\"text\",\"text\":\"Hello\"}]', 1777629605);")]),
        (Platform::Jan, &[("threads/j/thread.json", r#"{"id":"j","title":"Tea","created":1777629600}"#),
            ("threads/j/messages.jsonl", "{\"id\":\"1\",\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":{\"value\":\"Hi\"}}],\"created_at\":1777629600}\n{\"id\":\"2\",\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":{\"value\":\"Hello\"}}],\"created_at\":1777629605}\n")]),
        (Platform::Nanobot, &[(".nanobot/sessions/w/sessions.sqlite3", "CREATE TABLE sessions(key TEXT, created_at TEXT, metadata TEXT, title TEXT);
            CREATE TABLE messages(session_key TEXT, position INTEGER, record TEXT);
            INSERT INTO sessions VALUES ('telegram:1', '2026-05-01T10:00:00', '{}', 'Tea');
            INSERT INTO messages VALUES ('telegram:1', 0, '{\"role\":\"user\",\"content\":\"Hi\",\"timestamp\":\"2026-05-01T10:00:00\"}');
            INSERT INTO messages VALUES ('telegram:1', 1, '{\"role\":\"assistant\",\"content\":\"Hello\",\"timestamp\":\"2026-05-01T10:00:05\"}');"),
            (".nanobot/workspace/memory/MEMORY.md", "Likes green tea"),
            (".nanobot/cron/jobs.json", r#"{"jobs":[{"id":"1","name":"Brief","enabled":true,"schedule":{"kind":"cron","expr":"0 7 * * *"},"payload":{"message":"Say what is new"}}]}"#)]),
        (Platform::Zeroclaw, &[(".zeroclaw/workspace/sessions/sessions.db", "CREATE TABLE sessions(id INTEGER, session_key TEXT, role TEXT, content TEXT, created_at TEXT);
            CREATE TABLE session_metadata(session_key TEXT, name TEXT);
            INSERT INTO session_metadata VALUES ('cli', 'Tea');
            INSERT INTO sessions VALUES (1, 'cli', 'user', 'Hi', '2026-05-01T10:00:00+00:00'), (2, 'cli', 'assistant', 'Hello', '2026-05-01T10:00:05+00:00');"),
            (".zeroclaw/workspace/memory/brain.db", "CREATE TABLE memories(id TEXT, key TEXT, content TEXT, category TEXT);
            INSERT INTO memories VALUES ('1', 'drink', 'Likes green tea', 'core'), ('2', 'x', 'Hi', 'conversation');"),
            (".zeroclaw/workspace/cron/jobs.db", "CREATE TABLE cron_jobs(id TEXT, expression TEXT, command TEXT, job_type TEXT, prompt TEXT, name TEXT, enabled INTEGER);
            INSERT INTO cron_jobs VALUES ('1', '0 7 * * *', '', 'agent', 'Say what is new', 'Brief', 1), ('2', '* * * * *', 'uptime', 'shell', NULL, 'Up', 1);")]),
        (Platform::Nullclaw, &[(".nullclaw/memory.db", "CREATE TABLE messages(id INTEGER, session_id TEXT, role TEXT, content TEXT, created_at TEXT);
            CREATE TABLE memories(id TEXT, key TEXT, content TEXT, category TEXT);
            INSERT INTO memories VALUES ('1', 'drink', 'Likes green tea', 'core');
            INSERT INTO messages VALUES (1, 's', 'user', 'Hi', '2026-05-01 10:00:00'), (2, 's', 'assistant', 'Hello', '2026-05-01 10:00:05');")]),
        (Platform::Picoclaw, &[(".picoclaw/workspace/sessions/a.jsonl", "{\"role\":\"user\",\"content\":\"Hi\",\"created_at\":\"2026-05-01T10:00:00Z\"}\n{\"role\":\"assistant\",\"content\":\"Hello\"}\n"),
            (".picoclaw/workspace/sessions/a.meta.json", r#"{"key":"telegram:1","summary":"","skip":1,"count":2}"#)]),
        (Platform::Nanoclaw, &[("data/v2-sessions/g/s/inbound.db", "CREATE TABLE messages_in(id TEXT, seq INTEGER, kind TEXT, timestamp TEXT, content TEXT, channel_type TEXT);
            INSERT INTO messages_in VALUES ('a', 2, 'chat', '2026-05-01 10:00:00', '{\"text\":\"Hi\"}', 'whatsapp');"),
            ("data/v2-sessions/g/s/outbound.db", "CREATE TABLE messages_out(id TEXT, seq INTEGER, kind TEXT, timestamp TEXT, content TEXT);
            INSERT INTO messages_out VALUES ('b', 3, 'chat', '2026-05-01 10:00:05', '{\"text\":\"Hello\"}');")]),
        (Platform::Openbot, &[("openbot-transfer.json", r#"{"format":"openbot-instance-transfer","version":1,"agents":[{"key":"a","name":"Tea",
            "memories":[{"text":"Likes green tea"}],"routines":[{"name":"Brief","instruction":"Say what is new","active":true,"timezone":"Europe/Paris",
            "schedule":{"kind":"daily","time":"07:00"}}],"history":"agents/a/history/index.json"}],"channels":[]}"#),
            ("agents/a/history/index.json", r#"{"threads":[{"title":"Tea","parts":["agents/a/history/1.json"]}],"files":[]}"#),
            ("agents/a/history/1.json", r#"{"messages":[{"author":"user","text":"Hi","createdAt":"2026-05-01T10:00:00Z"},{"author":"agent","text":"Hello","createdAt":"2026-05-01T10:00:05Z"}]}"#)]),
    ];

    #[test]
    fn each_assistant_is_told_by_what_its_files_hold() {
        for (platform, files) in SAMPLES {
            let s = read(files);
            assert_eq!(s.platform, platform);
            let plan = |f: &dyn Fn(&super::super::scan::ConvPlan) -> usize| {
                s.conversations.iter().map(|c| f(&c.plan)).sum::<usize>()
            };
            assert_eq!(
                (plan(&|p| p.conversations), plan(&|p| p.messages)),
                (1, 2),
                "{platform:?}: {:?} {:?}",
                s.conversations,
                s.not_imported
            );
            assert!(
                s.not_imported.iter().all(|n| n.reason != "unreadable"),
                "{platform:?}"
            );
        }
        assert_eq!(
            SAMPLES.len() + 4,
            PLATFORMS.len(),
            "every other assistant has its sample"
        );
    }

    #[test]
    fn what_was_said_is_kept_as_it_was() {
        for (platform, files) in SAMPLES {
            let (dir, names) = folder(files);
            let known = look(&dir, &names).unwrap();
            let mut said = Vec::new();
            for (rel, format) in &known.formats {
                super::super::conv::read(*format, &dir.join(rel), &mut |c| {
                    assert!(c.key.contains(':'), "{platform:?}");
                    said.extend(c.messages.iter().map(|m| (m.text.clone(), m.at.is_some())));
                    true
                })
                .unwrap();
            }
            std::fs::remove_dir_all(dir).unwrap();
            let texts: Vec<&str> = said.iter().map(|(t, _)| t.as_str()).collect();
            assert_eq!(texts, ["Hi", "Hello"], "{platform:?}");
            assert!(said[0].1, "{platform:?}: when it was said");
        }
    }

    #[test]
    fn memory_and_automations_come_with_the_conversations() {
        for (platform, files) in SAMPLES {
            let s = read(files);
            let whole: String = files.iter().map(|(_, t)| *t).collect();
            if whole.contains("Likes green tea") {
                let docs: String = s.docs.iter().map(|d| d.text.as_str()).collect();
                assert_eq!(docs.matches("Likes green tea").count(), 1, "{platform:?}");
                assert!(!docs.contains("- x: Hi"), "what was said is not a memory");
            }
            if whole.contains("Say what is new") {
                let [a] = &s.kept.automations[..] else {
                    panic!("{platform:?}: {:?}", s.kept)
                };
                assert_eq!(
                    (a.name.as_str(), &a.when),
                    ("Brief", &When::Cron("0 7 * * *".into()))
                );
            }
        }
    }

    #[test]
    fn a_file_of_anything_else_is_not_an_assistant() {
        for (name, text) in [
            ("a.json", r#"{"name":"x","version":1}"#),
            ("a.json", r#"[{"title":"x"}]"#),
            ("a.json", "[1,2"),
            ("a.jsonl", "not json"),
            ("a.db", "CREATE TABLE notes(id INTEGER)"),
        ] {
            let (dir, names) = folder(&[(name, text)]);
            assert!(scan(&dir, &names, false).is_none(), "{name} {text}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
