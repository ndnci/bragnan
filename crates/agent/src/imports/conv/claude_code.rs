//! Claude Code's transcripts: a line of JSON for each entry. What a subagent did is a
//! conversation of its own, tied to the one it worked for.

use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;

use super::{Attachment, Conversation, Kind, Turns, extension, iso};

fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let from = text.find(&format!("<{name}>"))? + name.len() + 2;
    let to = text[from..].find(&format!("</{name}>"))? + from;
    Some(text[from..to].trim())
}

/// What the person typed: a command is kept inside tags. `None` for what the program wrote.
fn typed(text: &str) -> Option<String> {
    let t = text.trim_start();
    if let Some(name) = tag(t, "command-name").filter(|_| t.starts_with("<command-")) {
        let args = tag(t, "command-args").unwrap_or_default();
        return Some(format!("{name} {args}").trim().to_owned());
    }
    let written = ["<local-command-", "<system-reminder>", "<task-notification>"];
    if written.iter().any(|w| t.starts_with(w)) {
        return None;
    }
    Some(text.to_owned())
}

/// The words of a tool's result, and its pictures.
fn result(content: Option<&Value>) -> (String, Vec<Attachment>) {
    match content {
        Some(Value::String(s)) => (s.clone(), Vec::new()),
        Some(Value::Array(parts)) => (
            parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n\n"),
            parts.iter().filter_map(picture).collect(),
        ),
        _ => (String::new(), Vec::new()),
    }
}

fn picture(p: &Value) -> Option<Attachment> {
    use base64::Engine as _;
    if !matches!(p.get("type").and_then(Value::as_str), Some("image" | "document")) {
        return None;
    }
    let source = p.get("source")?;
    let mime = source
        .get("media_type")
        .and_then(Value::as_str)
        .unwrap_or("image/png");
    let data = source.get("data").and_then(Value::as_str)?;
    Some(Attachment {
        name: format!("image.{}", extension(mime)),
        data: Some(
            base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .ok()?,
        ),
        ..Attachment::default()
    })
}

fn entry(turns: &mut Turns, v: &Value, agent: bool) {
    let at = v.get("timestamp").and_then(iso);
    let message = v.get("message");
    let model = message.and_then(|m| m.get("model")).and_then(Value::as_str);
    let mut words: Vec<String> = Vec::new();
    let mut files = Vec::new();
    let mut calls = Vec::new();
    let content = message.and_then(|m| m.get("content"));
    let single;
    let parts: &[Value] = match content {
        Some(Value::Array(parts)) => parts,
        Some(Value::String(s)) => {
            single = [serde_json::json!({ "type": "text", "text": s })];
            &single
        }
        _ => &[],
    };
    for p in parts {
        let word = |k: &str| p.get(k).and_then(Value::as_str);
        match word("type") {
            Some("text") => {
                let text = word("text").unwrap_or_default();
                if agent {
                    words.push(text.to_owned());
                } else {
                    match typed(text) {
                        Some(t) => words.push(t),
                        None => turns.aside.internal += 1,
                    }
                }
            }
            Some("thinking") => turns.thought(word("thinking").unwrap_or_default()),
            Some("tool_use") => calls.push((
                word("id").unwrap_or_default(),
                word("name").unwrap_or("tool"),
                p.get("input").map(Value::to_string).unwrap_or_default(),
            )),
            Some("tool_result") => {
                let (text, made) = result(p.get("content"));
                for f in made {
                    turns.made(f);
                }
                let failed = p.get("is_error") == Some(&Value::Bool(true));
                turns.result(word("tool_use_id").unwrap_or_default(), None, &text, failed);
            }
            _ => files.extend(picture(p)),
        }
    }
    let words = words.join("\n\n");
    if agent {
        turns.agent(&words, at, model.filter(|m| *m != "<synthetic>"));
        for (id, name, input) in calls {
            turns.call(id, name, &input);
        }
    } else {
        turns.user(&words, at, files);
    }
}

