//! OpenAI's Responses API, for a key of the API and for a ChatGPT plan (ADR-0070, ADR-0174). Nothing is kept at OpenAI
//! (`store: false`): the whole history is sent each time.
//!
//! With a key, what a model thought before it called a tool goes back with the call, sealed by OpenAI
//! (developers.openai.com/api/docs/guides/reasoning): Bragnan cannot read it, and keeps it with the call only.

use serde_json::{Value, json};

use crate::chatgpt::{NAMESPACE, plan_error};
use crate::http::Decoder;
use crate::prompt::lay_out;
use crate::thinking::{by_name, shown_when_asked};
use crate::{
    ChatEvent, ChatRequest, ErrorKind, MAX_TOOL_ARGUMENT_BYTES, Part, ProviderError, ProviderKind, Role,
    Usage, parse_arguments,
};

/// Whose access a request is sent with: the two do not take the same fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    Key,
    Plan,
}

/// What starts the mark of a call made by OpenAI: the mark of another service is never sent to it, nor its own
/// to another one.
pub(crate) const MARK: &str = "openai:";
/// A longer thought does not go back: the model thinks again.
const MAX_THOUGHTS_BYTES: usize = 512 * 1024;

/// What came before a call in the same answer, to give back with it, in its order: the sealed thoughts as they came,
/// and where the words were, with whether they were said on the way or are the answer.
#[derive(Debug, Default)]
struct Before(Vec<Value>);

impl Before {
    fn keep(&mut self, item: &Value) {
        match item["type"].as_str() {
            Some("reasoning") if item["encrypted_content"].is_string() => self.0.push(item.clone()),
            Some("message") => self.0.push(json!({ "type": "message", "phase": item["phase"] })),
            _ => {}
        }
    }

    fn write(self) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        let said = Value::Array(self.0).to_string();
        (said.len() <= MAX_THOUGHTS_BYTES).then(|| format!("{MARK}{said}"))
    }

    fn read(mark: Option<&str>) -> Vec<Value> {
        mark.and_then(|m| m.strip_prefix(MARK))
            .and_then(|m| serde_json::from_str(m).ok())
            .unwrap_or_default()
    }
}

/// What the assistant said, as it goes back.
fn words(text: &str, phase: &Value) -> Value {
    let mut said = json!({
        "type": "message",
        "role": "assistant",
        "content": [{ "type": "output_text", "text": text }],
    });
    if phase.is_string() {
        said["phase"] = phase.clone();
    }
    said
}

fn user_content(parts: &[&Part], note: Option<&str>) -> Vec<Value> {
    let mut content: Vec<Value> = parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } => Some(json!({ "type": "input_text", "text": text })),
            Part::Image { mime, data } => Some(json!({
                "type": "input_image",
                "image_url": format!("data:{mime};base64,{data}"),
            })),
            _ => None,
        })
        .collect();
    if let Some(n) = note {
        content.push(json!({ "type": "input_text", "text": n }));
    }
    content
}

