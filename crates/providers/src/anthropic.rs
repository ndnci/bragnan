//! Anthropic Messages API (streaming, tool use, images).
//! Docs: docs.anthropic.com/en/api/messages-streaming, docs.anthropic.com/en/docs/build-with-claude/tool-use.

use std::collections::BTreeMap;

use bragnan_net::reqwest::header;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{self, Decoder};
use crate::prompt::{in_tool_loop, lay_out};
use crate::thinking::{Level, shown_when_asked};
use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, Endpoint, ErrorKind,
    MAX_TOOL_ARGUMENT_BYTES, ModelInfo, Part, ProviderConfig, ProviderError, ProviderKind, Role, Usage,
    endpoint, parse_arguments,
};

const API_VERSION: &str = "2023-06-01";

pub struct Anthropic {
    endpoint: Endpoint,
    key: Option<Zeroizing<String>>,
}

impl Anthropic {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        let endpoint = endpoint(&cfg)?;
        let key = cfg
            .api_key
            .ok_or_else(|| ProviderError::new(ErrorKind::Auth, "an API key is required"))?;
        Ok(Self {
            endpoint,
            key: Some(key),
        })
    }

    fn headers(&self) -> Result<header::HeaderMap, ProviderError> {
        let mut h = header::HeaderMap::new();
        let key = self.key.as_deref().map(String::as_str).unwrap_or_default();
        let mut v = header::HeaderValue::from_str(key)
            .map_err(|_| ProviderError::new(ErrorKind::Auth, "the API key contains invalid characters"))?;
        v.set_sensitive(true);
        h.insert("x-api-key", v);
        h.insert("anthropic-version", header::HeaderValue::from_static(API_VERSION));
        Ok(h)
    }
}

fn block(p: &Part) -> Value {
    match p {
        Part::Text { text } => json!({ "type": "text", "text": text }),
        Part::Image { mime, data } => json!({
            "type": "image",
            "source": { "type": "base64", "media_type": mime, "data": data }
        }),
        Part::ToolCall {
            id, name, arguments, ..
        } => json!({
            "type": "tool_use",
            "id": id,
            "name": name,
            // The API requires an object; invalid JSON from the model is wrapped so it can be replayed.
            "input": if arguments.is_object() { arguments.clone() } else { json!({ "raw": arguments }) },
        }),
        Part::ToolResult {
            call_id,
            content,
            is_error,
            ..
        } => {
            json!({ "type": "tool_result", "tool_use_id": call_id, "content": content, "is_error": is_error })
        }
    }
}

