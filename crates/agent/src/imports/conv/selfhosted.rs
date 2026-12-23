//! The assistants and chat apps people install: Open WebUI, LibreChat, LobeHub, AnythingLLM, Khoj, Goose, Jan,
//! Chatbox, OpenBot, nanobot, ZeroClaw, NullClaw, PicoClaw and NanoClaw. Read from the shapes their own
//! programs write (ADR-0135); a column or a field an older version does not have is left empty.

use std::collections::{BTreeMap, HashMap};
use std::io::BufRead;
use std::path::Path;

use rusqlite::Connection;
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::blocks::{files, first, list, message, moment, shown, word};
use super::json::{elements, whole};
use super::sqlite;
use super::tree::{Node, way};
use super::{Attachment, Conversation, Kind, Turns, iso, unix};

type Each<'a> = &'a mut dyn FnMut(Conversation) -> bool;

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// A moment of a database: seconds or milliseconds since 1970, or a date, with or without its zone.
fn when(text: Option<String>) -> Option<OffsetDateTime> {
    let t = text?;
    let t = t.trim();
    if let Ok(n) = t.parse::<f64>() {
        // Some count in nanoseconds.
        return unix(if n > 1e16 { n / 1e9 } else { n });
    }
    iso(&json!(t)).or_else(|| {
        let plain = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
        let t = t.replace('T', " ");
        time::PrimitiveDateTime::parse(t.get(..19)?, &plain)
            .ok()
            .map(time::PrimitiveDateTime::assume_utc)
    })
}

/// The rows of a table as text, columns that are not there empty. The names are this program's own.
fn rows(
    conn: &Connection,
    table: &str,
    want: &[&str],
    order: &str,
    each: &mut dyn FnMut(Vec<Option<String>>) -> bool,
) -> Result<bool, String> {
    let have = sqlite::columns(conn, table)?;
    if have.is_empty() {
        return Ok(false);
    }
    let cols = sqlite::select(&have, want);
    let mut q = conn
        .prepare(&format!("SELECT {cols} FROM \"{table}\" ORDER BY {order}"))
        .map_err(err)?;
    let mut found = q.query([]).map_err(err)?;
    while let Some(r) = found.next().map_err(err)? {
        if !each((0..want.len()).map(|i| sqlite::text(r, i)).collect()) {
            break;
        }
    }
    Ok(true)
}

fn parsed(text: Option<&String>) -> Value {
    text.and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null)
}

// ── Open WebUI ──────────────────────────────────────────────────────────────

fn unescaped(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let from = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let to = tag[from..].find('"')?;
    Some(unescaped(&tag[from..from + to]))
}

/// Open WebUI writes what the model thought and the tools it used inside the answer, in `<details>`.
fn webui_answer(turns: &mut Turns, text: &str, at: Option<OffsetDateTime>, model: Option<&str>) {
    let mut rest = text;
    let mut said = String::new();
    while let Some(from) = rest.find("<details type=\"") {
        let Some(open) = rest[from..].find('>').map(|i| from + i + 1) else {
            break;
        };
        let Some(end) = rest[open..].find("</details>").map(|i| open + i) else {
            break;
        };
        let (tag, inside) = (&rest[from..open], &rest[open..end]);
        let body = inside.split_once("</summary>").map_or(inside, |(_, b)| b);
        said.push_str(&rest[..from]);
        match attribute(tag, "type").as_deref() {
            Some("reasoning") => {
                let words: Vec<&str> = body
                    .trim()
                    .lines()
                    .map(|l| {
                        l.strip_prefix("&gt;")
                            .or_else(|| l.strip_prefix('>'))
                            .unwrap_or(l)
                            .trim_start()
                    })
                    .collect();
                turns.thought(&unescaped(&words.join("\n")));
            }
            Some("tool_calls") => {
                let id = attribute(tag, "id").unwrap_or_default();
                let tool = attribute(tag, "name").unwrap_or_else(|| "tool".into());
                turns.call(&id, &tool, &attribute(tag, "arguments").unwrap_or_default());
                let result = attribute(tag, "result").unwrap_or_else(|| unescaped(body.trim()));
                if !result.is_empty() {
                    if id.is_empty() {
                        turns.answered(None, &result);
                    } else {
                        turns.result(&id, None, &result, false);
                    }
                }
            }
            // The person's own words may hold such a tag: it stays as it is.
            _ => said.push_str(&rest[from..end + "</details>".len()]),
        }
        rest = &rest[end + "</details>".len()..];
    }
    said.push_str(rest);
    turns.agent(&said, at, model);
}

