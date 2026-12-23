//! ChatGPT's export: a list of conversations, each a tree of messages. The way from the message
//! shown last up to the first is the conversation; an answer asked again leaves the others aside.

use std::collections::HashMap;
use std::io::BufReader;
use std::path::Path;

use serde::de::{DeserializeSeed, Deserializer, SeqAccess, Visitor};
use serde_json::Value;

use super::{Attachment, Conversation, Turns, iso};

/// Where the export writes its references to pages, between marks of its own.
const MARK_OPEN: char = '\u{e200}';
const MARK_CLOSE: char = '\u{e201}';

/// Reads a list one element at a time: an export may weigh hundreds of megabytes.
struct Each<'a, F>(&'a mut F);

impl<'de, F: FnMut(usize, Value) -> bool> DeserializeSeed<'de> for Each<'_, F> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de, F: FnMut(usize, Value) -> bool> Visitor<'de> for Each<'_, F> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let mut n = 0;
        let mut on = true;
        while let Some(v) = seq.next_element::<Value>()? {
            if on {
                on = (self.0)(n, v);
            }
            n += 1;
        }
        Ok(())
    }
}

/// Gives each element of a list kept in a file, without holding the whole of it.
pub(super) fn elements(path: &Path, mut each: impl FnMut(usize, Value) -> bool) -> Result<(), String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut d = serde_json::Deserializer::from_reader(BufReader::new(f));
    Each(&mut each).deserialize(&mut d).map_err(|e| e.to_string())
}

/// Puts the pages an answer quotes back in it as links, and drops the marks that lead nowhere.
fn references(text: &str, metadata: Option<&Value>) -> String {
    let mut out = text.to_owned();
    let list = metadata
        .and_then(|m| m.get("content_references"))
        .and_then(Value::as_array);
    for r in list.into_iter().flatten() {
        let mark = r.get("matched_text").and_then(Value::as_str).unwrap_or_default();
        if mark.trim().is_empty() || !mark.contains(MARK_OPEN) {
            continue;
        }
        let alt = r.get("alt").and_then(Value::as_str).unwrap_or_default();
        out = out.replace(mark, alt);
    }
    while let Some(from) = out.find(MARK_OPEN) {
        let to = out[from..]
            .find(MARK_CLOSE)
            .map_or(from + MARK_OPEN.len_utf8(), |i| from + i + MARK_CLOSE.len_utf8());
        out.replace_range(from..to, "");
    }
    out
}

