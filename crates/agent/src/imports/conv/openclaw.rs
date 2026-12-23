//! OpenClaw's conversations: a stream of entries that only grows, kept as lines of JSON (older
//! versions), in the database of each agent, or in compressed archives once they are 30 days old
//! (read at its schema 48). Entries form a tree: what the person sees is the way from the last one
//! back to the first. A `reset` starts another conversation in the same stream.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use super::sqlite::{columns, open, select, text};
use super::{Attachment, Conversation, Kind, Turns, extension, iso};

/// The most one compressed record may hold once open, so that a small file never fills the memory.
const MAX_EVENT: u64 = 16 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;

fn str_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The words, the reasoning, the tools and the pictures of a message's content.
struct Said {
    words: String,
    thoughts: Vec<String>,
    calls: Vec<(String, String, String)>,
    files: Vec<Attachment>,
}

fn said(content: Option<&Value>) -> Said {
    use base64::Engine as _;
    let mut out = Said {
        words: String::new(),
        thoughts: Vec::new(),
        calls: Vec::new(),
        files: Vec::new(),
    };
    match content {
        Some(Value::String(s)) => out.words.clone_from(s),
        Some(Value::Array(parts)) => {
            let mut words = Vec::new();
            for p in parts {
                match str_of(p, "type") {
                    Some("text") => words.extend(str_of(p, "text")),
                    Some("thinking") => out.thoughts.extend(str_of(p, "thinking").map(str::to_owned)),
                    Some("toolCall") => out.calls.push((
                        str_of(p, "id").unwrap_or_default().to_owned(),
                        str_of(p, "name").unwrap_or("tool").to_owned(),
                        p.get("arguments").map(Value::to_string).unwrap_or_default(),
                    )),
                    Some("image") => {
                        let data = str_of(p, "data")
                            .and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok());
                        let mime = str_of(p, "mimeType").unwrap_or("image/png");
                        out.files.push(Attachment {
                            name: format!("image.{}", extension(mime)),
                            path: str_of(p, "path").map(str::to_owned),
                            data,
                            ..Attachment::default()
                        });
                    }
                    _ => {}
                }
            }
            out.words = words.join("\n\n");
        }
        _ => {}
    }
    out
}

/// The entries the person sees, in order, and how many messages are on ways they left. The full
/// result of a tool is put back where a later copy shortened it.
fn way(entries: &[Value]) -> (Vec<&Value>, usize, usize) {
    let id = |v: &Value| str_of(v, "id").map(str::to_owned);
    let messages = |v: &&Value| str_of(v, "type") == Some("message");
    let tree = entries.iter().any(|v| str_of(v, "parentId").is_some());
    if !tree {
        return (entries.iter().collect(), 0, 0);
    }
    let by_id: HashMap<String, usize> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, v)| Some((id(v)?, i)))
        .collect();
    let mut last: Option<usize> = None;
    for (i, v) in entries.iter().enumerate() {
        match str_of(v, "type") {
            // Where the person went back to.
            Some("leaf") => last = str_of(v, "targetId").and_then(|t| by_id.get(t).copied()),
            Some("session") => {}
            _ if str_of(v, "appendMode") == Some("side") => {}
            _ if id(v).is_some() => last = Some(i),
            _ => {}
        }
    }
    let mut on = Vec::new();
    let mut seen = HashSet::new();
    while let Some(i) = last {
        if !seen.insert(i) {
            break;
        }
        on.push(i);
        last = str_of(&entries[i], "parentId").and_then(|p| by_id.get(p).copied());
    }
    on.reverse();
    // The first version of an entry that was written again.
    let original = |mut i: usize| {
        for _ in 0..entries.len() {
            match str_of(&entries[i], "supersedesEntryId").and_then(|s| by_id.get(s)) {
                Some(o) if *o != i => i = *o,
                _ => break,
            }
        }
        i
    };
    let mut replaced = HashSet::new();
    let out: Vec<&Value> = on
        .iter()
        .map(|i| {
            let first = original(*i);
            let mut at = *i;
            while at != first {
                let Some(o) = str_of(&entries[at], "supersedesEntryId").and_then(|s| by_id.get(s)) else {
                    break;
                };
                at = *o;
                replaced.insert(at);
            }
            let tool = entries[*i].pointer("/message/role").and_then(Value::as_str) == Some("toolResult");
            &entries[if tool { first } else { *i }]
        })
        .collect();
    let off = entries
        .iter()
        .enumerate()
        .filter(|(i, v)| messages(v) && !seen.contains(i));
    let (copies, left): (Vec<_>, Vec<_>) = off.partition(|(i, _)| replaced.contains(i));
    (out, copies.len(), left.len())
}