fn webui_chat(
    id: &str,
    title: Option<&str>,
    chat: &Value,
    started: Option<OffsetDateTime>,
) -> Option<Conversation> {
    let history = chat.pointer("/history/messages").and_then(Value::as_object);
    let flat = chat.get("messages").and_then(Value::as_array);
    let messages: Vec<&Value> = match history.filter(|h| !h.is_empty()) {
        Some(h) => h.values().collect(),
        None => flat.into_iter().flatten().collect(),
    };
    let nodes: Vec<Node> = messages
        .iter()
        .enumerate()
        .map(|(i, m)| Node {
            id: word(m, "id").map_or_else(|| i.to_string(), str::to_owned),
            parent: word(m, "parentId").map(str::to_owned),
            at: moment(m, &["timestamp"]),
            value: m,
        })
        .collect();
    let (on, others) = way(&nodes, chat.pointer("/history/currentId").and_then(Value::as_str));
    let mut turns = Turns::default();
    turns.aside.undone += others;
    for m in on.iter().map(|n| n.value) {
        let at = moment(m, &["timestamp"]);
        match (word(m, "role"), m.get("content").and_then(Value::as_str)) {
            (Some("assistant"), Some(text)) if !text.trim().is_empty() => {
                for f in files(m) {
                    turns.made(f);
                }
                webui_answer(&mut turns, text, at, word(m, "model"));
            }
            // An answer kept as the parts the model gave.
            (Some("assistant"), _) if m.get("output").is_some_and(Value::is_array) => {
                for o in list(m, "output") {
                    let mut o = o.clone();
                    if let Some(o) = o.as_object_mut() {
                        o.entry("role").or_insert_with(|| json!("assistant"));
                    }
                    message(&mut turns, &o, at);
                }
            }
            _ => message(&mut turns, m, at),
        }
    }
    turns.finish(Conversation {
        key: format!("open_webui:{id}"),
        title: title.map(str::to_owned),
        started,
        ..Conversation::default()
    })
}

/// The list of chats of its export.
pub fn webui_json(path: &Path, each: Each<'_>) -> Result<(), String> {
    elements(path, &["chats"], |n, c| {
        let id = word(&c, "id").map_or_else(|| n.to_string(), str::to_owned);
        let chat = c.get("chat").unwrap_or(&c);
        let title = word(&c, "title").or_else(|| word(chat, "title"));
        webui_chat(&id, title, chat, moment(&c, &["created_at"])).is_none_or(&mut *each)
    })
}

/// `webui.db`. Where several people have an account, each conversation says whose it is.
pub fn webui_db(path: &Path, each: Each<'_>) -> Result<(), String> {
    let conn = sqlite::open(path)?;
    let mut names: HashMap<String, String> = HashMap::new();
    rows(&conn, "user", &["id", "name"], "rowid", &mut |r| {
        if let [Some(id), Some(name)] = &r[..] {
            names.insert(id.clone(), name.clone());
        }
        true
    })?;
    let several = names.len() > 1;
    let want = ["id", "title", "chat", "created_at", "user_id"];
    rows(&conn, "chat", &want, "rowid", &mut |r| {
        let id = r[0].clone().unwrap_or_default();
        let made = webui_chat(&id, r[1].as_deref(), &parsed(r[2].as_ref()), when(r[3].clone()));
        made.is_none_or(|mut c| {
            if several {
                c.channel = r[4].as_ref().and_then(|u| names.get(u)).cloned();
            }
            each(c)
        })
    })?;
    Ok(())
}

// ── LibreChat ───────────────────────────────────────────────────────────────

/// One conversation a file, its messages in a list or in a tree.
pub fn librechat(path: &Path, each: Each<'_>) -> Result<(), String> {
    fn flat<'a>(m: &'a Value, out: &mut Vec<&'a Value>, depth: usize) {
        out.push(m);
        if depth < 5000 {
            for c in list(m, "children") {
                flat(c, out, depth + 1);
            }
        }
    }
    let all = whole(path)?;
    let conversations: Vec<&Value> = all.as_array().map_or_else(|| vec![&all], |a| a.iter().collect());
    for (n, c) in conversations.into_iter().enumerate() {
        let mut messages = Vec::new();
        for m in list(c, "messages").chain(list(c, "messagesTree")) {
            flat(m, &mut messages, 0);
        }
        let nodes: Vec<Node> = messages
            .iter()
            .enumerate()
            .map(|(i, m)| Node {
                id: word(m, "messageId").map_or_else(|| i.to_string(), str::to_owned),
                parent: word(m, "parentMessageId").map(str::to_owned),
                at: moment(m, &["createdAt", "updatedAt"]),
                value: m,
            })
            .collect();
        let (on, others) = way(&nodes, None);
        let mut turns = Turns::default();
        turns.aside.undone += others;
        for node in on {
            let mut m = node.value.clone();
            if let Some(m) = m.as_object_mut() {
                let theirs = m.get("isCreatedByUser").and_then(Value::as_bool).unwrap_or(false)
                    || m.get("sender").and_then(Value::as_str) == Some("User");
                m.insert("role".into(), json!(if theirs { "user" } else { "assistant" }));
            }
            message(&mut turns, &m, node.at);
        }
        let id = word(c, "conversationId").map_or_else(|| n.to_string(), str::to_owned);
        if let Some(c) = turns.finish(Conversation {
            key: format!("librechat:{id}"),
            title: word(c, "title").map(str::to_owned),
            ..Conversation::default()
        }) && !each(c)
        {
            break;
        }
    }
    Ok(())
}

