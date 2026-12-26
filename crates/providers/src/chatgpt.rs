//! A ChatGPT plan (ADR-0070): OpenAI's Responses API with the access token of the person's
//! ChatGPT sign-in, as OpenAI documents it for open-source apps
//! (developers.openai.com/siwc/token-sharing-open-source/models-and-inference and
//! .../preview-limitations):
//!
//! - only `POST /v1/responses`, with `store: false` and `stream: true`, the whole history in
//!   `input` (no `previous_response_id`), the instructions in `instructions` (no system message);
//! - none of the fields the plan refuses (`temperature`, `max_output_tokens`, `metadata`...);
//! - the tools grouped in one namespace;
//! - models from `GET /v1/models` (`models[]`, those with `visibility: "list"`, in their order);
//! - a request succeeds only once `response.completed` arrives; the plan's usage limit stops it
//!   with a link to ChatGPT's usage settings.
//!
//! The token comes from a [`crate::TokenSource`] for each request, so a run longer than the
//! token's hour keeps going on a renewed one.

use bragnan_net::reqwest::header;
use serde_json::{Value, json};

use crate::http::{self, Decoder};
use crate::prompt::lay_out;
use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, Endpoint, ErrorKind,
    MAX_TOOL_ARGUMENT_BYTES, ModelInfo, Part, ProviderConfig, ProviderError, ProviderKind, Role, TokenSource,
    Usage, endpoint, parse_arguments,
};

/// The namespace Bragnan's tools are grouped in.
pub const NAMESPACE: &str = "bragnan";
/// Where people see and change what apps use of their plan.
pub const USAGE_URL: &str = "https://chatgpt.com/settings/usage";

pub struct ChatgptPlan {
    endpoint: Endpoint,
    token: TokenSource,
}

impl ChatgptPlan {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        let token = cfg.token.clone().ok_or_else(sign_in_again)?;
        Ok(Self {
            endpoint: endpoint(&cfg)?,
            token,
        })
    }

    async fn headers(&self) -> Result<(header::HeaderMap, zeroize::Zeroizing<String>), ProviderError> {
        let token = (self.token)().await?;
        let mut h = header::HeaderMap::new();
        let mut v = header::HeaderValue::from_str(&format!("Bearer {}", token.as_str()))
            .map_err(|_| ProviderError::new(ErrorKind::Auth, "the sign-in token is not valid"))?;
        v.set_sensitive(true);
        h.insert(header::AUTHORIZATION, v);
        Ok((h, token))
    }
}

pub(crate) fn sign_in_again() -> ProviderError {
    ProviderError::new(
        ErrorKind::Auth,
        "the ChatGPT sign-in is missing or no longer valid: continue with ChatGPT again in My Bragnan → Models",
    )
}

/// The plan's own errors, in words a person can act on.
fn plan_error(code: &str, fallback: ProviderError) -> ProviderError {
    match code {
        "subscription_sharing_usage_limit_exceeded" => ProviderError::new(
            ErrorKind::Quota,
            format!("your ChatGPT plan's usage limit for apps is reached (manage it at {USAGE_URL})"),
        ),
        "subscription_sharing_user_not_eligible" => ProviderError::new(
            ErrorKind::Auth,
            "this ChatGPT account or workspace cannot use its plan in other apps",
        ),
        "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => {
            ProviderError::new(
                ErrorKind::Unavailable,
                "ChatGPT could not check the plan's usage just now; try again later",
            )
        }
        "subscription_sharing_invalid_user" => sign_in_again(),
        "subscription_sharing_unsupported_capability" => ProviderError::new(
            ErrorKind::Unsupported,
            "the ChatGPT plan does not support part of this request (a model, tool or input)",
        ),
        _ => fallback,
    }
}