/// The Responses request for a chat request.
pub(crate) fn body(req: &ChatRequest, by: By) -> Value {
    let layout = lay_out(req);
    let mut input = Vec::with_capacity(layout.messages.len() + 1);
    for (i, m) in layout.messages.iter().enumerate() {
        match m.role {
            Role::User => {
                for p in &m.parts {
                    if let Part::ToolResult { call_id, content, .. } = p {
                        input.push(
                            json!({ "type": "function_call_output", "call_id": call_id, "output": content }),
                        );
                    }
                }
                let rest: Vec<&Part> = m
                    .parts
                    .iter()
                    .filter(|p| matches!(p, Part::Text { .. } | Part::Image { .. }))
                    .collect();
                let note = layout.note_for(i);
                if !rest.is_empty() || note.is_some() {
                    input.push(
                        json!({ "type": "message", "role": "user", "content": user_content(&rest, note) }),
                    );
                }
            }
            Role::Assistant => {
                let text = m.text_content();
                let mut said = text.is_empty();
                let start = input.len();
                for p in &m.parts {
                    if let Part::ToolCall {
                        id,
                        name,
                        arguments,
                        signature,
                    } = p
                    {
                        for item in Before::read(signature.as_deref().filter(|_| by == By::Key)) {
                            if item["type"] != "message" {
                                input.push(item);
                            } else if !std::mem::replace(&mut said, true) {
                                input.push(words(&text, &item["phase"]));
                            }
                        }
                        let mut call = json!({
                            "type": "function_call",
                            "call_id": id,
                            "name": name,
                            "arguments": match arguments {
                                Value::String(raw) => raw.clone(),
                                v => v.to_string(),
                            },
                        });
                        if by == By::Plan {
                            call["namespace"] = json!(NAMESPACE);
                        }
                        input.push(call);
                    }
                }
                if !said {
                    input.insert(start, words(&text, &Value::Null));
                }
            }
        }
    }
    let mut b = json!({
        "model": req.model,
        "input": input,
        "store": false,
        "stream": true,
    });
    let knows = match by {
        By::Key => by_name(ProviderKind::Openai, &req.model),
        By::Plan => None,
    };
    let level = if req.brief {
        // A title or a sort: as little thinking as the model allows, where that is known.
        knows.as_ref().and_then(|k| k.levels.first().copied())
    } else {
        req.thinking
    };
    if let Some(level) = level {
        b["reasoning"] = json!({ "effort": level.word() });
    }
    let kind = match by {
        By::Key => ProviderKind::Openai,
        By::Plan => ProviderKind::Chatgpt,
    };
    if req.show_thoughts && !req.brief && shown_when_asked(kind, &req.model) {
        b["reasoning"]["summary"] = json!("auto");
    }
    if by == By::Key {
        b["max_output_tokens"] = json!(req.max_tokens);
        // The models that think refuse it.
        if let Some(t) = req.temperature.filter(|_| knows.is_none()) {
            b["temperature"] = json!(t);
        }
    }
    if let Some(s) = &layout.system {
        b["instructions"] = json!(s);
    }
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                let mut tool = json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                });
                if by == By::Key {
                    // Left out, OpenAI rewrites the schema and asks for every optional argument.
                    tool["strict"] = json!(false);
                }
                tool
            })
            .collect();
        b["tools"] = match by {
            By::Key => Value::Array(tools),
            By::Plan => json!([{
                "type": "namespace",
                "name": NAMESPACE,
                "description": "Tools of Bragnan, the person's assistant.",
                "tools": tools,
            }]),
        };
    }
    b
}

/// Responses streaming events.
pub(crate) struct ResponsesDecoder {
    by: By,
    called: bool,
    finished: bool,
    before: Before,
}

impl ResponsesDecoder {
    pub fn new(by: By) -> Self {
        Self {
            by,
            called: false,
            finished: false,
            before: Before::default(),
        }
    }
}

fn usage(response: &Value) -> Option<ChatEvent> {
    let u = response.get("usage").filter(|u| !u.is_null())?;
    let n = |p: &str| u.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    Some(ChatEvent::Usage(Usage {
        input_tokens: n("/input_tokens"),
        output_tokens: n("/output_tokens"),
        cached_input_tokens: n("/input_tokens_details/cached_tokens"),
        cache_write_input_tokens: n("/input_tokens_details/cache_write_tokens"),
        reasoning_tokens: n("/output_tokens_details/reasoning_tokens"),
    }))
}

fn failure(error: Option<&Value>) -> ProviderError {
    let code = error
        .and_then(|e| e.get("code"))
        .and_then(Value::as_str)
        .unwrap_or("unknown_error");
    let message: String = error
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("the request failed")
        .chars()
        .take(300)
        .collect();
    let kind = match code {
        "rate_limit_exceeded" => ErrorKind::RateLimited,
        "insufficient_quota" => ErrorKind::Quota,
        "context_length_exceeded" | "invalid_prompt" | "invalid_request_error" => ErrorKind::BadRequest,
        _ => ErrorKind::Unavailable,
    };
    plan_error(code, ProviderError::new(kind, format!("{code}: {message}")))
}