pub fn read(path: &Path, each: &mut dyn FnMut(Conversation) -> bool) -> Result<(), String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut id = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (mut summary, mut named) = (None, None);
    let (mut turns, mut helpers) = (Turns::default(), Turns::default());
    // Lines of the same entry have the same id: an entry copied by a resumed session comes once.
    let mut seen = std::collections::HashSet::new();
    let mut whole_helper = true;
    for line in BufReader::new(f).split(b'\n').map_while(Result::ok) {
        let Ok(v) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        let word = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let agent = match v.get("type").and_then(Value::as_str) {
            Some("user") => false,
            Some("assistant") => true,
            Some("summary") => {
                summary = word("summary").or(summary);
                continue;
            }
            Some("ai-title") => {
                summary = word("aiTitle").or_else(|| word("title")).or(summary);
                continue;
            }
            Some("custom-title") => {
                named = word("customTitle").or_else(|| word("title")).or(named);
                continue;
            }
            _ => continue,
        };
        if let Some(u) = word("uuid")
            && !seen.insert(u)
        {
            turns.aside.copies += 1;
            continue;
        }
        if v.get("isMeta") == Some(&Value::Bool(true))
            || v.get("isCompactSummary") == Some(&Value::Bool(true))
        {
            turns.aside.internal += 1;
            continue;
        }
        if v.get("isSidechain") == Some(&Value::Bool(true)) {
            entry(&mut helpers, &v, agent);
            continue;
        }
        whole_helper = false;
        if let Some(s) = word("sessionId") {
            id = s;
        }
        entry(&mut turns, &v, agent);
    }
    let main = turns.finish(Conversation {
        key: format!("claude_code:{id}"),
        title: named.or(summary),
        channel: Some("cli".into()),
        ..Conversation::default()
    });
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let helper = helpers.finish(Conversation {
        key: if whole_helper {
            format!("claude_code:{stem}")
        } else {
            format!("claude_code:{id}#helpers")
        },
        kind: Kind::Helper,
        parent: (!whole_helper).then(|| format!("claude_code:{id}")),
        channel: Some("cli".into()),
        ..Conversation::default()
    });
    for c in main.into_iter().chain(helper) {
        if !each(c) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::super::testing::file;
    use super::super::{Format, read_all};
    use super::*;

    #[test]
    fn what_was_said_is_kept_with_the_work_behind_it() {
        let p = file(
            "abc.jsonl",
            concat!(
                r#"{"type":"summary","summary":"Fix the build"}"#,
                "\n",
                r#"{"type":"user","uuid":"1","sessionId":"s1","timestamp":"2026-11-02T10:00:00Z","message":{"role":"user","content":"Why does it fail?"}}"#,
                "\n",
                r#"{"type":"assistant","uuid":"2","sessionId":"s1","timestamp":"2026-11-02T10:00:05Z","message":{"role":"assistant","model":"claude","content":[{"type":"text","text":"Let me look."},{"type":"tool_use","id":"t","name":"Read","input":{"file":"a"}}]}}"#,
                "\n",
                r#"{"type":"user","uuid":"3","sessionId":"s1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"output"}]}}"#,
                "\n",
                r#"{"type":"user","uuid":"4","isMeta":true,"message":{"role":"user","content":"<command>"}}"#,
                "\nnot json\n",
                r#"{"type":"assistant","uuid":"5","sessionId":"s1","message":{"role":"assistant","content":[{"type":"text","text":"A missing file."}]}}"#,
                "\n",
                r#"{"type":"user","uuid":"6","sessionId":"s1","message":{"role":"user","content":"<command-name>/review</command-name><command-args>all</command-args>"}}"#,
                "\n",
                r#"{"type":"user","uuid":"7","sessionId":"s1","message":{"role":"user","content":"my api_key: sk-abcdefghijklmnop1234"}}"#,
                "\n",
                r#"{"type":"user","uuid":"1","sessionId":"s1","message":{"role":"user","content":"Why does it fail?"}}"#,
                "\n",
                r#"{"type":"user","uuid":"8","isSidechain":true,"sessionId":"s1","message":{"role":"user","content":"Search the code"}}"#,
            ),
        );
        let c = read_all(Format::ClaudeJsonl, &p).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].key, "claude_code:s1");
        assert_eq!(c[0].title.as_deref(), Some("Fix the build"));
        let texts: Vec<&str> = c[0].messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            texts[..4],
            [
                "Why does it fail?",
                "Let me look.",
                "A missing file.",
                "/review all"
            ]
        );
        assert!(!texts[4].contains("sk-abc"), "{}", texts[4]);
        let step = &c[0].messages[2].extra.steps[0];
        assert_eq!(
            (step.tool.as_str(), step.output.as_deref()),
            ("Read", Some("output"))
        );
        assert_eq!(
            (c[0].aside.copies, c[0].aside.internal, c[0].aside.masked),
            (1, 1, 1)
        );
        assert_eq!(c[0].started.unwrap().unix_timestamp(), 1_793_613_600);
        assert_eq!(
            (c[1].kind, c[1].parent.as_deref()),
            (Kind::Helper, Some("claude_code:s1"))
        );
    }
}