// ── LobeHub ─────────────────────────────────────────────────────────────────

/// Its export holds its tables: a topic is a conversation, what is in none belongs to its assistant.
pub fn lobehub(path: &Path, each: Each<'_>) -> Result<(), String> {
    let all = whole(path)?;
    let data = all.get("data").unwrap_or(&all);
    let titles: HashMap<&str, &Value> = list(data, "topics")
        .filter_map(|t| Some((word(t, "id")?, t)))
        .collect();
    let plugins: HashMap<&str, &Value> = list(data, "messagePlugins")
        .filter_map(|p| Some((word(p, "id")?, p)))
        .collect();
    let mut talks: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for m in list(data, "messages") {
        let of = first(m, &["topicId"])
            .map(|t| format!("topic:{t}"))
            .or_else(|| first(m, &["sessionId", "agentId"]).map(|s| format!("session:{s}")))
            .unwrap_or_else(|| "inbox".into());
        talks.entry(of).or_default().push(m);
    }
    for (key, mut messages) in talks {
        messages.sort_by_key(|m| moment(m, &["createdAt"]));
        let nodes: Vec<Node> = messages
            .iter()
            .enumerate()
            .map(|(i, m)| Node {
                id: word(m, "id").map_or_else(|| i.to_string(), str::to_owned),
                parent: None,
                at: moment(m, &["createdAt"]),
                value: m,
            })
            .collect();
        let mut turns = Turns::default();
        for n in &nodes {
            let plugin = plugins.get(n.id.as_str());
            if word(n.value, "role") == Some("tool") {
                let id = plugin.and_then(|p| word(p, "toolCallId")).unwrap_or_default();
                let tool = plugin.and_then(|p| word(p, "apiName"));
                let said = shown(n.value.get("content").unwrap_or(&Value::Null));
                if id.is_empty() {
                    turns.answered(tool, &said);
                } else {
                    turns.result(id, tool, &said, false);
                }
            } else {
                message(&mut turns, n.value, n.at);
            }
        }
        let topic = key.strip_prefix("topic:").and_then(|t| titles.get(t));
        if let Some(c) = turns.finish(Conversation {
            key: format!("lobehub:{key}"),
            title: topic.and_then(|t| word(t, "title")).map(str::to_owned),
            started: topic.and_then(|t| moment(t, &["createdAt"])),
            ..Conversation::default()
        }) && !each(c)
        {
            break;
        }
    }
    Ok(())
}

// ── Khoj ────────────────────────────────────────────────────────────────────

pub fn khoj(path: &Path, each: Each<'_>) -> Result<(), String> {
    elements(path, &["conversations"], |n, c| {
        let log = c.get("conversation_log").unwrap_or(&c);
        let mut turns = Turns::default();
        for m in list(log, "chat").chain(list(log, "messages")) {
            let at = moment(m, &["created"])
                .or_else(|| when(first(m, &["created", "created_at"]).map(str::to_owned)));
            for t in list(m, "trainOfThought") {
                turns.thought(word(t, "data").or_else(|| t.as_str()).unwrap_or_default());
            }
            message(&mut turns, m, at);
        }
        let id = word(&c, "id").map_or_else(|| n.to_string(), str::to_owned);
        turns
            .finish(Conversation {
                key: format!("khoj:{id}"),
                title: first(&c, &["title", "slug"]).map(str::to_owned),
                started: when(first(&c, &["created_at"]).map(str::to_owned)),
                ..Conversation::default()
            })
            .is_none_or(&mut *each)
    })
}

// ── Chatbox ─────────────────────────────────────────────────────────────────

fn chatbox_messages<'a>(messages: impl Iterator<Item = &'a Value>, turns: &mut Turns) {
    for m in messages {
        if m.get("isSummary").and_then(Value::as_bool).unwrap_or(false) {
            turns.aside.internal += 1;
            continue;
        }
        message(turns, m, moment(m, &["timestamp"]));
    }
}