/// Recognizes the plan's error codes in an HTTP error.
fn with_plan_codes(e: ProviderError) -> ProviderError {
    const CODES: [&str; 6] = [
        "subscription_sharing_usage_limit_exceeded",
        "subscription_sharing_user_not_eligible",
        "subscription_sharing_usage_unavailable",
        "subscription_sharing_user_unavailable",
        "subscription_sharing_invalid_user",
        "subscription_sharing_unsupported_capability",
    ];
    match CODES.iter().find(|c| e.message.contains(*c)) {
        Some(code) => plan_error(code, e),
        None => e,
    }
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
pub(crate) fn body(req: &ChatRequest) -> Value {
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
                if !text.is_empty() {
                    input.push(json!({
                        "type": "message",
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": text }],
                    }));
                }
                for p in &m.parts {
                    if let Part::ToolCall {
                        id, name, arguments, ..
                    } = p
                    {
                        input.push(json!({
                            "type": "function_call",
                            "call_id": id,
                            "name": name,
                            "namespace": NAMESPACE,
                            "arguments": match arguments {
                                Value::String(raw) => raw.clone(),
                                v => v.to_string(),
                            },
                        }));
                    }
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
    if let Some(level) = req.thinking.filter(|_| !req.brief) {
        b["reasoning"] = json!({ "effort": level.word() });
    }
    if let Some(s) = &layout.system {
        b["instructions"] = json!(s);
    }
    if !req.tools.is_empty() {
        b["tools"] = json!([{
            "type": "namespace",
            "name": NAMESPACE,
            "description": "Tools of Bragnan, the person's assistant.",
            "tools": req.tools.iter().map(|t| json!({
                "type": "function",
                "name": t.name,
                "description": t.description,
                "parameters": t.parameters,
            })).collect::<Vec<_>>(),
        }]);
    }
    b
}

/// Responses streaming events.
#[derive(Default)]
pub(crate) struct ResponsesDecoder {
    called: bool,
    finished: bool,
}

fn usage(response: &Value) -> Option<ChatEvent> {
    let u = response.get("usage").filter(|u| !u.is_null())?;
    let n = |p: &str| u.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    Some(ChatEvent::Usage(Usage {
        input_tokens: n("/input_tokens"),
        output_tokens: n("/output_tokens"),
        cached_input_tokens: n("/input_tokens_details/cached_tokens"),
        cache_write_input_tokens: 0,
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
    plan_error(
        code,
        ProviderError::new(ErrorKind::Unavailable, format!("{code}: {message}")),
    )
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
            "response.output_text.delta" => {
                if let Some(d) = v.get("delta").and_then(Value::as_str).filter(|d| !d.is_empty()) {
                    out.push(ChatEvent::Delta(d.to_owned()));
                }
            }
            "response.output_item.done" => {
                let item = &v["item"];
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
                            signature: None,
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

impl ChatProvider for ChatgptPlan {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Chatgpt
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let url = self.endpoint.join("responses")?;
            let (headers, token) = self.headers().await?;
            http::stream_sse(
                &self.endpoint,
                url,
                headers,
                body(&req),
                Some(token),
                Box::new(ResponsesDecoder::default()),
            )
            .await
            .map_err(with_plan_codes)
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            let (headers, token) = self.headers().await?;
            let v = http::get_json(&self.endpoint, "models", headers, &Some(token))
                .await
                .map_err(with_plan_codes)?;
            // In the server's order, those meant to be listed.
            Ok(v.get("models")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter(|m| m.get("visibility").and_then(Value::as_str) == Some("list"))
                        .filter_map(|m| {
                            Some(ModelInfo {
                                uses: vec![crate::ModelUse::Chat],
                                id: m.get("slug")?.as_str()?.to_owned(),
                                display_name: m
                                    .get("display_name")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned),
                                context_window: m.get("context_window").and_then(Value::as_u64),
                                sees: None,
                                thinking: crate::thinking::listed(ProviderKind::Chatgpt, m),
                                ..ModelInfo::default()
                            })
                        })
                        .collect()
                })
                .unwrap_or_default())
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{ChatMessage, ToolSpec};

    fn request() -> ChatRequest {
        ChatRequest {
            model: "gpt-test".into(),
            system: Some("Be brief.".into()),
            context: Some("Today is Friday.".into()),
            reuse_history: true,
            brief: false,
            thinking: None,
            session: None,
            messages: vec![
                ChatMessage {
                    role: Role::User,
                    parts: vec![
                        Part::Text {
                            text: "What time is it?".into(),
                        },
                        Part::Image {
                            mime: "image/png".into(),
                            data: "AAAA".into(),
                        },
                    ],
                },
                ChatMessage {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        id: "call_1".into(),
                        name: "get_time".into(),
                        arguments: json!({ "zone": "UTC" }),
                        signature: None,
                    }],
                },
                ChatMessage {
                    role: Role::User,
                    parts: vec![Part::ToolResult {
                        call_id: "call_1".into(),
                        name: "get_time".into(),
                        content: "12:00".into(),
                        is_error: false,
                    }],
                },
            ],
            max_tokens: 1000,
            temperature: Some(0.2),
            tools: vec![ToolSpec {
                name: "get_time".into(),
                description: "The time.".into(),
                parameters: json!({ "type": "object" }),
            }],
        }
    }

    #[test]
    fn requests_follow_the_plans_rules() {
        let b = body(&request());
        assert_eq!(b["store"], false);
        assert_eq!(b["stream"], true);
        for refused in [
            "temperature",
            "max_output_tokens",
            "previous_response_id",
            "metadata",
            "user",
        ] {
            assert!(b.get(refused).is_none(), "{refused}");
        }
        assert!(b["instructions"].as_str().unwrap().starts_with("Be brief."));
        let input = b["input"].as_array().unwrap();
        assert!(input.iter().all(|i| i["role"] != "system"));
        assert_eq!(input[0]["content"][0]["type"], "input_text");
        assert_eq!(input[0]["content"][1]["image_url"], "data:image/png;base64,AAAA");
        // The note of the latest request goes at its end.
        assert!(
            input[0]["content"][2]["text"]
                .as_str()
                .unwrap()
                .contains("Today is Friday.")
        );
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["namespace"], NAMESPACE);
        assert_eq!(input[1]["arguments"], r#"{"zone":"UTC"}"#);
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(b["tools"][0]["type"], "namespace");
        assert_eq!(b["tools"][0]["tools"][0]["name"], "get_time");
    }

    #[test]
    fn streams_end_only_when_completed() {
        let mut d = ResponsesDecoder::default();
        let out = d
            .feed(None, r#"{"type":"response.output_text.delta","delta":"Hi"}"#)
            .unwrap();
        assert_eq!(out, vec![ChatEvent::Delta("Hi".into())]);
        assert!(d.incomplete().is_some());
        let out = d
            .feed(
                None,
                r#"{"type":"response.completed","response":{"usage":{"input_tokens":3,"output_tokens":1}}}"#,
            )
            .unwrap();
        assert!(matches!(out.last(), Some(ChatEvent::Done { finish_reason: Some(r) }) if r == "stop"));
        assert!(d.incomplete().is_none());
    }

    #[test]
    fn the_usage_limit_says_where_to_manage_it() {
        let mut d = ResponsesDecoder::default();
        let e = d
            .feed(
                None,
                r#"{"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"x"}}}"#,
            )
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Quota);
        assert!(e.message.contains(USAGE_URL));
        let e = with_plan_codes(ProviderError::from_status(
            429,
            r#"{"error":{"code":"subscription_sharing_usage_limit_exceeded"}}"#,
            None,
        ));
        assert_eq!(e.kind, ErrorKind::Quota);
    }
}