/// The words of a message, and the files it shows.
fn said(m: &Value) -> (String, Vec<Attachment>) {
    let names: HashMap<&str, &str> = m
        .pointer("/metadata/attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a.get("id")?.as_str()?, a.get("name")?.as_str()?)))
        .collect();
    let (mut words, mut files) = (Vec::new(), Vec::new());
    let mut shown = std::collections::HashSet::new();
    let parts = m.pointer("/content/parts").and_then(Value::as_array);
    for p in parts.into_iter().flatten() {
        if let Some(s) = p.as_str() {
            words.push(s);
        } else if let Some(s) = p.get("text").and_then(Value::as_str) {
            // What was said aloud.
            words.push(s);
        } else if let Some(at) = p.get("asset_pointer").and_then(Value::as_str) {
            let id = at.rsplit("//").next().unwrap_or(at);
            shown.insert(id);
            files.push(Attachment {
                name: names.get(id).copied().unwrap_or(id).to_owned(),
                path: Some(id.to_owned()),
                ..Attachment::default()
            });
        }
    }
    for (id, name) in &names {
        if !shown.contains(id) {
            files.push(Attachment {
                name: (*name).to_owned(),
                path: Some((*id).to_owned()),
                ..Attachment::default()
            });
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    if words.is_empty() {
        words.extend(m.pointer("/content/text").and_then(Value::as_str));
    }
    let text = words
        .into_iter()
        .filter(|w| !w.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    (references(&text, m.get("metadata")), files)
}

fn add(turns: &mut Turns, node: &str, m: &Value) {
    let word = |p: &str| m.pointer(p).and_then(Value::as_str);
    let hidden = m
        .pointer("/metadata/is_visually_hidden_from_conversation")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let at = m.get("create_time").and_then(iso);
    let kind = word("/content/content_type").unwrap_or("text");
    let (text, files) = said(m);
    let model = word("/metadata/model_slug");
    match word("/author/role") {
        _ if kind == "user_editable_context" || (hidden && kind != "thoughts") => {
            if !text.trim().is_empty() || kind == "user_editable_context" {
                turns.aside.internal += 1;
            }
        }
        Some("user") => turns.user(&text, at, files),
        Some("assistant") => match kind {
            "thoughts" => {
                let list = m.pointer("/content/thoughts").and_then(Value::as_array);
                for t in list.into_iter().flatten() {
                    let part = |k: &str| t.get(k).and_then(Value::as_str).unwrap_or_default();
                    turns.thought(format!("{}\n{}", part("summary"), part("content")).trim());
                }
            }
            "reasoning_recap" => {}
            // Written for a tool, not for the person.
            _ if word("/recipient").is_some_and(|r| r != "all") => {
                turns.call(node, word("/recipient").unwrap_or("tool"), &text);
            }
            "code" => turns.agent(
                &format!(
                    "```{}\n{text}\n```",
                    word("/content/language")
                        .filter(|l| *l != "unknown")
                        .unwrap_or("")
                ),
                at,
                model,
            ),
            _ => {
                for f in files {
                    turns.made(f);
                }
                turns.agent(&text, at, model);
            }
        },
        Some("tool") => {
            for f in files {
                turns.made(f);
            }
            if !text.trim().is_empty() {
                turns.answered(word("/author/name"), &text);
            }
        }
        _ => {
            if !text.trim().is_empty() {
                turns.aside.internal += 1;
            }
        }
    }
}

fn conversation(n: usize, c: &Value) -> Option<Conversation> {
    let mapping = c.get("mapping")?.as_object()?;
    let parent = |id: &str| mapping.get(id)?.get("parent")?.as_str().map(str::to_owned);
    // Without the message shown last, the newest one that nothing follows.
    let shown = c
        .get("current_node")
        .and_then(Value::as_str)
        .filter(|id| mapping.contains_key(*id))
        .map(str::to_owned)
        .or_else(|| {
            let followed: std::collections::HashSet<String> =
                mapping.keys().filter_map(|k| parent(k)).collect();
            mapping
                .iter()
                .filter(|(k, _)| !followed.contains(*k))
                .max_by(|a, b| {
                    let at = |v: &Value| {
                        v.pointer("/message/create_time")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0)
                    };
                    at(a.1).total_cmp(&at(b.1))
                })
                .map(|(k, _)| k.clone())
        });
    let mut chain = Vec::new();
    let mut on = std::collections::HashSet::new();
    let mut at = shown;
    while let Some(id) = at {
        if !mapping.contains_key(&id) || !on.insert(id.clone()) {
            break;
        }
        at = parent(&id);
        chain.push(id);
    }
    chain.reverse();
    let mut turns = Turns::default();
    for id in &chain {
        if let Some(m) = mapping[id].get("message").filter(|m| !m.is_null()) {
            add(&mut turns, id, m);
        }
    }
    turns.aside.undone += mapping
        .iter()
        .filter(|(k, _)| !on.contains(*k))
        .filter_map(|(_, v)| v.get("message"))
        .filter(|m| {
            matches!(
                m.pointer("/author/role").and_then(Value::as_str),
                Some("user" | "assistant")
            ) && !said(m).0.trim().is_empty()
        })
        .count();
    let id = ["conversation_id", "id"]
        .iter()
        .find_map(|k| c.get(*k).and_then(Value::as_str))
        .map_or_else(|| n.to_string(), str::to_owned);
    turns.finish(Conversation {
        key: format!("chatgpt:{id}"),
        title: c.get("title").and_then(Value::as_str).map(str::to_owned),
        started: c.get("create_time").and_then(iso),
        ..Conversation::default()
    })
}

pub fn read(path: &Path, each: &mut dyn FnMut(Conversation) -> bool) -> Result<(), String> {
    elements(path, |n, c| conversation(n, &c).is_none_or(&mut *each))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::super::testing::file;
    use super::super::{Format, read_all};
    use super::*;

    #[test]
    fn the_branch_shown_last_is_followed() {
        let p = file(
            "conversations.json",
            r#"[{"title":"Trip","create_time":1700000000.5,"conversation_id":"c1","current_node":"d",
                "mapping":{
                  "r":{"message":null,"parent":null},
                  "s":{"message":{"author":{"role":"system"},"content":{"content_type":"text","parts":[""]}},"parent":"r"},
                  "a":{"message":{"author":{"role":"user"},"create_time":1700000001,"content":{"content_type":"multimodal_text","parts":["Plan a trip",{"asset_pointer":"sediment://file_1"}]},"metadata":{"attachments":[{"id":"file_1","name":"map.png"}]}},"parent":"s"},
                  "b":{"message":{"author":{"role":"assistant"},"content":{"content_type":"text","parts":["Old answer"]}},"parent":"a"},
                  "h":{"message":{"author":{"role":"assistant"},"content":{"content_type":"thoughts","thoughts":[{"summary":"Think","content":"of the sea"}]}},"parent":"a"},
                  "k":{"message":{"author":{"role":"assistant"},"recipient":"web.run","content":{"content_type":"code","text":"search sea"}},"parent":"h"},
                  "t":{"message":{"author":{"role":"tool","name":"web.run"},"content":{"content_type":"text","parts":["found"]}},"parent":"k"},
                  "d":{"message":{"author":{"role":"assistant"},"recipient":"all","metadata":{"content_references":[{"matched_text":"\ue200cite\ue202x\ue201","alt":"([page](https://example.org))"}]},"content":{"content_type":"text","parts":["Where to? \ue200cite\ue202x\ue201 Or\ue200cite\ue202y\ue201 there"]}},"parent":"t"}}}]"#,
        );
        let c = read_all(Format::ChatgptJson, &p).unwrap();
        assert_eq!(c[0].key, "chatgpt:c1");
        assert_eq!(c[0].title.as_deref(), Some("Trip"));
        let texts: Vec<&str> = c[0].messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            texts,
            ["Plan a trip", "Where to? ([page](https://example.org)) Or there"]
        );
        assert_eq!(c[0].messages[0].extra.attachments[0].name, "map.png");
        let extra = &c[0].messages[1].extra;
        assert_eq!(extra.thinking.as_deref(), Some("Think\nof the sea"));
        assert_eq!(extra.steps.len(), 1);
        assert_eq!(extra.steps[0].tool, "web.run");
        assert_eq!(extra.steps[0].output.as_deref(), Some("found"));
        assert_eq!(c[0].aside.undone, 1);
    }
}