/// One session, with the threads it had before the one shown: each is a conversation.
fn chatbox_session(s: &Value, each: &mut dyn FnMut(Conversation) -> bool) -> bool {
    let id = word(s, "id").unwrap_or("session");
    let name = word(s, "name").map(str::to_owned);
    let others: usize = s
        .get("messageForksHash")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|f| f.values())
        .flat_map(|f| list(f, "lists"))
        .map(|l| list(l, "messages").count())
        .sum();
    let mut turns = Turns::default();
    turns.aside.undone += others;
    chatbox_messages(list(s, "messages"), &mut turns);
    let now = turns.finish(Conversation {
        key: format!("chatbox:{id}"),
        title: word(s, "threadName").map(str::to_owned).or_else(|| name.clone()),
        ..Conversation::default()
    });
    if now.is_some_and(|c| !each(c)) {
        return false;
    }
    for t in list(s, "threads") {
        let mut turns = Turns::default();
        chatbox_messages(list(t, "messages"), &mut turns);
        let c = turns.finish(Conversation {
            key: format!("chatbox:{id}:{}", word(t, "id").unwrap_or_default()),
            title: word(t, "name").map(str::to_owned).or_else(|| name.clone()),
            started: moment(t, &["createdAt"]),
            ..Conversation::default()
        });
        if c.is_some_and(|c| !each(c)) {
            return false;
        }
    }
    true
}

/// Its older exports: one file with a session under each `session:<id>`, or one file a session.
pub fn chatbox_json(path: &Path, each: Each<'_>) -> Result<(), String> {
    let all = whole(path)?;
    if all.get("messages").is_some() {
        chatbox_session(&all, each);
        return Ok(());
    }
    let sessions = all
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| k.starts_with("session:"))
        .map(|(_, v)| v)
        .chain(list(&all, "chat-sessions"));
    for s in sessions {
        if !chatbox_session(s, each) {
            break;
        }
    }
    Ok(())
}

/// Lines of JSON; one that cannot be read is skipped, as the program itself does.
fn lines(path: &Path) -> Result<Vec<Value>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for l in std::io::BufReader::new(f).lines() {
        let l = l.map_err(|e| e.to_string())?;
        if let Ok(v) = serde_json::from_str(&l) {
            out.push(v);
        }
    }
    Ok(out)
}

/// A line of its present export is a session, one of its threads, or a message that says what it follows.
pub fn chatbox_lines(path: &Path, each: Each<'_>) -> Result<(), String> {
    let all = lines(path)?;
    let of = |kind: &str| -> Vec<&Value> {
        all.iter()
            .filter(|v| word(v, "type") == Some(kind))
            .map(|v| v.get(kind).unwrap_or(v))
            .collect()
    };
    let session = of("session").first().copied().unwrap_or(&Value::Null);
    let id = first(session, &["id", "sessionId"]).unwrap_or_default();
    let shown_thread = word(session, "activeThreadId");
    let messages = of("message");
    for t in of("thread") {
        let thread = word(t, "threadId").unwrap_or_default();
        let nodes: Vec<Node> = messages
            .iter()
            .filter(|m| word(m, "threadId") == Some(thread))
            .enumerate()
            .map(|(i, m)| {
                let body = m.get("message").or_else(|| m.get("data")).unwrap_or(m);
                Node {
                    id: first(m, &["messageId", "id"]).map_or_else(|| i.to_string(), str::to_owned),
                    parent: word(m, "parentMessageId").map(str::to_owned),
                    at: moment(body, &["timestamp"]),
                    value: body,
                }
            })
            .collect();
        let (on, others) = way(&nodes, None);
        let mut turns = Turns::default();
        turns.aside.undone += others;
        chatbox_messages(on.iter().map(|n| n.value), &mut turns);
        let now = shown_thread == Some(thread);
        let c = turns.finish(Conversation {
            key: if now {
                format!("chatbox:{id}")
            } else {
                format!("chatbox:{id}:{thread}")
            },
            title: word(t, "name")
                .or_else(|| word(session, "name"))
                .map(str::to_owned),
            started: moment(t, &["createdAt"]),
            ..Conversation::default()
        });
        if c.is_some_and(|c| !each(c)) {
            break;
        }
    }
    Ok(())
}

// ── Goose, Jan, AnythingLLM ─────────────────────────────────────────────────

