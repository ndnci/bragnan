//! What the hosted assistants give when a person asks for their data: Claude, DeepSeek, Grok, Mistral's Vibe
//! (Le Chat), Perplexity and Gemini. None of them documents its files; the shapes read here come from the
//! notes of those who read many exports (ADR-0135), so a field that is not there never stops the reading.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;
use time::OffsetDateTime;

use super::blocks::{holding, list, moment, named, shown, word};
use super::json::elements;
use super::tree::{Node, way};
use super::{Attachment, Conversation, Turns, attachment, base_name, iso, unix};

type Each<'a> = &'a mut dyn FnMut(Conversation) -> bool;

// ── Claude ──────────────────────────────────────────────────────────────────

/// The files Claude wrote in a conversation, as its tools change them: the export has them only there.
#[derive(Default)]
struct Written {
    texts: HashMap<String, (String, String)>,
}

impl Written {
    /// The file a tool left, when it wrote one.
    fn change(&mut self, tool: &str, input: &Value) -> Option<Attachment> {
        let get = |keys: &[&str]| keys.iter().find_map(|k| input.get(*k).and_then(Value::as_str));
        let path = get(&["path", "file_path"]);
        match tool {
            "artifacts" => {
                let id = get(&["id"])?;
                match get(&["command"]).unwrap_or("create") {
                    "create" | "rewrite" => {
                        let content = get(&["content"])?;
                        let name = self.texts.get(id).map(|(n, _)| n.clone());
                        let name = name.unwrap_or_else(|| {
                            let title = get(&["title"]).unwrap_or(id);
                            let ending = ending(get(&["type"]).unwrap_or_default(), get(&["language"]));
                            file_name(title, ending)
                        });
                        self.texts.insert(id.to_owned(), (name, content.to_owned()));
                    }
                    "update" => self.replace(id, input)?,
                    _ => return None,
                }
                self.give(id)
            }
            "create_file" | "Write" => {
                let path = path?;
                let text = get(&["file_text", "content"])?;
                self.texts
                    .insert(path.to_owned(), (base_name(path), text.to_owned()));
                self.give(path)
            }
            "str_replace" | "Edit" => {
                let path = path?;
                self.replace(path, input)?;
                self.give(path)
            }
            _ => None,
        }
    }

    fn replace(&mut self, id: &str, input: &Value) -> Option<()> {
        let get = |keys: [&str; 2]| keys.iter().find_map(|k| input.get(*k).and_then(Value::as_str));
        let (old, new) = (get(["old_str", "old_string"])?, get(["new_str", "new_string"])?);
        let (_, text) = self.texts.get_mut(id)?;
        if old.is_empty() || !text.contains(old) {
            return None;
        }
        *text = if input.get("replace_all").and_then(Value::as_bool).unwrap_or(false) {
            text.replace(old, new)
        } else {
            text.replacen(old, new, 1)
        };
        Some(())
    }

    fn give(&self, id: &str) -> Option<Attachment> {
        self.texts.get(id).map(|(name, text)| holding(name.clone(), text))
    }
}

fn ending<'a>(kind: &str, language: Option<&'a str>) -> &'a str {
    match kind {
        "text/markdown" => "md",
        "text/html" => "html",
        "image/svg+xml" => "svg",
        "application/vnd.ant.mermaid" => "mmd",
        "application/vnd.ant.react" => "jsx",
        _ => match language.unwrap_or_default() {
            "python" => "py",
            "javascript" => "js",
            "typescript" => "ts",
            "rust" => "rs",
            "bash" | "shell" => "sh",
            "markdown" => "md",
            l if !l.is_empty() && l.len() <= 5 && l.chars().all(|c| c.is_ascii_alphanumeric()) => l,
            _ => "txt",
        },
    }
}

