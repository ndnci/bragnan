//! JSON-RPC 2.0 messages of the Model Context Protocol, and the checks applied to what a server
//! says about its tools.

use serde_json::{Value, json};

use crate::{Audience, MAX_DESCRIPTION, ToolInfo, screens};

pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

pub fn notification(method: &str) -> Value {
    json!({ "jsonrpc": "2.0", "method": method })
}

pub fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Standard codes: -32700 parse error, -32600 invalid request, -32601 method not found,
/// -32602 invalid params, -32603 internal error.
pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn valid_tool_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn bounded(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// A tool from `tools/list`, checked: a valid name, an object input schema that compiles, an
/// output schema that compiles when present. `None` when it does not pass.
pub fn tool_info(t: &Value) -> Option<ToolInfo> {
    let name = t["name"].as_str()?;
    if !valid_tool_name(name) {
        return None;
    }
    let input = t
        .get("inputSchema")
        .cloned()
        .unwrap_or_else(|| json!({"type": "object"}));
    if input["type"].as_str() != Some("object") || jsonschema::validator_for(&input).is_err() {
        return None;
    }
    let output = match t.get("outputSchema") {
        Some(o) if !o.is_null() => {
            if jsonschema::validator_for(o).is_err() {
                return None;
            }
            Some(o.clone())
        }
        _ => None,
    };
    let ui = &t["_meta"]["ui"];
    let made_for = |who: &str| {
        ui["visibility"]
            .as_array()
            .is_none_or(|all| all.iter().any(|v| v.as_str() == Some(who)))
    };
    let audience = match (made_for("model"), made_for("app")) {
        (true, true) => Audience::Both,
        (true, false) => Audience::Assistant,
        (false, true) => Audience::Screens,
        // For nobody.
        (false, false) => return None,
    };
    let ann = &t["annotations"];
    let read_only = ann["readOnlyHint"].as_bool().unwrap_or(false);
    Some(ToolInfo {
        name: name.to_owned(),
        title: t["title"]
            .as_str()
            .or(ann["title"].as_str())
            .map(|s| bounded(s.trim(), 200))
            .filter(|s| !s.is_empty()),
        description: bounded(
            t["description"].as_str().unwrap_or_default().trim(),
            MAX_DESCRIPTION,
        ),
        input_schema: input,
        output_schema: output,
        read_only,
        // The protocol's default is "may be destructive" unless the tool only reads.
        destructive: !read_only && ann["destructiveHint"].as_bool().unwrap_or(true),
        says_destructive: Some(!read_only && ann["destructiveHint"].as_bool() == Some(true)),
        screen: ui["resourceUri"]
            .as_str()
            // Its name before the extension was stable.
            .or(t["_meta"]["ui/resourceUri"].as_str())
            .and_then(screens::page_uri),
        audience,
        agent: None,
    })
}

/// What a `tools/call` result says, as text for the model. Non-text parts are named, not passed.
pub fn call_text(result: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in result["content"].as_array().into_iter().flatten() {
        match c["type"].as_str() {
            Some("text") => parts.push(c["text"].as_str().unwrap_or_default().to_owned()),
            Some("resource_link") => parts.push(format!(
                "[link: {} {}]",
                c["name"].as_str().unwrap_or_default(),
                c["uri"].as_str().unwrap_or_default()
            )),
            Some("resource") => match c["resource"]["text"].as_str() {
                Some(t) => parts.push(t.to_owned()),
                None => parts.push("[a file was omitted]".into()),
            },
            Some("image") => parts.push("[an image was omitted]".into()),
            Some("audio") => parts.push("[audio was omitted]".into()),
            _ => {}
        }
    }
    if parts.is_empty()
        && let Some(s) = result.get("structuredContent").filter(|s| !s.is_null())
    {
        parts.push(s.to_string());
    }
    parts.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_checked() {
        let ok = tool_info(&json!({
            "name": "search_notes", "description": "Finds notes",
            "inputSchema": {"type": "object", "properties": {"q": {"type": "string"}}},
            "annotations": {"readOnlyHint": true}
        }))
        .unwrap();
        assert!(ok.read_only && !ok.destructive);
        let write = tool_info(&json!({"name": "delete", "inputSchema": {"type": "object"}})).unwrap();
        assert!(!write.read_only && write.destructive);
        let safe = tool_info(&json!({"name": "add", "inputSchema": {"type": "object"},
                                     "annotations": {"destructiveHint": false}}))
        .unwrap();
        assert!(!safe.destructive);
        for bad in [
            json!({"name": "", "inputSchema": {"type": "object"}}),
            json!({"name": "has space", "inputSchema": {"type": "object"}}),
            json!({"name": "x", "inputSchema": {"type": "string"}}),
            json!({"name": "x", "inputSchema": {"type": "object", "properties": 3}}),
            json!({"inputSchema": {"type": "object"}}),
        ] {
            assert!(tool_info(&bad).is_none(), "{bad}");
        }
        let long = tool_info(&json!({"name": "x", "description": "d".repeat(5000)})).unwrap();
        assert_eq!(long.description.len(), MAX_DESCRIPTION);
    }

    #[test]
    fn results_become_text() {
        let r = json!({"content": [
            {"type": "text", "text": "first"},
            {"type": "image", "data": "AAAA", "mimeType": "image/png"},
            {"type": "resource_link", "uri": "file:///a.txt", "name": "a.txt"}
        ]});
        assert_eq!(
            call_text(&r),
            "first\n[an image was omitted]\n[link: a.txt file:///a.txt]"
        );
        assert_eq!(
            call_text(&json!({"content": [], "structuredContent": {"n": 1}})),
            "{\"n\":1}"
        );
    }
}