pub fn goose(path: &Path, each: Each<'_>) -> Result<(), String> {
    let conn = sqlite::open(path)?;
    let mut sessions = Vec::new();
    let want = [
        "id",
        "name",
        "description",
        "created_at",
        "session_type",
        "parent_session_id",
        "schedule_id",
    ];
    rows(&conn, "sessions", &want, "rowid", &mut |r| {
        sessions.push(r);
        true
    })?;
    let mut said = messages_by(
        &conn,
        "messages",
        "session_id",
        &["role", "content_json", "created_timestamp"],
    )?;
    for s in sessions {
        let id = s[0].clone().unwrap_or_default();
        let mut turns = Turns::default();
        for m in said.remove(&id).unwrap_or_default() {
            let content = parsed(m[1].as_ref());
            message(
                &mut turns,
                &json!({"role": m[0], "content": content}),
                when(m[2].clone()),
            );
        }
        let full = |i: usize| s[i].clone().filter(|t: &String| !t.trim().is_empty());
        let kind = if full(6).is_some() || s[4].as_deref() == Some("scheduled") {
            Kind::Automation
        } else if full(5).is_some() || s[4].as_deref() == Some("sub_agent") {
            Kind::Helper
        } else {
            Kind::Chat
        };
        if let Some(c) = turns.finish(Conversation {
            key: format!("goose:{id}"),
            title: full(1).or_else(|| full(2)),
            started: when(s[3].clone()),
            kind,
            parent: full(5).map(|p| format!("goose:{p}")),
            ..Conversation::default()
        }) && !each(c)
        {
            break;
        }
    }
    Ok(())
}

type Said = HashMap<String, Vec<Vec<Option<String>>>>;

/// The messages of a table, by what they belong to, in the order they were written.
fn messages_by(conn: &Connection, table: &str, of: &str, want: &[&str]) -> Result<Said, String> {
    let mut out = Said::new();
    let all: Vec<&str> = want.iter().copied().chain([of]).collect();
    rows(conn, table, &all, "rowid", &mut |mut r| {
        if let Some(Some(k)) = r.pop() {
            out.entry(k).or_default().push(r);
        }
        true
    })?;
    Ok(out)
}

/// `threads/<id>/messages.jsonl`, its title in `thread.json` beside.
pub fn jan_lines(path: &Path, each: Each<'_>) -> Result<(), String> {
    let about = whole(&path.with_file_name("thread.json")).unwrap_or(Value::Null);
    let folder = path
        .parent()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let id = word(&about, "id").unwrap_or(&folder).to_owned();
    if let Some(c) = jan(&id, &about, &lines(path)?) {
        each(c);
    }
    Ok(())
}

fn jan(id: &str, about: &Value, messages: &[Value]) -> Option<Conversation> {
    let mut turns = Turns::default();
    for m in messages {
        message(&mut turns, m, moment(m, &["created_at"]));
    }
    turns.finish(Conversation {
        key: format!("jan:{id}"),
        title: word(about, "title").map(str::to_owned),
        started: moment(about, &["created"]),
        ..Conversation::default()
    })
}

pub fn jan_db(path: &Path, each: Each<'_>) -> Result<(), String> {
    let conn = sqlite::open(path)?;
    let mut said = messages_by(&conn, "messages", "thread_id", &["data"])?;
    rows(&conn, "threads", &["id", "data"], "rowid", &mut |r| {
        let id = r[0].clone().unwrap_or_default();
        let mut messages: Vec<Value> = said
            .remove(&id)
            .unwrap_or_default()
            .iter()
            .map(|m| parsed(m[0].as_ref()))
            .collect();
        messages.sort_by_key(|m| moment(m, &["created_at"]));
        jan(&id, &parsed(r[1].as_ref()), &messages).is_none_or(&mut *each)
    })?;
    Ok(())
}