impl Decoder for ResponsesDecoder {
    fn feed(&mut self, event: Option<&str>, data: &str) -> Result<Vec<ChatEvent>, ProviderError> {
        let v: Value = serde_json::from_str(data)
            .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unexpected streaming payload"))?;
        let kind = v
            .get("type")
            .and_then(Value::as_str)
            .or(event)
            .unwrap_or_default();
        let mut out = Vec::new();
        match kind {
            // A refusal is what the model has to say.
            "response.output_text.delta" | "response.refusal.delta" => {
                if let Some(d) = v.get("delta").and_then(Value::as_str).filter(|d| !d.is_empty()) {
                    out.push(ChatEvent::Delta(d.to_owned()));
                }
            }
            // What it thinks is sealed; a summary of it, in several parts, is for people.
            "response.reasoning_summary_text.delta" => {
                if let Some(d) = v.get("delta").and_then(Value::as_str).filter(|d| !d.is_empty()) {
                    out.push(ChatEvent::Thought(d.to_owned()));
                }
            }
            "response.reasoning_summary_part.done" => out.push(ChatEvent::Thought("\n\n".into())),
            "response.output_item.done" => {
                let item = &v["item"];
                if self.by == By::Key {
                    self.before.keep(item);
                }
                if item["type"] == "function_call" {
                    let args = item["arguments"].as_str().unwrap_or_default();
                    if args.len() > MAX_TOOL_ARGUMENT_BYTES {
                        return Err(ProviderError::new(
                            ErrorKind::Protocol,
                            "tool call arguments are too large",
                        ));
                    }
                    let name = item["name"].as_str().unwrap_or_default();
                    let id = item["call_id"].as_str().unwrap_or_default();
                    if !name.is_empty() {
                        self.called = true;
                        out.push(ChatEvent::ToolCall {
                            id: if id.is_empty() {
                                "call_0".into()
                            } else {
                                id.to_owned()
                            },
                            name: name.to_owned(),
                            arguments: parse_arguments(args),
                            signature: std::mem::take(&mut self.before).write(),
                        });
                    }
                }
            }
            "response.completed" => {
                self.finished = true;
                out.extend(usage(&v["response"]));
                out.push(ChatEvent::Done {
                    finish_reason: Some(if self.called { "tool_calls" } else { "stop" }.into()),
                });
            }
            "response.incomplete" => {
                self.finished = true;
                out.extend(usage(&v["response"]));
                let reason = v
                    .pointer("/response/incomplete_details/reason")
                    .and_then(Value::as_str)
                    .unwrap_or("incomplete");
                out.push(ChatEvent::Done {
                    finish_reason: Some(
                        if reason == "max_output_tokens" {
                            "length"
                        } else {
                            reason
                        }
                        .into(),
                    ),
                });
            }
            "response.failed" => return Err(failure(v.pointer("/response/error"))),
            "error" => return Err(failure(Some(v.get("error").unwrap_or(&v)))),
            _ => {}
        }
        Ok(out)
    }

