//! The shapes most programs give a message: the one of model APIs (`role`, `content`, `tool_calls`) and a list
//! of typed parts. Read once here, whatever program wrote them.

use serde_json::Value;
use time::OffsetDateTime;

use super::{Attachment, Turns, attachment, base_name, iso};

pub fn word<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

pub fn first<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| word(v, k))
}

pub fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

pub fn moment(v: &Value, keys: &[&str]) -> Option<OffsetDateTime> {
    keys.iter().find_map(|k| v.get(*k).and_then(iso))
}

/// A value as a step shows it.
pub fn shown(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => serde_json::to_string_pretty(v).unwrap_or_default(),
    }
}

pub fn named(name: &str) -> Attachment {
    Attachment {
        name: base_name(name),
        path: Some(name.chars().take(1000).collect()),
        ..Attachment::default()
    }
}

pub fn holding(name: String, text: &str) -> Attachment {
    Attachment {
        name,
        data: Some(text.as_bytes().to_vec()),
        ..Attachment::default()
    }
}

/// The files a message names under the keys programs use for them.
pub fn files(m: &Value) -> Vec<Attachment> {
    let mut out: Vec<Attachment> = Vec::new();
    for f in ["files", "attachments", "images", "media", "pictures"]
        .iter()
        .flat_map(|k| list(m, k))
    {
        let file = match f {
            Value::String(s) => attachment(s),
            f => {
                let name = first(f, &["filename", "file_name", "fileName", "name"])
                    .or_else(|| f.pointer("/file/filename").and_then(Value::as_str));
                let at = first(f, &["filepath", "path", "url", "ref", "storageKey"]);
                match (name, at) {
                    (Some(n), Some(a)) => Attachment {
                        name: n.to_owned(),
                        ..attachment(a)
                    },
                    (Some(n), None) => named(n),
                    (None, Some(a)) => attachment(a),
                    (None, None) => continue,
                }
            }
        };
        if !out.contains(&file) {
            out.push(file);
        }
    }
    out
}

/// What one part of a message is.
enum Part<'a> {
    Text(&'a str),
    Thought(&'a str),
    Call(String, String, String),
    Result(String, Option<String>, String, bool),
    File(Attachment),
    /// Only for the program or its model.
    Internal,
    Other(String),
}

fn part(p: &Value) -> Part<'_> {
    if let Some(s) = p.as_str() {
        return Part::Text(s);
    }
    let text = || {
        word(p, "text")
            .or_else(|| p.pointer("/text/value").and_then(Value::as_str))
            .or_else(|| word(p, "content"))
            .unwrap_or_default()
    };
    let id = || {
        first(p, &["id", "toolCallId", "tool_use_id", "tool_call_id"])
            .unwrap_or_default()
            .to_owned()
    };
    match word(p, "type").unwrap_or("text") {
        "text" | "input_text" | "output_text" | "info" => Part::Text(text()),
        "thinking" | "think" | "reasoning" => {
            Part::Thought(first(p, &["thinking", "think", "reasoning", "text"]).unwrap_or_default())
        }
        "tool_use" => Part::Call(
            id(),
            word(p, "name").unwrap_or("tool").into(),
            shown(p.get("input").unwrap_or(&Value::Null)),
        ),
        "tool-call" | "tool_call" => {
            let c = p.get("tool_call").unwrap_or(p);
            let input = ["args", "arguments", "input"].iter().find_map(|k| c.get(*k));
            Part::Call(
                first(c, &["id", "toolCallId"]).unwrap_or_default().into(),
                first(c, &["name", "toolName"]).unwrap_or("tool").into(),
                shown(input.unwrap_or(&Value::Null)),
            )
        }
        // Goose: `{status, value: {name, arguments}}`, then `{status, value: {content, isError}}`.
        "toolRequest" => {
            let c = p.pointer("/toolCall/value").unwrap_or(&Value::Null);
            Part::Call(
                id(),
                word(c, "name").unwrap_or("tool").into(),
                shown(c.get("arguments").unwrap_or(&Value::Null)),
            )
        }
        "toolResponse" => {
            let r = p.get("toolResult").unwrap_or(&Value::Null);
            let said = r
                .pointer("/value/content")
                .or_else(|| r.get("value"))
                .or_else(|| r.get("error"));
            let failed = word(r, "status") == Some("error")
                || r.pointer("/value/isError")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            Part::Result(id(), None, words_of(said.unwrap_or(&Value::Null)), failed)
        }
        "tool_result" => Part::Result(
            id(),
            word(p, "name").map(str::to_owned),
            words_of(p.get("content").unwrap_or(&Value::Null)),
            p.get("is_error").and_then(Value::as_bool).unwrap_or(false),
        ),
        "image" | "image_url" | "image_file" | "document" | "file" | "input_image" => {
            let at = first(p, &["url", "image_url", "storageKey", "path", "filename", "name"])
                .or_else(|| p.pointer("/image_url/url").and_then(Value::as_str))
                .or_else(|| p.pointer("/image_file/filename").and_then(Value::as_str))
                .map(str::to_owned)
                .or_else(|| {
                    // The bytes themselves, with their kind beside.
                    let data =
                        word(p, "data").or_else(|| p.pointer("/source/data").and_then(Value::as_str))?;
                    let mime = first(p, &["mimeType", "mime_type", "media_type"])
                        .or_else(|| p.pointer("/source/media_type").and_then(Value::as_str))
                        .unwrap_or("image/png");
                    Some(format!("data:{mime};base64,{data}"))
                });
            at.map_or(Part::Internal, |a| Part::File(attachment(&a)))
        }
        "redactedThinking"
        | "redacted_thinking"
        | "systemNotification"
        | "actionRequired"
        | "toolConfirmationRequest" => Part::Internal,
        "error" => Part::Other(shown(p)),
        _ => {
            let t = text();
            if t.is_empty() {
                Part::Other(shown(p))
            } else {
                Part::Text(t)
            }
        }
    }
}