/// What is known of a stream besides its entries.
#[derive(Default, Clone)]
struct About {
    title: Option<String>,
    channel: Option<String>,
    kind: Kind,
    parent: Option<String>,
    records: usize,
    /// Entries that are not in the archive.
    missing: usize,
}

/// The conversations of one stream: another one starts at each reset.
fn conversations(id: &str, entries: &[Value], about: &About) -> Vec<Conversation> {
    let (list, copies, undone) = way(entries);
    let mut started = entries
        .iter()
        .find(|v| str_of(v, "type") == Some("session"))
        .and_then(|v| v.get("timestamp"))
        .and_then(iso);
    let mut out: Vec<Conversation> = Vec::new();
    let mut turns = Turns::default();
    turns.aside.copies = copies;
    turns.aside.undone = undone;
    turns.aside.missing = about.missing;
    let mut title = about.title.clone();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut close = |turns: Turns, title: Option<String>, started| {
        let n = out.len();
        out.extend(turns.finish(Conversation {
            key: if n == 0 {
                format!("openclaw:{id}")
            } else {
                format!("openclaw:{id}#{}", n + 1)
            },
            // The name of the chat is the one of its last conversation; the others have the words
            // they start with.
            title,
            started,
            kind: about.kind,
            parent: about.parent.clone(),
            channel: about.channel.clone(),
            records: about.records,
            ..Conversation::default()
        }));
    };
    for v in list {
        let at = v.get("timestamp").and_then(iso);
        match str_of(v, "type") {
            Some("reset") => {
                close(std::mem::take(&mut turns), None, started.take());
                started = at;
            }
            Some("session_info") if about.title.is_none() => {
                title = str_of(v, "name").map(str::to_owned).or(title);
            }
            Some("custom_message") => {
                if v.get("display") == Some(&Value::Bool(true)) {
                    turns.agent(&said(v.get("content")).words, at, None);
                } else {
                    turns.aside.internal += 1;
                }
            }
            Some("compaction" | "branch_summary") => turns.aside.internal += 1,
            Some("message") => {
                let Some(m) = v.get("message") else { continue };
                // A stream continued in another one starts with a copy of its last entries.
                if let Some(i) = str_of(v, "id")
                    && !seen.insert((
                        i.to_owned(),
                        m.get("timestamp").map(Value::to_string).unwrap_or_default(),
                    ))
                {
                    turns.aside.copies += 1;
                    continue;
                }
                let at = at.or_else(|| m.get("timestamp").and_then(iso));
                let s = said(m.get("content"));
                match str_of(m, "role") {
                    Some("user") => {
                        let internal = ["synthetic", "runtimeContextCarrier"]
                            .iter()
                            .any(|k| m.get(*k) == Some(&Value::Bool(true)));
                        if internal {
                            turns.aside.internal += 1;
                        } else {
                            turns.user(&s.words, at, s.files);
                        }
                    }
                    Some("assistant") => {
                        for t in &s.thoughts {
                            turns.thought(t);
                        }
                        for f in s.files {
                            turns.made(f);
                        }
                        let words = if s.words.trim().is_empty() {
                            // The answer failed: what the person saw is the error.
                            str_of(m, "errorMessage").unwrap_or_default()
                        } else {
                            &s.words
                        };
                        turns.agent(words, at, str_of(m, "model"));
                        for (id, name, input) in &s.calls {
                            turns.call(id, name, input);
                        }
                    }
                    Some("toolResult") => {
                        for f in s.files {
                            turns.made(f);
                        }
                        turns.result(
                            str_of(m, "toolCallId").unwrap_or_default(),
                            str_of(m, "toolName"),
                            &s.words,
                            m.get("isError") == Some(&Value::Bool(true)),
                        );
                    }
                    _ => turns.aside.internal += 1,
                }
            }
            _ => {}
        }
    }
    close(turns, title, started);
    out
}