/// A row is a question and its answer. Those of no thread are the workspace's own conversation.
pub fn anythingllm(path: &Path, each: Each<'_>) -> Result<(), String> {
    let conn = sqlite::open(path)?;
    let names = |table: &str| -> Result<HashMap<String, String>, String> {
        let mut out = HashMap::new();
        rows(&conn, table, &["id", "name"], "id", &mut |r| {
            if let [Some(id), Some(name)] = &r[..] {
                out.insert(id.clone(), name.clone());
            }
            true
        })?;
        Ok(out)
    };
    let (workspaces, threads) = (names("workspaces")?, names("workspace_threads")?);
    let mut talks: Vec<(String, Option<String>, Turns)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let want = [
        "workspaceId",
        "thread_id",
        "user_id",
        "prompt",
        "response",
        "createdAt",
        "api_session_id",
    ];
    rows(&conn, "workspace_chats", &want, "id", &mut |r| {
        let part = |i: usize| r[i].clone().unwrap_or_default();
        let key = format!("{}:{}:{}:{}", part(0), part(1), part(2), part(6));
        let i = *at.entry(key.clone()).or_insert_with(|| {
            let title = r[1]
                .as_ref()
                .and_then(|t| threads.get(t))
                .or_else(|| workspaces.get(&part(0)))
                .cloned();
            talks.push((key, title, Turns::default()));
            talks.len() - 1
        });
        let turns = &mut talks[i].2;
        let when = when(r[5].clone());
        let answer = parsed(r[4].as_ref());
        turns.user(&part(3), when, files(&answer));
        let words = word(&answer, "text").map_or_else(
            || if answer.is_null() { part(4) } else { String::new() },
            str::to_owned,
        );
        message(
            turns,
            &json!({"role": "assistant", "content": words, "model": answer.pointer("/metrics/model")}),
            when,
        );
        true
    })?;
    for (key, title, turns) in talks {
        if let Some(c) = turns.finish(Conversation {
            key: format!("anythingllm:{key}"),
            title,
            ..Conversation::default()
        }) && !each(c)
        {
            break;
        }
    }
    Ok(())
}

// ── The small claws ─────────────────────────────────────────────────────────

/// nanobot's `sessions.sqlite3`: every message it ever had is in `history_entries`; `messages` is what its
/// model still sees.
pub fn nanobot(path: &Path, each: Each<'_>) -> Result<(), String> {
    let conn = sqlite::open(path)?;
    let mut whole_history = Said::new();
    let want = ["session_key", "turn_ordinal", "position", "kind", "record"];
    rows(
        &conn,
        "history_entries",
        &want,
        "session_key, turn_ordinal, position",
        &mut |r| {
            let key = r[0].clone().unwrap_or_default();
            whole_history.entry(key).or_default().push(r);
            true
        },
    )?;
    let mut seen = messages_by(&conn, "messages", "session_key", &["record"])?;
    rows(
        &conn,
        "sessions",
        &["key", "created_at", "metadata", "title"],
        "rowid",
        &mut |r| {
            let key = r[0].clone().unwrap_or_default();
            let about = parsed(r[2].as_ref());
            let records: Vec<Value> = match whole_history.remove(&key) {
                Some(h) => h.iter().map(|e| parsed(e[4].as_ref())).collect(),
                None => seen
                    .remove(&key)
                    .unwrap_or_default()
                    .iter()
                    .map(|m| parsed(m[0].as_ref()))
                    .collect(),
            };
            let mut turns = Turns::default();
            for record in &records {
                // An entry wraps the message it is about.
                let m = ["message", "content"]
                    .iter()
                    .find_map(|k| record.get(*k).filter(|m| m.get("role").is_some()))
                    .unwrap_or(record);
                if m.get("role").is_none() {
                    turns.aside.internal += 1;
                    continue;
                }
                let at = when(first(m, &["timestamp", "created_at"]).map(str::to_owned))
                    .or_else(|| moment(m, &["timestamp", "created_at"]));
                message(&mut turns, m, at);
            }
            let parent = word(&about, "parent_session_key").map(|p| format!("nanobot:{p}"));
            turns
                .finish(Conversation {
                    title: r[3].clone().or_else(|| word(&about, "title").map(str::to_owned)),
                    started: when(r[1].clone()),
                    kind: if parent.is_some() {
                        Kind::Helper
                    } else if key.starts_with("cron") {
                        Kind::Automation
                    } else {
                        Kind::Chat
                    },
                    parent,
                    channel: key.split_once(':').map(|(c, _)| c.to_owned()),
                    key: format!("nanobot:{key}"),
                    ..Conversation::default()
                })
                .is_none_or(&mut *each)
        },
    )?;
    Ok(())
}

/// ZeroClaw's `sessions.db` (a row of `sessions` is a message) and NullClaw's (they are in `messages`).
pub fn rows_of_messages(
    path: &Path,
    name: &str,
    table: &str,
    of: &str,
    titles: Option<(&str, &str)>,
    each: Each<'_>,
) -> Result<(), String> {
    let conn = sqlite::open(path)?;
    let mut called: HashMap<String, String> = HashMap::new();
    if let Some((table, key)) = titles {
        rows(&conn, table, &[key, "name"], "rowid", &mut |r| {
            if let [Some(k), Some(n)] = &r[..] {
                called.insert(k.clone(), n.clone());
            }
            true
        })?;
    }
    let mut order: Vec<String> = Vec::new();
    let mut talks: HashMap<String, Turns> = HashMap::new();
    rows(
        &conn,
        table,
        &[of, "role", "content", "created_at"],
        "id",
        &mut |r| {
            let key = r[0].clone().unwrap_or_default();
            let turns = talks.entry(key.clone()).or_insert_with(|| {
                order.push(key);
                Turns::default()
            });
            message(turns, &json!({"role": r[1], "content": r[2]}), when(r[3].clone()));
            true
        },
    )?;
    for key in order {
        let Some(turns) = talks.remove(&key) else { continue };
        if let Some(c) = turns.finish(Conversation {
            title: called.remove(&key),
            channel: key.split_once([':', '_']).map(|(c, _)| c.to_owned()),
            key: format!("{name}:{key}"),
            ..Conversation::default()
        }) && !each(c)
        {
            break;
        }
    }
    Ok(())
}