pub(crate) fn body(req: &ChatRequest) -> Value {
    let layout = lay_out(req);
    let cached = json!({ "type": "ephemeral" });
    let mut messages: Vec<Value> = layout
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.parts.is_empty())
        .map(|(i, m)| {
            let role = match m.role {
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            // Tool results must come first in a user turn.
            let mut parts: Vec<&Part> = m.parts.iter().collect();
            parts.sort_by_key(|p| !matches!(p, Part::ToolResult { .. }));
            let mut content: Vec<Value> = parts.into_iter().map(block).collect();
            if let Some(note) = layout.note_for(i) {
                // The conversation's next message repeats everything up to here, not the note.
                if req.reuse_history
                    && let Some(last) = content.last_mut()
                {
                    last["cache_control"] = cached.clone();
                }
                content.push(json!({ "type": "text", "text": note }));
            }
            json!({ "role": role, "content": content })
        })
        .collect();
    // Inside a tool loop the next call repeats this one's messages: cache up to the last of them.
    if in_tool_loop(&layout.messages)
        && let Some(last) = messages
            .last_mut()
            .and_then(|m| m.get_mut("content"))
            .and_then(Value::as_array_mut)
            .and_then(|c| c.last_mut())
    {
        last["cache_control"] = cached.clone();
    }
    let mut b =
        json!({ "model": req.model, "messages": messages, "max_tokens": req.max_tokens, "stream": true });
    // Tools and the stable system text form the first cached prefix (one breakpoint at its end).
    // Prefixes below the provider's minimum size are simply not cached.
    if let Some(s) = &layout.system {
        b["system"] = json!([{ "type": "text", "text": s, "cache_control": cached }]);
    }
    if let Some(t) = req.temperature {
        b["temperature"] = json!(t);
    }
    // platform.claude.com/docs/en/build-with-claude/effort. Some of these models think only when asked to.
    if let Some(level) = req.thinking.filter(|_| !req.brief) {
        b["output_config"] = json!({ "effort": level.word() });
        if level >= Level::High {
            b["thinking"] = json!({ "type": "adaptive" });
        }
    }
    // The text of the thoughts is empty unless it is asked for; what is thought and billed stays the same.
    let thinks = b.get("thinking").is_some() || shown_when_asked(ProviderKind::Anthropic, &req.model);
    if req.show_thoughts && !req.brief && thinks {
        b["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
    }
    if !req.tools.is_empty() {
        b["tools"] = Value::Array(
            req.tools
                .iter()
                .map(
                    |t| json!({ "name": t.name, "description": t.description, "input_schema": t.parameters }),
                )
                .collect(),
        );
    }
    b
}

struct PendingToolUse {
    id: String,
    name: String,
    json: String,
}

#[derive(Default)]
pub(crate) struct EventDecoder {
    tool_uses: BTreeMap<u64, PendingToolUse>,
}

impl EventDecoder {
    fn close(&mut self, index: u64) -> Option<ChatEvent> {
        self.tool_uses.remove(&index).map(|t| ChatEvent::ToolCall {
            id: t.id,
            name: t.name,
            arguments: parse_arguments(&t.json),
            signature: None,
        })
    }
}

impl Decoder for EventDecoder {
    fn feed(&mut self, event: Option<&str>, data: &str) -> Result<Vec<ChatEvent>, ProviderError> {
        let v: Value = serde_json::from_str(data)
            .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unexpected streaming payload"))?;
        let kind = event
            .or_else(|| v.get("type").and_then(Value::as_str))
            .unwrap_or("");
        let index = v.get("index").and_then(Value::as_u64).unwrap_or(0);
        Ok(match kind {
            "message_start" => {
                let u = v.pointer("/message/usage");
                let input = u
                    .and_then(|u| u.get("input_tokens"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cached = u
                    .and_then(|u| u.get("cache_read_input_tokens"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let written = u
                    .and_then(|u| u.get("cache_creation_input_tokens"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                // `input_tokens` counts neither cache reads nor cache writes.
                vec![ChatEvent::Usage(Usage {
                    input_tokens: input + cached + written,
                    output_tokens: 0,
                    cached_input_tokens: cached,
                    cache_write_input_tokens: written,
                    reasoning_tokens: 0,
                })]
            }
            "content_block_start" => {
                if v.pointer("/content_block/type").and_then(Value::as_str) == Some("tool_use") {
                    let field = |k: &str| {
                        v.pointer(&format!("/content_block/{k}"))
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    self.tool_uses.insert(
                        index,
                        PendingToolUse {
                            id: field("id"),
                            name: field("name"),
                            json: String::new(),
                        },
                    );
                }
                vec![]
            }
            "content_block_delta" => match v.pointer("/delta/type").and_then(Value::as_str) {
                Some("input_json_delta") => {
                    let fragment = v
                        .pointer("/delta/partial_json")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if let Some(t) = self.tool_uses.get_mut(&index) {
                        if t.json.len() + fragment.len() > MAX_TOOL_ARGUMENT_BYTES {
                            return Err(ProviderError::new(
                                ErrorKind::Protocol,
                                "tool call arguments are too large",
                            ));
                        }
                        t.json.push_str(fragment);
                    }
                    vec![]
                }
                Some("thinking_delta") => match v.pointer("/delta/thinking").and_then(Value::as_str) {
                    Some(t) if !t.is_empty() => vec![ChatEvent::Thought(t.to_string())],
                    _ => vec![],
                },
                _ => match v.pointer("/delta/text").and_then(Value::as_str) {
                    Some(t) if !t.is_empty() => vec![ChatEvent::Delta(t.to_string())],
                    _ => vec![],
                },
            },
            "content_block_stop" => self.close(index).into_iter().collect(),
            "message_delta" => {
                let mut out = Vec::new();
                if let Some(o) = v.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    out.push(ChatEvent::Usage(Usage {
                        input_tokens: 0,
                        output_tokens: o,
                        cached_input_tokens: 0,
                        cache_write_input_tokens: 0,
                        reasoning_tokens: 0,
                    }));
                }
                if let Some(r) = v.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    out.push(ChatEvent::Done {
                        finish_reason: Some(r.to_string()),
                    });
                }
                out
            }
            "error" => {
                let msg = v
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("provider error");
                let kind = match v.pointer("/error/type").and_then(Value::as_str) {
                    Some("overloaded_error") => ErrorKind::Unavailable,
                    Some("rate_limit_error") => ErrorKind::RateLimited,
                    Some("authentication_error" | "permission_error") => ErrorKind::Auth,
                    _ => ErrorKind::BadRequest,
                };
                return Err(ProviderError::new(
                    kind,
                    msg.chars().take(300).collect::<String>(),
                ));
            }
            _ => vec![],
        })
    }

    fn finish(&mut self) -> Vec<ChatEvent> {
        let open: Vec<u64> = self.tool_uses.keys().copied().collect();
        open.into_iter().filter_map(|i| self.close(i)).collect()
    }
}

impl ChatProvider for Anthropic {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let url = self.endpoint.join("messages")?;
            http::stream_sse(
                &self.endpoint,
                url,
                self.headers()?,
                body(&req),
                self.key.clone(),
                Box::new(EventDecoder::default()),
            )
            .await
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            let v = http::get_json(&self.endpoint, "models?limit=100", self.headers()?, &self.key).await?;
            Ok(v.get("data")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|m| {
                            Some(ModelInfo {
                                uses: vec![crate::ModelUse::Chat],
                                id: m.get("id")?.as_str()?.to_string(),
                                display_name: m
                                    .get("display_name")
                                    .and_then(Value::as_str)
                                    .map(str::to_string),
                                context_window: None,
                                sees: crate::uses::sees_listed(m),
                                ends: crate::uses::ends_listed(m),
                                instead: None,
                                thinking: crate::thinking::listed(ProviderKind::Anthropic, m),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default())
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{ChatMessage, ToolSpec};

    #[test]
    fn parses_stream_events() {
        let mut d = EventDecoder::default();
        let start =
            r#"{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":5}}}"#;
        assert_eq!(
            d.feed(Some("message_start"), start).unwrap(),
            vec![ChatEvent::Usage(Usage {
                input_tokens: 15,
                output_tokens: 0,
                cached_input_tokens: 5,
                cache_write_input_tokens: 0,
                reasoning_tokens: 0
            })]
        );
        let delta = r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}"#;
        assert_eq!(
            d.feed(Some("content_block_delta"), delta).unwrap(),
            vec![ChatEvent::Delta("Hi".into())]
        );
        let end =
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}"#;
        assert_eq!(d.feed(Some("message_delta"), end).unwrap().len(), 2);
        let err = r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
        assert_eq!(
            d.feed(Some("error"), err).unwrap_err().kind,
            ErrorKind::Unavailable
        );
        assert!(d.feed(Some("ping"), "{}").unwrap().is_empty());
    }

    #[test]
    fn assembles_tool_use_blocks() {
        let mut d = EventDecoder::default();
        d.feed(None, r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"get_weather","input":{}}}"#).unwrap();
        d.feed(None, r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"city\": \"Par"}}"#).unwrap();
        d.feed(None, r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"is\"}"}}"#).unwrap();
        let e = d
            .feed(None, r#"{"type":"content_block_stop","index":1}"#)
            .unwrap();
        assert_eq!(
            e,
            vec![ChatEvent::ToolCall {
                id: "toolu_1".into(),
                name: "get_weather".into(),
                arguments: json!({"city": "Paris"}),
                signature: None
            }]
        );
        assert_eq!(
            d.feed(None, r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"The sky first."}}"#).unwrap(),
            vec![ChatEvent::Thought("The sky first.".into())]
        );
        // A text block stop emits nothing.
        assert!(
            d.feed(None, r#"{"type":"content_block_stop","index":0}"#)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn request_body_uses_content_blocks() {
        let req = ChatRequest {
            model: "claude-test".into(),
            system: None,
            context: None,
            reuse_history: false,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages: vec![
                ChatMessage {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        id: "toolu_1".into(),
                        name: "lookup".into(),
                        arguments: json!({"q": 1}),
                        signature: None,
                    }],
                },
                ChatMessage {
                    role: Role::User,
                    parts: vec![
                        Part::Text { text: "and?".into() },
                        Part::ToolResult {
                            call_id: "toolu_1".into(),
                            name: "lookup".into(),
                            content: "denied".into(),
                            is_error: true,
                        },
                        Part::Image {
                            mime: "image/jpeg".into(),
                            data: "QQ==".into(),
                        },
                    ],
                },
            ],
            max_tokens: 50,
            temperature: None,
            tools: vec![ToolSpec {
                name: "lookup".into(),
                description: "d".into(),
                parameters: json!({"type": "object"}),
            }],
        };
        let b = body(&req);
        assert_eq!(b["messages"][0]["content"][0]["type"], "tool_use");
        assert_eq!(b["messages"][1]["content"][0]["type"], "tool_result");
        assert_eq!(b["messages"][1]["content"][0]["is_error"], true);
        assert_eq!(
            b["messages"][1]["content"][2]["source"]["media_type"],
            "image/jpeg"
        );
        assert_eq!(b["tools"][0]["input_schema"]["type"], "object");
        // Mid-loop: the last block is a cache breakpoint.
        assert_eq!(
            b["messages"][1]["content"][2]["cache_control"]["type"],
            "ephemeral"
        );
    }

    #[test]
    fn stable_system_text_is_cached_and_the_note_is_not() {
        let req = ChatRequest {
            model: "claude-test".into(),
            system: Some("You are Vega.".into()),
            context: Some("Today is Monday.".into()),
            reuse_history: false,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages: vec![ChatMessage::text(Role::User, "hi")],
            max_tokens: 50,
            temperature: None,
            tools: vec![],
        };
        let b = body(&req);
        let system = b["system"][0]["text"].as_str().unwrap();
        assert!(system.starts_with("You are Vega.") && !system.contains("Monday"));
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(b["system"].as_array().unwrap().len(), 1);
        // The first message of a conversation writes no breakpoint on the messages.
        let content = b["messages"][0]["content"].as_array().unwrap();
        assert_eq!(content[0]["text"], "hi");
        assert!(content[1]["text"].as_str().unwrap().contains("Today is Monday."));
        assert!(content.iter().all(|c| c.get("cache_control").is_none()));
    }

    #[test]
    fn cache_writes_count_as_input() {
        let mut d = EventDecoder::default();
        let start = r#"{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":5,"cache_creation_input_tokens":100}}}"#;
        assert_eq!(
            d.feed(Some("message_start"), start).unwrap(),
            vec![ChatEvent::Usage(Usage {
                input_tokens: 115,
                output_tokens: 0,
                cached_input_tokens: 5,
                cache_write_input_tokens: 100,
                reasoning_tokens: 0,
            })]
        );
    }
}