fn file_name(title: &str, ending: &str) -> String {
    let name: String = title
        .chars()
        .map(|c| {
            if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(80)
        .collect();
    let name = name.trim().trim_matches('.');
    if name.to_ascii_lowercase().ends_with(&format!(".{ending}")) {
        name.to_owned()
    } else {
        format!("{name}.{ending}")
    }
}

/// What a tool answered: a text, or items of several kinds.
fn answer(v: &Value) -> String {
    match v {
        Value::Array(items) => items
            .iter()
            .map(|i| {
                let text = ["text", "content"].iter().find_map(|k| word(i, k));
                let from = [word(i, "title"), word(i, "url"), word(i, "file_path")];
                let from: Vec<&str> = from.into_iter().flatten().collect();
                match text {
                    Some(t) if from.is_empty() => t.to_owned(),
                    Some(t) => format!("{}\n{t}", from.join(" · ")),
                    None if from.is_empty() => shown(i),
                    None => from.join(" · "),
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
        v => shown(v),
    }
}

fn claude_message(turns: &mut Turns, written: &mut Written, m: &Value) {
    let when = moment(m, &["created_at"]);
    let blocks: Vec<&Value> = list(m, "content").collect();
    let mut texts: Vec<&str> = Vec::new();
    if word(m, "sender") == Some("human") {
        for b in &blocks {
            match word(b, "type") {
                Some("text" | "voice_note") => texts.extend(word(b, "text")),
                Some("injected_prompt_block") => turns.aside.internal += 1,
                _ => {}
            }
        }
        if texts.is_empty() {
            texts.extend(word(m, "text"));
        }
        let mut files: Vec<Attachment> = Vec::new();
        for a in list(m, "attachments") {
            let name = word(a, "file_name").unwrap_or("pasted.txt");
            files.push(match word(a, "extracted_content") {
                // The words of a document are not the document: its name says so.
                Some(text) if name.ends_with(".txt") || name.ends_with(".md") => {
                    holding(name.to_owned(), text)
                }
                Some(text) => holding(format!("{name}.txt"), text),
                None => named(name),
            });
        }
        for f in list(m, "files") {
            let name = word(f, "file_name").unwrap_or("file");
            if !files
                .iter()
                .any(|a| a.name == name || a.name == format!("{name}.txt"))
            {
                files.push(named(name));
            }
        }
        turns.user(&texts.join("\n\n"), when, files);
        return;
    }
    for b in &blocks {
        match word(b, "type") {
            Some("text" | "voice_note") => {
                if let Some(t) = word(b, "text") {
                    turns.agent(t, when, word(m, "model"));
                    texts.push(t);
                }
            }
            Some("thinking") => turns.thought(word(b, "thinking").unwrap_or_default()),
            Some("tool_use") => {
                let tool = word(b, "name").unwrap_or("tool");
                let input = b.get("input").unwrap_or(&Value::Null);
                turns.call(word(b, "id").unwrap_or_default(), tool, &shown(input));
                if let Some(file) = written.change(tool, input) {
                    turns.made(file);
                }
            }
            Some("tool_result") => {
                let id = word(b, "tool_use_id").unwrap_or_default();
                let failed = b.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                let said = answer(b.get("content").unwrap_or(&Value::Null));
                turns.result(id, word(b, "name"), &said, failed);
            }
            Some("image" | "document") => turns.made(named(
                word(b, "file_name").or_else(|| word(b, "name")).unwrap_or("file"),
            )),
            Some("injected_prompt_block" | "token_budget" | "redacted_thinking") => turns.aside.internal += 1,
            _ => {
                if let Some(t) = word(b, "text") {
                    turns.agent(t, when, None);
                }
            }
        }
    }
    if blocks.is_empty()
        && let Some(t) = word(m, "text")
    {
        turns.agent(t, when, word(m, "model"));
        texts.push(t);
    }
    if texts.iter().any(|t| !t.trim().is_empty()) {
        turns.answer_over();
    }
}

pub fn claude(path: &Path, each: Each<'_>) -> Result<(), String> {
    elements(path, &["conversations"], |n, c| {
        let messages: Vec<&Value> = list(&c, "chat_messages").chain(list(&c, "messages")).collect();
        let nodes: Vec<Node> = messages
            .iter()
            .enumerate()
            .map(|(i, m)| Node {
                id: word(m, "uuid").map_or_else(|| i.to_string(), str::to_owned),
                parent: word(m, "parent_message_uuid").map(str::to_owned),
                at: moment(m, &["created_at"]),
                value: m,
            })
            .collect();
        let (on, others) = way(&nodes, word(&c, "current_leaf_message_uuid"));
        let (mut turns, mut written) = (Turns::default(), Written::default());
        turns.aside.undone += others;
        for m in on {
            claude_message(&mut turns, &mut written, m.value);
        }
        let id = word(&c, "uuid").map_or_else(|| n.to_string(), str::to_owned);
        turns
            .finish(Conversation {
                key: format!("claude:{id}"),
                title: word(&c, "name").map(str::to_owned),
                started: moment(&c, &["created_at"]),
                ..Conversation::default()
            })
            .is_none_or(&mut *each)
    })
}

// ── DeepSeek ────────────────────────────────────────────────────────────────

pub fn deepseek(path: &Path, each: Each<'_>) -> Result<(), String> {
    elements(path, &["conversations"], |n, c| {
        let Some(mapping) = c.get("mapping").and_then(Value::as_object) else {
            return true;
        };
        let nodes: Vec<Node> = mapping
            .iter()
            .map(|(id, v)| Node {
                id: id.clone(),
                parent: word(v, "parent").map(str::to_owned),
                at: v.pointer("/message/inserted_at").and_then(iso),
                value: v,
            })
            .collect();
        let (on, _) = way(&nodes, word(&c, "current_node"));
        let mut turns = Turns::default();
        let walked: Vec<&str> = on.iter().map(|n| n.id.as_str()).collect();
        turns.aside.undone += nodes
            .iter()
            .filter(|n| {
                !walked.contains(&n.id.as_str()) && n.value.get("message").is_some_and(|m| !m.is_null())
            })
            .count();
        for m in on.iter().filter_map(|n| n.value.get("message")) {
            let when = moment(m, &["inserted_at"]);
            let files: Vec<Attachment> = list(m, "files")
                .filter_map(|f| {
                    word(f, "file_name")
                        .or_else(|| word(f, "name"))
                        .or_else(|| f.as_str())
                })
                .map(named)
                .collect();
            let mut asked = Vec::new();
            let mut said = Vec::new();
            for f in list(m, "fragments") {
                let text = word(f, "content").unwrap_or_default();
                match word(f, "type").unwrap_or_default().to_ascii_uppercase().as_str() {
                    "REQUEST" => asked.push(text),
                    "THINK" => turns.thought(text),
                    "RESPONSE" => said.push(text),
                    kind => {
                        let known = if text.is_empty() {
                            shown(f)
                        } else {
                            text.to_owned()
                        };
                        turns.call("", &kind.to_ascii_lowercase(), "");
                        turns.answered(None, &known);
                    }
                }
            }
            if !asked.is_empty() || (!files.is_empty() && said.is_empty()) {
                turns.user(&asked.join("\n\n"), when, files);
            }
            turns.agent(&said.join("\n\n"), when, word(m, "model"));
        }
        let id = word(&c, "id").map_or_else(|| n.to_string(), str::to_owned);
        turns
            .finish(Conversation {
                key: format!("deepseek:{id}"),
                title: word(&c, "title").map(str::to_owned),
                started: moment(&c, &["inserted_at"]),
                ..Conversation::default()
            })
            .is_none_or(&mut *each)
    })
}

// ── Grok ────────────────────────────────────────────────────────────────────

/// `{"$date": {"$numberLong": "1790000000000"}}`, or a plain date.
fn mongo(v: Option<&Value>) -> Option<OffsetDateTime> {
    let v = v?;
    let date = v.get("$date").unwrap_or(v);
    match date.get("$numberLong").and_then(Value::as_str) {
        Some(ms) => unix(ms.parse().ok()?),
        None => iso(date),
    }
}

/// Puts the sources an answer quotes in it as links, and takes out what only Grok's own screen draws.
fn grok_text(m: &Value) -> String {
    let cards: HashMap<String, Value> = list(m, "card_attachments_json")
        .filter_map(|c| serde_json::from_str::<Value>(c.as_str()?).ok())
        .filter_map(|c| Some((word(&c, "id")?.to_owned(), c)))
        .collect();
    let mut out = word(m, "message").unwrap_or_default().to_owned();
    while let Some(from) = out.find("<grok:render") {
        const END: &str = "</grok:render>";
        let to = out[from..].find(END).map_or(out.len(), |i| from + i + END.len());
        let card = out[from..to]
            .split_once("card_id=\"")
            .and_then(|(_, r)| r.split_once('"'))
            .and_then(|(id, _)| cards.get(id));
        let link = card.and_then(|c| {
            let url = ["url", "link"].iter().find_map(|k| word(c, k))?;
            let host = url.split('/').nth(2).unwrap_or(url);
            Some(format!(" [{}]({url})", word(c, "title").unwrap_or(host)))
        });
        out.replace_range(from..to, &link.unwrap_or_default());
    }
    out
}

pub fn grok(path: &Path, each: Each<'_>) -> Result<(), String> {
    elements(path, &["conversations"], |n, c| {
        let about = c.get("conversation").unwrap_or(&c);
        let mut said: Vec<(Option<OffsetDateTime>, bool, &Value)> = list(&c, "responses")
            .map(|r| r.get("response").unwrap_or(r))
            .map(|m| {
                let theirs = word(m, "sender").is_some_and(|s| s.eq_ignore_ascii_case("human"));
                (mongo(m.get("create_time")), !theirs, m)
            })
            .collect();
        said.sort_by_key(|(at, agent, _)| (*at, *agent));
        let mut turns = Turns::default();
        for (when, agent, m) in said {
            // The files of the export have no name: they are beside, by their id.
            let files = list(m, "file_attachments")
                .filter_map(Value::as_str)
                .map(|id| Attachment {
                    name: id.to_owned(),
                    path: Some(format!("prod-mc-asset-server/{id}/content")),
                    ..Attachment::default()
                });
            if !agent {
                turns.user(&grok_text(m), when, files.collect());
                continue;
            }
            for f in files {
                turns.made(f);
            }
            for url in list(m, "generated_image_urls").filter_map(Value::as_str) {
                turns.made(attachment(url));
            }
            turns.thought(word(m, "thinking_trace").unwrap_or_default());
            for s in list(m, "steps") {
                turns.call(
                    "",
                    word(s, "title").or_else(|| word(s, "type")).unwrap_or("step"),
                    &shown(s),
                );
            }
            turns.agent(&grok_text(m), when, word(m, "model"));
        }
        let id = word(about, "id").map_or_else(|| n.to_string(), str::to_owned);
        turns
            .finish(Conversation {
                key: format!("grok:{id}"),
                title: word(about, "title").map(str::to_owned),
                started: mongo(about.get("create_time")),
                ..Conversation::default()
            })
            .is_none_or(&mut *each)
    })
}

// ── Mistral's Vibe (Le Chat) ────────────────────────────────────────────────

/// One file is one conversation: `chat-<id>.json`, its files beside in `chat-<id>-files/`.
pub fn vibe(path: &Path, each: Each<'_>) -> Result<(), String> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut messages: Vec<Value> = Vec::new();
    elements(path, &["messages"], |_, m| {
        messages.push(m);
        true
    })?;
    messages.sort_by_key(|m| moment(m, &["createdAt"]));
    let mut turns = Turns::default();
    for m in &messages {
        let when = moment(m, &["createdAt"]);
        let files = list(m, "files")
            .filter_map(|f| word(f, "name"))
            .map(|name| Attachment {
                name: name.to_owned(),
                path: Some(format!("{stem}-files/{name}")),
                ..Attachment::default()
            });
        if word(m, "role") == Some("user") {
            turns.user(word(m, "content").unwrap_or_default(), when, files.collect());
            continue;
        }
        for f in files {
            turns.made(f);
        }
        let mut words = String::new();
        for c in list(m, "contentChunks") {
            match word(c, "type") {
                Some("text") => words.push_str(c.get("text").and_then(Value::as_str).unwrap_or_default()),
                Some("tool_call") => {
                    let id = word(c, "id").unwrap_or_default();
                    let tool = word(c, "name").unwrap_or("tool");
                    turns.call(id, tool, word(c, "publicArguments").unwrap_or_default());
                    if let Some(r) = c.get("publicResult").filter(|r| !r.is_null()) {
                        let failed = c.get("success").and_then(Value::as_bool) == Some(false);
                        turns.result(id, Some(tool), &shown(r), failed);
                    }
                }
                Some("image_url") => turns.made(attachment(word(c, "imageUrl").unwrap_or("image"))),
                Some("file_reference") => turns.made(named(
                    word(c, "fileAlt")
                        .or_else(|| word(c, "fileReference"))
                        .unwrap_or("file"),
                )),
                _ => {}
            }
        }
        for c in list(m, "canvas") {
            let title = word(c, "title").unwrap_or("canvas");
            turns.made(holding(
                file_name(title, "md"),
                word(c, "content").unwrap_or_default(),
            ));
        }
        if words.trim().is_empty() {
            words = word(m, "content").unwrap_or_default().to_owned();
        }
        turns.agent(&words, when, None);
    }
    let id = messages
        .iter()
        .find_map(|m| word(m, "chatId"))
        .unwrap_or_else(|| stem.trim_start_matches("chat-"))
        .to_owned();
    if let Some(c) = turns.finish(Conversation {
        key: format!("vibe:{id}"),
        ..Conversation::default()
    }) {
        each(c);
    }
    Ok(())
}

// ── Perplexity ──────────────────────────────────────────────────────────────

pub fn perplexity(path: &Path, each: Each<'_>) -> Result<(), String> {
    elements(path, &["conversations"], |n, c| {
        let mut turns = Turns::default();
        for e in list(&c, "entries") {
            let when = moment(e, &["created_at"]);
            turns.user(word(e, "query").unwrap_or_default(), when, Vec::new());
            turns.agent(word(e, "answer").unwrap_or_default(), when, None);
        }
        let id = word(&c, "context_uuid").map_or_else(|| n.to_string(), str::to_owned);
        turns
            .finish(Conversation {
                key: format!("perplexity:{id}"),
                // Theirs repeats the whole first question: one line of it is made instead.
                started: moment(&c, &["created_at"]),
                ..Conversation::default()
            })
            .is_none_or(&mut *each)
    })
}

// ── Gemini ──────────────────────────────────────────────────────────────────

/// Whether an entry of Google's activity is a question to Gemini.
pub fn of_gemini(v: &Value) -> bool {
    let says = |s: &str| s.contains("Gemini") || s.contains("Bard");
    word(v, "header").is_some_and(says) || list(v, "products").filter_map(Value::as_str).any(says)
}

/// Questions asked this close to each other are taken for one conversation.
const SAME_TALK: time::Duration = time::Duration::minutes(30);

/// Google gives a list of questions, newest first, and does not say which conversation each was in.
pub fn gemini(path: &Path, each: Each<'_>) -> Result<(), String> {
    let mut entries: Vec<(Option<OffsetDateTime>, String, String, Vec<Attachment>)> = Vec::new();
    elements(path, &[], |_, e| {
        if !of_gemini(&e) {
            return true;
        }
        // "Prompted …", in the language of the account: the question comes after the first word when Google
        // put one there.
        let title = word(&e, "title").unwrap_or_default();
        let asked = title.strip_prefix("Prompted ").unwrap_or(title).to_owned();
        let html: Vec<&str> = list(&e, "safeHtmlItem").filter_map(|h| word(h, "html")).collect();
        let said = if html.is_empty() {
            String::new()
        } else {
            bragnan_memory::extract::html_markdown(&html.join("\n")).unwrap_or_else(|_| html.join("\n"))
        };
        let files = list(&e, "attachedFiles")
            .filter_map(Value::as_str)
            .chain(word(&e, "imageFile"))
            .map(named)
            .collect();
        entries.push((moment(&e, &["time"]), asked, said, files));
        true
    })?;
    entries.sort_by_key(|e| e.0);
    let mut talks: Vec<Vec<_>> = Vec::new();
    let mut last: Option<OffsetDateTime> = None;
    for e in entries {
        let near = matches!((last, e.0), (Some(a), Some(b)) if b - a <= SAME_TALK);
        last = e.0.or(last);
        match talks.last_mut().filter(|_| near) {
            Some(t) => t.push(e),
            None => talks.push(vec![e]),
        }
    }
    for t in talks {
        let first = t.first().and_then(|e| e.0);
        let mut turns = Turns::default();
        let records = t.len();
        for (when, asked, said, files) in t {
            turns.user(&asked, when, files);
            turns.agent(&said, when, None);
        }
        let made = turns.finish(Conversation {
            key: format!(
                "gemini:{}",
                first.map_or(0, |f| f.unix_timestamp_nanos() / 1_000_000)
            ),
            started: first,
            records,
            ..Conversation::default()
        });
        if made.is_some_and(|c| !each(c)) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use serde_json::json;

    use super::super::Role;
    use super::*;

    fn read(reader: fn(&Path, Each<'_>) -> Result<(), String>, content: &Value) -> Vec<Conversation> {
        let file = std::env::temp_dir().join(format!("bragnan-hosted-{}", uuid::Uuid::now_v7()));
        std::fs::write(&file, content.to_string()).unwrap();
        let mut all = Vec::new();
        let done = reader(&file, &mut |c| {
            all.push(c);
            true
        });
        std::fs::remove_file(&file).unwrap();
        done.unwrap();
        all
    }

    fn texts(c: &Conversation) -> Vec<&str> {
        c.messages.iter().map(|m| m.text.as_str()).collect()
    }

    /// The export has a document Claude wrote only as the calls that made it: each state of it is a file.
    #[test]
    fn a_document_written_by_claude_comes_as_it_was_after_each_change() {
        let use_of = |input: Value| json!({"type": "tool_use", "name": "artifacts", "input": input});
        let all = read(
            claude,
            &json!([{"uuid": "c1", "name": "A page", "created_at": "2026-05-01T10:00:00Z", "chat_messages": [
                {"uuid": "m1", "sender": "human", "content": [{"type": "text", "text": "Write a page"}],
                 "attachments": [{"file_name": "notes.docx", "extracted_content": "My notes"}],
                 "files": [{"file_name": "notes.docx"}, {"file_name": "photo.png"}]},
                {"uuid": "m2", "parent_message_uuid": "m1", "sender": "assistant", "content": [
                    {"type": "thinking", "thinking": "A short one"},
                    {"type": "text", "text": "Here:\n```rust\nlet a = 1;\n    a\n```"},
                    use_of(json!({"command": "create", "id": "page", "type": "text/html",
                                  "title": "My page", "content": "<h1>One</h1>"})),
                    use_of(json!({"command": "update", "id": "page", "old_str": "One", "new_str": "Two"})),
                ]},
                {"uuid": "m3", "parent_message_uuid": "m1", "sender": "assistant",
                 "content": [{"type": "text", "text": "An answer asked again"}]},
            ], "current_leaf_message_uuid": "m2"}]),
        );
        assert_eq!(all.len(), 1);
        let c = &all[0];
        assert_eq!(
            texts(c),
            ["Write a page", "Here:\n```rust\nlet a = 1;\n    a\n```"]
        );
        assert_eq!(c.aside.undone, 1, "the answer that was replaced is counted");
        let asked: Vec<&str> = c.messages[0]
            .extra
            .attachments
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(asked, ["notes.docx.txt", "photo.png"]);
        let made: Vec<(&str, &[u8])> = c.messages[1]
            .extra
            .attachments
            .iter()
            .map(|a| (a.name.as_str(), a.data.as_deref().unwrap()))
            .collect();
        assert_eq!(made.last(), Some(&("My page.html", &b"<h1>Two</h1>"[..])));
        assert_eq!(c.messages[1].extra.steps.len(), 2);
        assert_eq!(c.messages[1].extra.thinking.as_deref(), Some("A short one"));
    }

    /// Google says nothing of its conversations: questions close to each other make one.
    #[test]
    fn questions_to_gemini_asked_together_are_one_conversation() {
        let entry = |time: &str, asked: &str, html: &str| {
            json!({"header": "Gemini Apps", "title": format!("Prompted {asked}"), "time": time,
                   "products": ["Gemini Apps"], "safeHtmlItem": [{"html": html}]})
        };
        let all = read(
            gemini,
            &json!([
                entry("2026-05-02T09:00:00Z", "Another day", "<p>Yes</p>"),
                entry("2026-05-01T10:10:00Z", "And then?", "<p>Then:</p><pre><code>a &lt; b\n  c</code></pre>"),
                {"header": "YouTube", "title": "Watched a film", "time": "2026-05-01T10:05:00Z"},
                entry("2026-05-01T10:00:00Z", "First", "<p>Use <b>this</b></p>"),
            ]),
        );
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].messages.len(), 4);
        assert_eq!(all[0].messages[0].text, "First");
        assert_eq!(all[0].messages[1].text, "Use **this**");
        assert_eq!(all[0].messages[3].text, "Then:\n\n```\na < b\n  c\n```");
        assert_eq!(all[0].messages[3].role, Role::Agent);
        assert_eq!(texts(&all[1]), ["Another day", "Yes"]);
    }
}