/// PicoClaw's `<session>.jsonl`: the lines its model no longer sees are history all the same.
pub fn picoclaw(path: &Path, each: Each<'_>) -> Result<(), String> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let about = whole(&path.with_file_name(format!("{stem}.meta.json"))).unwrap_or(Value::Null);
    let key = word(&about, "key").unwrap_or(&stem).to_owned();
    let mut turns = Turns::default();
    for m in lines(path)? {
        message(&mut turns, &m, moment(&m, &["created_at"]));
    }
    if let Some(c) = turns.finish(Conversation {
        started: moment(&about, &["created_at"]),
        channel: key.split_once(':').map(|(c, _)| c.to_owned()),
        key: format!("picoclaw:{key}"),
        ..Conversation::default()
    }) {
        each(c);
    }
    Ok(())
}

/// NanoClaw keeps what came in and what went out in two files side by side, numbered together.
pub fn nanoclaw(path: &Path, each: Each<'_>) -> Result<(), String> {
    let folder = path
        .parent()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut all: Vec<(f64, bool, Vec<Option<String>>)> = Vec::new();
    let want = ["seq", "kind", "timestamp", "content", "channel_type", "id"];
    for (file, table, theirs) in [
        ("inbound.db", "messages_in", true),
        ("outbound.db", "messages_out", false),
    ] {
        let at = path.with_file_name(file);
        if !at.exists() {
            continue;
        }
        rows(&sqlite::open(&at)?, table, &want, "seq", &mut |r| {
            let seq = r[0].as_ref().and_then(|s| s.parse().ok()).unwrap_or(f64::MAX);
            all.push((seq, theirs, r));
            true
        })?;
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut turns = Turns::default();
    let mut channel = None;
    let mut person = false;
    for (_, theirs, r) in &all {
        let content = parsed(r[3].as_ref());
        let text = first(&content, &["text", "markdown", "prompt", "message"])
            .map(str::to_owned)
            .or_else(|| content.as_str().map(str::to_owned))
            .unwrap_or_default();
        let kind = r[1].as_deref().unwrap_or("chat");
        channel = channel.or_else(|| r[4].clone());
        if kind == "system" || (text.trim().is_empty() && files(&content).is_empty()) {
            turns.aside.internal += 1;
            continue;
        }
        let at = when(r[2].clone());
        // Their bytes are in the folder of the message.
        let side = if *theirs { "inbox" } else { "outbox" };
        let attached: Vec<Attachment> = files(&content)
            .into_iter()
            .map(|f| Attachment {
                path: Some(format!("{side}/{}/{}", r[5].clone().unwrap_or_default(), f.name)),
                ..f
            })
            .collect();
        if *theirs {
            person |= kind.starts_with("chat");
            turns.user(&text, at, attached);
        } else {
            for f in attached {
                turns.made(f);
            }
            turns.agent(&text, at, None);
        }
    }
    if let Some(c) = turns.finish(Conversation {
        key: format!("nanoclaw:{folder}"),
        channel,
        kind: if person { Kind::Chat } else { Kind::Automation },
        ..Conversation::default()
    }) {
        each(c);
    }
    Ok(())
}

// ── OpenBot ─────────────────────────────────────────────────────────────────

/// The parts a thread was cut in, put back together: their paths are from the root of the archive.
fn openbot_parts(root: &Path, parts: impl Iterator<Item = String>) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for p in parts {
        // A path of the file itself: it never leaves the archive.
        if p.split('/').any(|s| s == ".." || s.is_empty()) {
            return Err("a path leaves the archive".into());
        }
        elements(&root.join(p), &["messages"], |_, m| {
            out.push(m);
            true
        })?;
    }
    Ok(out)
}