/// The words of a list of parts, or of a text.
pub fn words_of(v: &Value) -> String {
    match v {
        Value::Array(items) => items
            .iter()
            .map(|i| match part(i) {
                Part::Text(t) => t.to_owned(),
                Part::File(f) => f.name,
                Part::Other(t) => t,
                _ => String::new(),
            })
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        v => shown(v),
    }
}

/// Whose words a message holds.
fn of_the_person(role: &str) -> bool {
    matches!(role, "user" | "human" | "you")
}

/// One message as model APIs write it, with the fields programs add to it.
pub fn message(turns: &mut Turns, m: &Value, when: Option<OffsetDateTime>) {
    let role = first(m, &["role", "sender", "by"])
        .unwrap_or("assistant")
        .to_ascii_lowercase();
    let content = m
        .get("contentParts")
        .or_else(|| m.get("content"))
        .filter(|c| !c.is_null() && c.as_str() != Some("") && !c.as_array().is_some_and(Vec::is_empty))
        .or_else(|| m.get("text"))
        .or_else(|| m.get("message"))
        .unwrap_or(&Value::Null);
    if matches!(role.as_str(), "system" | "developer") {
        if !words_of(content).trim().is_empty() {
            turns.aside.internal += 1;
        }
        return;
    }
    if role == "tool" || role == "function" {
        let id = first(m, &["tool_call_id", "toolCallId"]).unwrap_or_default();
        let said = words_of(content);
        if id.is_empty() {
            turns.answered(word(m, "name"), &said);
        } else {
            turns.result(id, word(m, "name"), &said, false);
        }
        return;
    }
    let mut attached = files(m);
    if of_the_person(&role) {
        let mut words: Vec<&str> = Vec::new();
        for p in content
            .as_array()
            .map_or(std::slice::from_ref(content), Vec::as_slice)
        {
            match part(p) {
                Part::Text(t) => words.push(t),
                Part::File(f) => attached.push(f),
                // The results of tools come back in the person's place.
                Part::Result(id, tool, said, failed) => turns.result(&id, tool.as_deref(), &said, failed),
                _ => {}
            }
        }
        words.retain(|w| !w.trim().is_empty());
        turns.user(&words.join("\n\n"), when, attached);
        return;
    }
    let model = first(m, &["model", "model_name", "modelId", "modelName"]);
    turns.thought(first(m, &["reasoning_content", "reasoningContent"]).unwrap_or_default());
    match m.get("reasoning") {
        Some(Value::String(s)) => turns.thought(s),
        Some(v) => turns.thought(word(v, "content").unwrap_or_default()),
        None => {}
    }
    for f in attached {
        turns.made(f);
    }
    let mut words: Vec<String> = Vec::new();
    for p in content
        .as_array()
        .map_or(std::slice::from_ref(content), Vec::as_slice)
    {
        match part(p) {
            Part::Text(t) if !t.trim().is_empty() => words.push(t.to_owned()),
            Part::Text(_) | Part::Internal => {}
            Part::Thought(t) => turns.thought(t),
            Part::File(f) => turns.made(f),
            Part::Other(t) => {
                turns.call("", word(p, "type").unwrap_or("note"), "");
                turns.answered(None, &t);
            }
            Part::Call(id, tool, input) => {
                // What was said before the tool was used is a message of its own.
                if !words.is_empty() {
                    turns.agent(&std::mem::take(&mut words).join("\n\n"), when, model);
                }
                turns.call(&id, &tool, &input);
                let c = p.get("tool_call").unwrap_or(p);
                if let Some(out) = ["output", "result"]
                    .iter()
                    .find_map(|k| c.get(*k))
                    .filter(|o| !o.is_null())
                {
                    turns.result(
                        &id,
                        Some(&tool),
                        &words_of(out),
                        word(p, "state") == Some("error"),
                    );
                }
            }
            Part::Result(id, tool, said, failed) => turns.result(&id, tool.as_deref(), &said, failed),
        }
    }
    turns.agent(&words.join("\n\n"), when, model);
    for c in ["tool_calls", "toolCalls", "tools"]
        .iter()
        .flat_map(|k| list(m, k))
    {
        let f = c.get("function").unwrap_or(c);
        let Some(tool) = first(f, &["name", "apiName", "tool"]) else {
            continue;
        };
        let input = f
            .get("arguments")
            .or_else(|| f.get("args"))
            .unwrap_or(&Value::Null);
        turns.call(word(c, "id").unwrap_or_default(), tool, &shown(input));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::Conversation;
    use super::*;
    use serde_json::json;

    fn told(messages: &[Value]) -> Conversation {
        let mut t = Turns::default();
        for m in messages {
            message(&mut t, m, None);
        }
        t.finish(Conversation::default()).unwrap()
    }

    #[test]
    fn a_message_of_a_model_api_is_read_with_its_tools() {
        let c = told(&[
            json!({"role": "system", "content": "Be kind."}),
            json!({"role": "user", "content": [
                {"type": "text", "text": "What is it?"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAEC"}}]}),
            json!({"role": "assistant", "content": null, "reasoning_content": "I look.",
                   "tool_calls": [{"id": "1", "function": {"name": "look", "arguments": "{\"at\":1}"}}]}),
            json!({"role": "tool", "tool_call_id": "1", "content": "a cat"}),
            json!({"role": "assistant", "content": "A cat.", "model": "some/model"}),
        ]);
        assert_eq!(c.aside.internal, 1);
        assert_eq!(c.messages.len(), 2);
        assert_eq!(
            c.messages[0].extra.attachments[0].data.as_deref(),
            Some(&[0u8, 1, 2][..])
        );
        let e = &c.messages[1].extra;
        assert_eq!(
            (c.messages[1].text.as_str(), e.thinking.as_deref()),
            ("A cat.", Some("I look."))
        );
        assert_eq!(
            (e.steps[0].tool.as_str(), e.steps[0].output.as_deref()),
            ("look", Some("a cat"))
        );
    }

    #[test]
    fn typed_parts_are_read_whatever_program_wrote_them() {
        let c = told(&[
            json!({"role": "user", "content": [{"type": "text", "text": "Read it"}]}),
            json!({"role": "assistant", "content": [
                {"type": "text", "text": "I read it."},
                {"type": "toolRequest", "id": "a", "toolCall": {"status": "success",
                    "value": {"name": "read", "arguments": {"path": "x"}}}}]}),
            json!({"role": "user", "content": [{"type": "toolResponse", "id": "a", "toolResult":
                {"status": "success", "value": {"content": [{"type": "text", "text": "hello"}], "isError": false}}}]}),
            json!({"role": "assistant", "contentParts": [
                {"type": "reasoning", "text": "Short."},
                {"type": "tool-call", "toolCallId": "b", "toolName": "save", "args": {"n": 1}, "state": "error",
                 "result": "no room"},
                {"type": "text", "text": "Done."}]}),
        ]);
        let texts: Vec<&str> = c.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["Read it", "I read it.", "Done."]);
        let steps = &c.messages[2].extra.steps;
        assert_eq!(
            (steps[0].tool.as_str(), steps[0].output.as_deref()),
            ("read", Some("hello"))
        );
        assert_eq!((steps[1].tool.as_str(), steps[1].failed), ("save", true));
    }
}