    fn incomplete(&self) -> Option<ProviderError> {
        (!self.finished).then(|| {
            ProviderError::new(
                ErrorKind::Unavailable,
                "the answer stopped before it was complete",
            )
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::thinking::Level;
    use crate::{ChatMessage, ToolSpec};

    fn request(messages: Vec<ChatMessage>) -> ChatRequest {
        ChatRequest {
            model: "gpt-6-luna".into(),
            system: Some("Be brief.".into()),
            context: None,
            reuse_history: true,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages,
            max_tokens: 900,
            temperature: None,
            tools: vec![ToolSpec {
                name: "get_time".into(),
                description: "The time".into(),
                parameters: json!({ "type": "object", "properties": { "zone": { "type": "string" } } }),
            }],
        }
    }

    fn feed(d: &mut ResponsesDecoder, v: &Value) -> Vec<ChatEvent> {
        d.feed(None, &v.to_string()).unwrap()
    }

    #[test]
    fn with_a_key_tools_are_plain_and_keep_their_optional_arguments() {
        let mut req = request(vec![ChatMessage::text(Role::User, "What time is it?")]);
        let b = body(&req, By::Key);
        assert_eq!(
            (&b["store"], &b["max_output_tokens"]),
            (&json!(false), &json!(900))
        );
        assert_eq!(b["tools"][0]["type"], "function");
        assert_eq!(b["tools"][0]["strict"], false);
        assert!(b.get("reasoning").is_none() && b.get("messages").is_none(), "{b}");
        req.thinking = Some(Level::High);
        assert_eq!(body(&req, By::Key)["reasoning"]["effort"], "high");
        req.brief = true;
        assert_eq!(body(&req, By::Key)["reasoning"]["effort"], "none");
        // Nothing is known of this one: it is not asked.
        req.model = "gpt-9".into();
        assert!(body(&req, By::Key).get("reasoning").is_none());
    }

    #[test]
    fn what_it_thought_before_a_call_goes_back_with_it() {
        let mut d = ResponsesDecoder::new(By::Key);
        let done = |item: Value| json!({ "type": "response.output_item.done", "item": item });
        let thought =
            json!({ "type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "sealed" });
        assert!(feed(&mut d, &done(thought.clone())).is_empty());
        let said = json!({ "type": "message", "role": "assistant", "phase": "commentary", "content": [] });
        feed(&mut d, &done(said));
        let call = json!({ "type": "function_call", "call_id": "c1", "name": "get_time", "arguments": "{}" });
        let events = feed(&mut d, &done(call.clone()));
        let [
            ChatEvent::ToolCall {
                id,
                name,
                arguments,
                signature,
            },
        ] = &events[..]
        else {
            panic!("{events:?}")
        };
        assert!(signature.as_deref().unwrap().starts_with(MARK));
        let turn = |signature: Option<String>| {
            request(vec![
                ChatMessage::text(Role::User, "What time is it?"),
                ChatMessage {
                    role: Role::Assistant,
                    parts: vec![
                        Part::Text {
                            text: "I look.".into(),
                        },
                        Part::ToolCall {
                            id: id.clone(),
                            name: name.clone(),
                            arguments: arguments.clone(),
                            signature,
                        },
                    ],
                },
            ])
        };
        let b = body(&turn(signature.clone()), By::Key);
        assert_eq!(b["input"][1], thought);
        assert_eq!(b["input"][2]["phase"], "commentary");
        assert_eq!(b["input"][3], call);
        // The mark of another service is not sent.
        let b = body(&turn(Some("sig==".into())), By::Key);
        assert_eq!(b["input"][1]["content"][0]["text"], "I look.");
        assert_eq!(b["input"][2], call);
        // The next call of the same answer does not repeat it.
        let again = feed(&mut d, &done(call.clone()));
        assert!(
            matches!(&again[0], ChatEvent::ToolCall { signature: None, .. }),
            "{again:?}"
        );
    }

    #[test]
    fn an_answer_that_fails_says_what_can_be_done() {
        let fails = |code: &str| {
            let v = json!({ "type": "response.failed", "response": { "error": { "code": code, "message": "No." } } });
            ResponsesDecoder::new(By::Key)
                .feed(None, &v.to_string())
                .unwrap_err()
                .kind
        };
        assert_eq!(fails("rate_limit_exceeded"), ErrorKind::RateLimited);
        assert_eq!(fails("insufficient_quota"), ErrorKind::Quota);
        assert_eq!(fails("server_error"), ErrorKind::Unavailable);
    }
}