/// The lines of a stream: one entry each, or a record of a cold archive around one.
fn entries_of(lines: impl BufRead) -> Vec<Value> {
    lines
        .split(b'\n')
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_slice::<Value>(&l).ok())
        .filter_map(|v| match v.pointer("/row/event_json").and_then(Value::as_str) {
            Some(inner) => serde_json::from_str(inner).ok(),
            None => Some(v),
        })
        .collect()
}

fn unzstd<'a>(data: impl Read + 'a, most: u64) -> Result<impl Read + 'a, String> {
    Ok(ruzstd::decoding::StreamingDecoder::new(data)
        .map_err(|e| e.to_string())?
        .take(most))
}

/// A stream kept in a file, compressed or not.
pub fn transcript(path: &Path, each: &mut dyn FnMut(Conversation) -> bool) -> Result<(), String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let entries = if name.ends_with(".zst") {
        entries_of(BufReader::new(unzstd(f, MAX_ARCHIVE)?))
    } else {
        entries_of(BufReader::new(f))
    };
    let id = entries
        .iter()
        .find(|v| str_of(v, "type") == Some("session"))
        .and_then(|v| str_of(v, "id"))
        .map(str::to_owned)
        // `<id>.jsonl`, `<id>.jsonl.deleted.<time>.zst`…
        .unwrap_or_else(|| name.split(".jsonl").next().unwrap_or(&name).to_owned());
    for c in conversations(&id, &entries, &About::default()) {
        if !each(c) {
            break;
        }
    }
    Ok(())
}

struct Window {
    id: String,
    key: String,
    before: Option<String>,
    reason: String,
    channel: Option<String>,
}

fn windows(conn: &Connection) -> Result<Vec<Window>, String> {
    let have = columns(conn, "session_windows")?;
    if have.is_empty() {
        return Err("no sessions".into());
    }
    let sql = format!(
        "SELECT {} FROM session_windows ORDER BY created_at, session_id",
        select(
            &have,
            &[
                "session_id",
                "session_key",
                "previous_session_id",
                "reason",
                "channel"
            ]
        )
    );
    let mut s = conn.prepare(&sql).map_err(|e| e.to_string())?;
    s.query_map([], |r| {
        Ok(Window {
            id: text(r, 0).unwrap_or_default(),
            key: text(r, 1).unwrap_or_default(),
            before: text(r, 2).filter(|b| !b.is_empty()),
            reason: text(r, 3).unwrap_or_default(),
            channel: text(r, 4).filter(|c| !c.is_empty()),
        })
    })
    .and_then(Iterator::collect)
    .map_err(|e| e.to_string())
}

/// What is known of a chat, by its key.
struct Node {
    title: Option<String>,
    via: String,
    fork_of: Option<String>,
    child_of: Option<String>,
}