fn openbot_talk(messages: &[Value], names: &HashMap<String, String>) -> Turns {
    let mut turns = Turns::default();
    let path_of = |f: &Value| {
        let name = word(f, "name").unwrap_or("file");
        let at = word(f, "id").and_then(|id| names.get(id));
        Attachment {
            name: name.to_owned(),
            path: Some(at.cloned().unwrap_or_else(|| name.to_owned())),
            ..Attachment::default()
        }
    };
    for m in messages {
        let at = moment(m, &["createdAt"]);
        let attached: Vec<Attachment> = list(m, "attachments")
            .chain(m.get("voiceRecording"))
            .map(path_of)
            .collect();
        let text = word(m, "text").unwrap_or_default();
        match word(m, "author") {
            Some("user") => turns.user(text, at, attached),
            Some("system") => turns.aside.internal += 1,
            _ if word(m, "itemType").is_some_and(|k| k.contains("reasoning")) => turns.thought(text),
            _ => {
                for f in attached {
                    turns.made(f);
                }
                for (key, tool) in [
                    ("plan", "plan"),
                    ("questionPrompt", "question"),
                    ("uiBlock", "view"),
                ] {
                    if let Some(v) = m.get(key).filter(|v| !v.is_null()) {
                        turns.call("", tool, &shown(v));
                    }
                }
                turns.agent(text, at, None);
            }
        }
    }
    turns
}

/// `openbot-transfer.json` lists the assistants and the channels; their conversations are beside it.
pub fn openbot(path: &Path, each: Each<'_>) -> Result<(), String> {
    let root = path.parent().unwrap_or(Path::new(""));
    let all = whole(path)?;
    for a in list(&all, "agents") {
        let (Some(index), agent) = (word(a, "history"), word(a, "key").unwrap_or_default()) else {
            continue;
        };
        if index.split('/').any(|s| s == "..") {
            continue;
        }
        let index = whole(&root.join(index))?;
        let names: HashMap<String, String> = list(&index, "files")
            .filter_map(|f| Some((word(f, "id")?.to_owned(), word(f, "path")?.to_owned())))
            .collect();
        for (n, t) in list(&index, "threads").enumerate() {
            let parts = list(t, "parts").filter_map(Value::as_str).map(str::to_owned);
            let messages = openbot_parts(root, parts)?;
            let made = openbot_talk(&messages, &names).finish(Conversation {
                key: format!("openbot:{agent}:{n}"),
                title: word(t, "title").map(str::to_owned),
                kind: if word(t, "routineKey").is_some() {
                    Kind::Automation
                } else {
                    Kind::Chat
                },
                // Whose conversation it is, where there are several assistants.
                channel: word(a, "name").map(str::to_owned),
                ..Conversation::default()
            });
            if made.is_some_and(|c| !each(c)) {
                return Ok(());
            }
        }
    }
    for c in list(&all, "channels") {
        let parts = list(c, "messages").filter_map(Value::as_str).map(str::to_owned);
        let names: HashMap<String, String> = list(c, "files")
            .filter_map(|f| Some((word(f, "id")?.to_owned(), word(f, "path")?.to_owned())))
            .collect();
        let messages = openbot_parts(root, parts)?;
        let made = openbot_talk(&messages, &names).finish(Conversation {
            key: format!("openbot:channel:{}", word(c, "key").unwrap_or_default()),
            title: word(c, "name").map(str::to_owned),
            ..Conversation::default()
        });
        if made.is_some_and(|c| !each(c)) {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn thoughts_and_tools_leave_the_text_of_an_answer_and_nothing_else_does() {
        let mut turns = Turns::default();
        turns.user("Hi", None, Vec::new());
        webui_answer(
            &mut turns,
            "<details type=\"reasoning\" done=\"true\">\n<summary>Thought</summary>\n&gt; One &amp; two\n</details>\n\
             <details type=\"tool_calls\" done=\"true\" id=\"t1\" name=\"search\" \
             arguments=\"{&quot;q&quot;: &quot;tea&quot;}\" result=\"Found\">\n<summary>Done</summary>\n</details>\n\
             Look:\n```html\n<details><summary>Mine</summary>kept</details>\n```",
            None,
            Some("llama"),
        );
        let c = turns.finish(Conversation::default()).unwrap();
        assert_eq!(c.messages.len(), 2);
        let m = &c.messages[1];
        assert_eq!(
            m.text,
            "Look:\n```html\n<details><summary>Mine</summary>kept</details>\n```"
        );
        assert_eq!(m.extra.model.as_deref(), Some("llama"));
        let step = m.extra.steps.iter().find(|s| s.tool == "search").unwrap();
        assert_eq!(step.output.as_deref(), Some("Found"));
        assert!(step.input.contains("\"tea\""), "{}", step.input);
        assert!(serde_json::to_string(&m.extra).unwrap().contains("One & two"));
    }
}
