//! Anthropic Messages API (streaming). Docs: docs.anthropic.com/en/api/messages-streaming.

use bragnan_net::reqwest::header;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::openai::stream_sse;
use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, Endpoint, ErrorKind, ModelInfo,
    ProviderConfig, ProviderError, ProviderKind, REQUEST_TIMEOUT, Role, Usage, endpoint, network_error,
};

const API_VERSION: &str = "2023-06-01";

pub struct Anthropic {
    endpoint: Endpoint,
    key: Zeroizing<String>,
}

impl Anthropic {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        let endpoint = endpoint(&cfg)?;
        let key = cfg
            .api_key
            .ok_or_else(|| ProviderError::new(ErrorKind::Auth, "an API key is required"))?;
        Ok(Self { endpoint, key })
    }

    fn headers(&self) -> Result<header::HeaderMap, ProviderError> {
        let mut h = header::HeaderMap::new();
        let mut v = header::HeaderValue::from_str(self.key.as_str())
            .map_err(|_| ProviderError::new(ErrorKind::Auth, "the API key contains invalid characters"))?;
        v.set_sensitive(true);
        h.insert("x-api-key", v);
        h.insert("anthropic-version", header::HeaderValue::from_static(API_VERSION));
        Ok(h)
    }

    fn url(&self, path: &str) -> Result<bragnan_net::Url, ProviderError> {
        self.endpoint
            .base
            .join(path)
            .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "invalid base URL"))
    }
}

fn body(req: &ChatRequest) -> Value {
    let messages: Vec<Value> = req
        .messages
        .iter()
        .map(|m| {
            let role = match m.role {
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            json!({ "role": role, "content": m.content })
        })
        .collect();
    let mut b =
        json!({ "model": req.model, "messages": messages, "max_tokens": req.max_tokens, "stream": true });
    if let Some(s) = &req.system {
        b["system"] = json!(s);
    }
    if let Some(t) = req.temperature {
        b["temperature"] = json!(t);
    }
    b
}

pub(crate) fn parse_event(event: Option<&str>, data: &str) -> Result<Vec<ChatEvent>, ProviderError> {
    let v: Value = serde_json::from_str(data)
        .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unexpected streaming payload"))?;
    let kind = event
        .or_else(|| v.get("type").and_then(Value::as_str))
        .unwrap_or("");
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
            vec![ChatEvent::Usage(Usage {
                input_tokens: input + cached,
                output_tokens: 0,
                cached_input_tokens: cached,
            })]
        }
        "content_block_delta" => match v.pointer("/delta/text").and_then(Value::as_str) {
            Some(t) if !t.is_empty() => vec![ChatEvent::Delta(t.to_string())],
            _ => vec![],
        },
        "message_delta" => {
            let mut out = Vec::new();
            if let Some(o) = v.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                out.push(ChatEvent::Usage(Usage {
                    input_tokens: 0,
                    output_tokens: o,
                    cached_input_tokens: 0,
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

impl ChatProvider for Anthropic {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let url = self.url("messages")?;
            let client = bragnan_net::client_for(&url, self.endpoint.policy, REQUEST_TIMEOUT).await?;
            stream_sse(
                client,
                url,
                self.headers()?,
                body(&req),
                Some(self.key.clone()),
                parse_event,
            )
            .await
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            let url = self.url("models?limit=100")?;
            let client =
                bragnan_net::client_for(&url, self.endpoint.policy, std::time::Duration::from_secs(30))
                    .await?;
            let res = client
                .get(url)
                .headers(self.headers()?)
                .send()
                .await
                .map_err(|e| network_error(&e))?;
            let status = res.status();
            let text = res.text().await.map_err(|e| network_error(&e))?;
            if !status.is_success() {
                return Err(ProviderError::from_status(
                    status.as_u16(),
                    &text,
                    Some(self.key.as_str()),
                ));
            }
            let v: Value = serde_json::from_str(&text)
                .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unexpected model list"))?;
            Ok(v.get("data")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|m| {
                            Some(ModelInfo {
                                id: m.get("id")?.as_str()?.to_string(),
                                display_name: m
                                    .get("display_name")
                                    .and_then(Value::as_str)
                                    .map(str::to_string),
                                context_window: None,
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

    #[test]
    fn parses_stream_events() {
        let start =
            r#"{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":5}}}"#;
        assert_eq!(
            parse_event(Some("message_start"), start).unwrap(),
            vec![ChatEvent::Usage(Usage {
                input_tokens: 15,
                output_tokens: 0,
                cached_input_tokens: 5
            })]
        );
        let delta = r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}"#;
        assert_eq!(
            parse_event(Some("content_block_delta"), delta).unwrap(),
            vec![ChatEvent::Delta("Hi".into())]
        );
        let end =
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}"#;
        assert_eq!(parse_event(Some("message_delta"), end).unwrap().len(), 2);
        let err = r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
        assert_eq!(
            parse_event(Some("error"), err).unwrap_err().kind,
            ErrorKind::Unavailable
        );
        assert!(parse_event(Some("ping"), "{}").unwrap().is_empty());
    }
}