fn nodes(conn: &Connection) -> Result<HashMap<String, Node>, String> {
    let have = columns(conn, "session_nodes")?;
    if have.is_empty() {
        return Ok(HashMap::new());
    }
    let sql = format!(
        "SELECT {} FROM session_nodes",
        select(
            &have,
            &[
                "session_key",
                "label",
                "display_name",
                "created_via",
                "fork_source_session_id",
                "spawned_by",
                "parent_session_key",
            ]
        )
    );
    let mut s = conn.prepare(&sql).map_err(|e| e.to_string())?;
    s.query_map([], |r| {
        let full = |i| text(r, i).filter(|t| !t.trim().is_empty());
        Ok((
            full(0).unwrap_or_default(),
            Node {
                title: full(1).or_else(|| full(2)),
                via: full(3).unwrap_or_default(),
                fork_of: full(4),
                child_of: full(5).or_else(|| full(6)),
            },
        ))
    })
    .and_then(Iterator::collect)
    .map_err(|e| e.to_string())
}

/// The entries of one window, wherever OpenClaw put them, and how many are nowhere.
fn events(conn: &Connection, home: &Path, id: &str) -> Result<(Vec<Value>, usize), String> {
    let have = columns(conn, "transcript_events")?;
    let sql = format!(
        "SELECT {}, seq FROM transcript_events WHERE session_id = ?1 ORDER BY seq",
        select(&have, &["event_json", "event_zstd"])
    );
    let mut found: Vec<(i64, Option<Value>)> = Vec::new();
    let mut s = conn.prepare_cached(&sql).map_err(|e| e.to_string())?;
    let mut rows = s.query([id]).map_err(|e| e.to_string())?;
    while let Some(r) = rows.next().map_err(|e| e.to_string())? {
        let seq: i64 = r.get(2).map_err(|e| e.to_string())?;
        let plain = text(r, 0);
        let json = match plain {
            Some(j) => Some(j),
            None => r
                .get_ref(1)
                .ok()
                .and_then(|b| b.as_blob_or_null().ok().flatten())
                .and_then(|b| {
                    let mut out = String::new();
                    unzstd(b, MAX_EVENT).ok()?.read_to_string(&mut out).ok()?;
                    Some(out)
                }),
        };
        found.push((seq, json.and_then(|j| serde_json::from_str(&j).ok())));
    }
    let absent = found.iter().filter(|(_, v)| v.is_none()).count();
    if absent == 0 && !found.is_empty() {
        return Ok((found.into_iter().filter_map(|(_, v)| v).collect(), 0));
    }
    // The rest is in a cold archive: in the database, or in a file next to it.
    let mut cold: Vec<Value> = Vec::new();
    for table in [
        "session_transcript_cold_archive_chunks",
        "session_transcript_cold_archives",
    ] {
        let have = columns(conn, table)?;
        if have.is_empty() || !cold.is_empty() {
            continue;
        }
        let order = if have.contains("chunk_index") {
            "chunk_index"
        } else {
            "session_id"
        };
        let sql = format!(
            "SELECT {} FROM {table} WHERE session_id = ?1 ORDER BY {order}",
            select(&have, &["archive_name", "archive_blob"])
        );
        let mut s = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut rows = s.query([id]).map_err(|e| e.to_string())?;
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            if let Some(b) = r.get_ref(1).ok().and_then(|b| b.as_blob_or_null().ok().flatten()) {
                if let Ok(z) = unzstd(b, MAX_ARCHIVE) {
                    cold.extend(entries_of(BufReader::new(z)));
                }
                continue;
            }
            // Only a name: never a way out of the folder.
            let Some(name) = text(r, 0).filter(|n| !n.contains(['/', '\\']) && !n.starts_with('.')) else {
                continue;
            };
            if let Ok(f) = std::fs::File::open(home.join("sessions/cold").join(name))
                && let Ok(z) = unzstd(f, MAX_ARCHIVE)
            {
                cold.extend(entries_of(BufReader::new(z)));
            }
        }
    }
    let known: HashSet<String> = found
        .iter()
        .filter_map(|(_, v)| v.as_ref().and_then(|v| str_of(v, "id")).map(str::to_owned))
        .collect();
    cold.retain(|v| str_of(v, "id").is_none_or(|i| !known.contains(i)));
    let missing = absent.saturating_sub(cold.len());
    // What is cold is older than what is not.
    cold.extend(found.into_iter().filter_map(|(_, v)| v));
    Ok((cold, missing))
}

/// The database of one agent (`agents/<id>/agent/openclaw-agent.sqlite`).
pub fn database(path: &Path, each: &mut dyn FnMut(Conversation) -> bool) -> Result<(), String> {
    let conn = open(path)?;
    let home = path.parent().and_then(Path::parent).unwrap_or(path);
    let all = windows(&conn)?;
    let nodes = nodes(&conn)?;
    let by_id: HashMap<&str, usize> = all.iter().enumerate().map(|(i, w)| (w.id.as_str(), i)).collect();
    // A window opened because the one before was full is the same conversation.
    let before = |i: usize| -> Option<usize> {
        let w = &all[i];
        if !matches!(w.reason.as_str(), "compaction" | "rollover" | "recovery") {
            return None;
        }
        by_id.get(w.before.as_deref()?).copied().filter(|b| *b != i)
    };
    let mut next: HashMap<usize, usize> = HashMap::new();
    for i in 0..all.len() {
        if let Some(b) = before(i) {
            next.entry(b).or_insert(i);
        }
    }
    let continued: HashSet<usize> = next.values().copied().collect();
    let first_of = |key: &str| -> Option<String> {
        all.iter()
            .find(|w| w.key == key || w.id == key)
            .map(|w| format!("openclaw:{}", w.id))
    };
    let mut done = HashSet::new();
    for root in (0..all.len())
        .filter(|i| !continued.contains(i))
        .chain(0..all.len())
    {
        if done.contains(&root) {
            continue;
        }
        let (mut entries, mut missing, mut records) = (Vec::new(), 0, 0);
        let mut at = Some(root);
        while let Some(i) = at {
            if !done.insert(i) {
                break;
            }
            let (more, gone) = events(&conn, home, &all[i].id)?;
            join(&mut entries, more);
            missing += gone;
            records += 1;
            at = next.get(&i).copied();
        }
        let w = &all[root];
        let node = nodes.get(&w.key);
        let via = node.map(|n| n.via.as_str()).unwrap_or_default();
        let fork = node.and_then(|n| n.fork_of.as_deref()).filter(|f| *f != w.id);
        let kind = if via == "cron" || w.key.starts_with("cron:") {
            Kind::Automation
        } else if via == "spawn" {
            Kind::Helper
        } else if w.reason == "fork" || fork.is_some() {
            Kind::Branch
        } else {
            Kind::Chat
        };
        let parent = match kind {
            Kind::Helper => node.and_then(|n| n.child_of.as_deref()).and_then(first_of),
            Kind::Branch => fork.and_then(first_of),
            _ => None,
        };
        let about = About {
            title: node.and_then(|n| n.title.clone()),
            channel: w.channel.clone(),
            kind,
            parent,
            records,
            missing,
        };
        for c in conversations(&w.id, &entries, &about) {
            if !each(c) {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Puts a window after the one it continues. Its first entry has no parent, or one it did not
/// copy: the last entry before it is that parent.
fn join(entries: &mut Vec<Value>, more: Vec<Value>) {
    if entries.is_empty() {
        *entries = more;
        return;
    }
    let known: HashSet<String> = entries
        .iter()
        .chain(&more)
        .filter_map(|v| str_of(v, "id").map(str::to_owned))
        .collect();
    let last = entries
        .iter()
        .rev()
        .find(|v| str_of(v, "type") != Some("session"))
        .and_then(|v| str_of(v, "id"))
        .map(str::to_owned);
    let here: HashSet<String> = entries
        .iter()
        .filter_map(|v| str_of(v, "id").map(str::to_owned))
        .collect();
    for mut v in more {
        // The header of the window, or an entry copied from the one before.
        if str_of(&v, "type") == Some("session") || str_of(&v, "id").is_some_and(|i| here.contains(i)) {
            continue;
        }
        let orphan = str_of(&v, "parentId").is_none_or(|p| !known.contains(p));
        if orphan && let (Some(o), Some(l)) = (v.as_object_mut(), &last) {
            o.insert("parentId".into(), Value::String(l.clone()));
        }
        entries.push(v);
    }
}

/// Whether the file is the database of an agent (and not another of OpenClaw's).
pub fn is_agent(path: &Path) -> bool {
    open(path).is_ok_and(|c| {
        c.query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'transcript_events'",
            [],
            |_| Ok(()),
        )
        .optional()
        .is_ok_and(|r| r.is_some())
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::super::testing::file;
    use super::super::{Format, read_all};
    use super::*;

    fn texts(c: &Conversation) -> Vec<&str> {
        c.messages.iter().map(|m| m.text.as_str()).collect()
    }

    fn message(id: &str, parent: &str, role: &str, words: &str, more: &str) -> String {
        format!(
            r#"{{"type":"message","id":"{id}","parentId":"{parent}","timestamp":"2026-10-01T08:00:0{}Z"{more},"message":{{"role":"{role}","content":"{words}"}}}}"#,
            id.len() % 10
        )
    }

    #[test]
    fn old_lines_without_a_tree_are_read_in_order() {
        let p = file(
            "f.jsonl",
            concat!(
                r#"{"type":"session","id":"oc1","timestamp":"2026-10-01T08:00:00Z","cwd":"/home/x"}"#,
                "\n",
                r#"{"type":"message","id":"1","timestamp":"2026-10-01T08:00:01Z","message":{"role":"user","content":[{"type":"text","text":"Remind me"}]}}"#,
                "\n",
                r#"{"type":"message","id":"2","message":{"role":"assistant","content":[{"type":"thinking","thinking":"A reminder."},{"type":"toolCall","id":"t","name":"cron","arguments":{"at":"9"}}]}}"#,
                "\n",
                r#"{"type":"message","id":"3","message":{"role":"toolResult","toolCallId":"t","content":[{"type":"text","text":"set"}],"isError":false}}"#,
                "\n",
                r#"{"type":"message","id":"4","message":{"role":"assistant","content":"Done","timestamp":1759305602000}}"#,
            ),
        );
        let c = read_all(Format::OpenclawJsonl, &p).unwrap();
        assert_eq!(c[0].key, "openclaw:oc1");
        assert_eq!(c[0].title.as_deref(), Some("Remind me"));
        assert_eq!(texts(&c[0]), ["Remind me", "Done"]);
        assert_eq!(c[0].messages[1].at.unwrap().unix_timestamp(), 1_759_305_602);
        let extra = &c[0].messages[1].extra;
        assert_eq!(extra.thinking.as_deref(), Some("A reminder."));
        assert_eq!(extra.steps[0].output.as_deref(), Some("set"));
    }

    #[test]
    fn the_way_shown_last_is_followed_and_a_reset_starts_another() {
        let long = "the whole result";
        let lines = [
            r#"{"type":"session","id":"s","timestamp":"2026-10-01T08:00:00Z"}"#.to_owned(),
            message("a", "", "user", "Hello", ""),
            message("b", "a", "assistant", "Not this one", ""),
            message("c", "a", "assistant", "This one", ""),
            message("d", "c", "toolResult", long, ""),
            r#"{"type":"leaf","targetId":"c"}"#.to_owned(),
            message("e", "c", "toolResult", "cut", r#","supersedesEntryId":"d""#),
            r#"{"type":"reset","id":"r","parentId":"e","reason":"new"}"#.to_owned(),
            message("f", "r", "user", "Something else", ""),
        ];
        let p = file("s.jsonl", &lines.join("\n"));
        let all = read_all(Format::OpenclawJsonl, &p).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(texts(&all[0]), ["Hello", "This one", ""]);
        assert_eq!(all[0].messages[2].extra.steps[0].output.as_deref(), Some(long));
        assert_eq!((all[0].aside.undone, all[0].aside.copies), (1, 1));
        assert_eq!(all[1].key, "openclaw:s#2");
        assert_eq!(texts(&all[1]), ["Something else"]);
    }

    #[test]
    fn a_database_and_its_cold_archives_are_one_conversation() {
        let dir = std::env::temp_dir().join(format!("bragnan-conv-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("agent")).unwrap();
        std::fs::create_dir_all(dir.join("sessions/cold")).unwrap();
        let zip = |t: &str| {
            ruzstd::encoding::compress_to_vec(t.as_bytes(), ruzstd::encoding::CompressionLevel::Fastest)
        };
        let cold = |t: &str| {
            serde_json::json!({ "row": { "seq": 1, "created_at": 1, "event_json": t } }).to_string()
        };
        std::fs::write(
            dir.join("sessions/cold/old.jsonl.zst"),
            zip(&cold(&message("a", "", "user", "Long ago", ""))),
        )
        .unwrap();
        let p = dir.join("agent/openclaw-agent.sqlite");
        let c = Connection::open(&p).unwrap();
        c.execute_batch(
            "CREATE TABLE session_nodes (session_key TEXT, label TEXT, display_name TEXT, created_via TEXT,
                fork_source_session_id TEXT, spawned_by TEXT, parent_session_key TEXT);
             CREATE TABLE session_windows (session_id TEXT, session_key TEXT, previous_session_id TEXT, reason TEXT,
                channel TEXT, created_at INTEGER);
             CREATE TABLE transcript_events (session_id TEXT, seq INTEGER, event_json TEXT, event_zstd BLOB);
             CREATE TABLE session_transcript_cold_archives (session_id TEXT, archive_name TEXT, archive_blob BLOB);
             INSERT INTO session_nodes VALUES ('k', NULL, 'My chat', 'channel', NULL, NULL, NULL),
                ('w', NULL, NULL, 'spawn', NULL, 'k', NULL);
             INSERT INTO session_windows VALUES ('one', 'k', NULL, 'initial', 'telegram', 1),
                ('two', 'k', 'one', 'compaction', 'telegram', 2), ('help', 'w', NULL, 'initial', NULL, 3),
                ('gone', 'g', NULL, 'initial', NULL, 4);
             INSERT INTO session_transcript_cold_archives VALUES ('one', 'old.jsonl.zst', NULL);
             INSERT INTO transcript_events VALUES ('one', 1, NULL, NULL), ('gone', 1, NULL, NULL);",
        )
        .unwrap();
        let mut put = |s: &str, seq: i64, j: Option<String>, z: Option<Vec<u8>>| {
            c.execute(
                "INSERT INTO transcript_events VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![s, seq, j, z],
            )
            .unwrap();
        };
        put(
            "one",
            2,
            None,
            Some(zip(&message("b", "a", "assistant", "Yes", ""))),
        );
        put("two", 1, Some(r#"{"type":"session","id":"two"}"#.into()), None);
        put("two", 2, Some(message("b", "a", "assistant", "Yes", "")), None);
        put("two", 3, Some(message("c", "b", "user", "Today", "")), None);
        put(
            "help",
            1,
            Some(message("h", "", "user", "Look this up", "")),
            None,
        );
        put(
            "gone",
            2,
            Some(message("g", "", "user", "What is left", "")),
            None,
        );
        drop(c);
        assert!(is_agent(&p));
        let all = read_all(Format::OpenclawDb, &p).unwrap();
        assert_eq!(texts(&all[0]), ["Long ago", "Yes", "Today"]);
        assert_eq!(all[0].title.as_deref(), Some("My chat"));
        assert_eq!((all[0].records, all[0].aside.missing), (2, 0));
        assert_eq!(
            (all[1].kind, all[1].parent.as_deref()),
            (Kind::Helper, Some("openclaw:one"))
        );
        assert_eq!(all[2].aside.missing, 1, "what is nowhere is said");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
