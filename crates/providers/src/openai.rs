//! OpenAI Chat Completions API (streaming), also spoken by DeepSeek, Mistral, OpenRouter, Ollama
//! (`/v1`) and other compatible servers. Docs: platform.openai.com/docs/api-reference/chat.

use bragnan_net::reqwest::{self, header};
use futures_util::StreamExt;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::sse::SseParser;
use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, Endpoint, ErrorKind, ModelInfo,
    ProviderConfig, ProviderError, ProviderKind, REQUEST_TIMEOUT, Role, Usage, endpoint, network_error,
};

pub struct OpenAiCompatible {
    kind: ProviderKind,
    endpoint: Endpoint,
    key: Option<Zeroizing<String>>,
}

impl OpenAiCompatible {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        Ok(Self {
            kind: cfg.kind,
            endpoint: endpoint(&cfg)?,
            key: cfg.api_key,
        })
    }

    fn url(&self, path: &str) -> Result<bragnan_net::Url, ProviderError> {
        self.endpoint
            .base
            .join(path)
            .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "invalid base URL"))
    }

    fn headers(&self) -> Result<header::HeaderMap, ProviderError> {
        let mut h = header::HeaderMap::new();
        if let Some(k) = self.key.as_ref().filter(|k| !k.is_empty()) {
            let mut v = header::HeaderValue::from_str(&format!("Bearer {}", k.as_str())).map_err(|_| {
                ProviderError::new(ErrorKind::Auth, "the API key contains invalid characters")
            })?;
            v.set_sensitive(true);
            h.insert(header::AUTHORIZATION, v);
        }
        if self.kind == ProviderKind::Openrouter {
            h.insert("X-Title", header::HeaderValue::from_static("Bragnan"));
        }
        Ok(h)
    }
}

pub(crate) fn body(req: &ChatRequest) -> Value {
    let mut messages = Vec::with_capacity(req.messages.len() + 1);
    if let Some(s) = &req.system {
        messages.push(json!({ "role": "system", "content": s }));
    }
    for m in &req.messages {
        let role = match m.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        messages.push(json!({ "role": role, "content": m.content }));
    }
    let mut b = json!({
        "model": req.model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
        "max_tokens": req.max_tokens,
    });
    if let Some(t) = req.temperature {
        b["temperature"] = json!(t);
    }
    b
}

/// Parses one `data:` payload of a chat completion chunk.
pub(crate) fn parse_chunk(data: &str) -> Result<Vec<ChatEvent>, ProviderError> {
    if data.trim() == "[DONE]" {
        return Ok(vec![]);
    }
    let v: Value = serde_json::from_str(data)
        .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unexpected streaming payload"))?;
    if let Some(err) = v.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("provider error");
        return Err(ProviderError::new(
            ErrorKind::Unavailable,
            msg.chars().take(300).collect::<String>(),
        ));
    }
    let mut out = Vec::new();
    if let Some(choice) = v.get("choices").and_then(|c| c.get(0)) {
        if let Some(text) = choice.pointer("/delta/content").and_then(Value::as_str)
            && !text.is_empty()
        {
            out.push(ChatEvent::Delta(text.to_string()));
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            out.push(ChatEvent::Done {
                finish_reason: Some(reason.to_string()),
            });
        }
    }
    if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
        out.push(ChatEvent::Usage(Usage {
            input_tokens: u.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0),
            output_tokens: u.get("completion_tokens").and_then(Value::as_u64).unwrap_or(0),
            cached_input_tokens: u
                .pointer("/prompt_tokens_details/cached_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        }));
    }
    Ok(out)
}

/// Shared streaming loop: POSTs `body`, parses SSE with `parse`, maps errors.
pub(crate) async fn stream_sse(
    client: reqwest::Client,
    url: bragnan_net::Url,
    headers: header::HeaderMap,
    body: Value,
    key: Option<Zeroizing<String>>,
    parse: fn(Option<&str>, &str) -> Result<Vec<ChatEvent>, ProviderError>,
) -> Result<ChatStream, ProviderError> {
    let res = client
        .post(url)
        .headers(headers)
        .header(header::ACCEPT, "text/event-stream")
        .json(&body)
        .send()
        .await
        .map_err(|e| network_error(&e))?;
    let status = res.status();
    if !status.is_success() {
        let text = res.text().await.unwrap_or_default();
        return Err(ProviderError::from_status(
            status.as_u16(),
            &text,
            key.as_deref().map(String::as_str),
        ));
    }
    let mut bytes = res.bytes_stream();
    Ok(Box::pin(async_stream::stream! {
        let mut parser = SseParser::default();
        let mut done = false;
        while let Some(chunk) = bytes.next().await {
            let chunk = match chunk {
                Ok(c) => c,
                Err(e) => { yield Err(network_error(&e)); return; }
            };
            let Ok(messages) = parser.push(&chunk) else {
                yield Err(ProviderError::new(ErrorKind::Protocol, "streaming line too long"));
                return;
            };
            for (event, data) in messages {
                match parse(event.as_deref(), &data) {
                    Ok(events) => for e in events {
                        if matches!(e, ChatEvent::Done { .. }) { done = true; }
                        yield Ok(e);
                    },
                    Err(e) => { yield Err(e); return; }
                }
            }
        }
        if !done {
            yield Ok(ChatEvent::Done { finish_reason: None });
        }
    }))
}

impl ChatProvider for OpenAiCompatible {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let url = self.url("chat/completions")?;
            let client = bragnan_net::client_for(&url, self.endpoint.policy, REQUEST_TIMEOUT).await?;
            stream_sse(
                client,
                url,
                self.headers()?,
                body(&req),
                self.key.clone(),
                |_, d| parse_chunk(d),
            )
            .await
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            let url = self.url("models")?;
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
                    self.key.as_deref().map(String::as_str),
                ));
            }
            let v: Value = serde_json::from_str(&text)
                .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unexpected model list"))?;
            let mut models: Vec<ModelInfo> = v
                .get("data")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|m| {
                            Some(ModelInfo {
                                id: m.get("id")?.as_str()?.to_string(),
                                display_name: m.get("name").and_then(Value::as_str).map(str::to_string),
                                context_window: m.get("context_length").and_then(Value::as_u64),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            models.sort_by(|a, b| a.id.cmp(&b.id));
            Ok(models)
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn parses_deltas_usage_and_done() {
        let e = parse_chunk(r#"{"choices":[{"delta":{"content":"Hel"},"finish_reason":null}]}"#).unwrap();
        assert_eq!(e, vec![ChatEvent::Delta("Hel".into())]);
        let e = parse_chunk(r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#).unwrap();
        assert_eq!(
            e,
            vec![ChatEvent::Done {
                finish_reason: Some("stop".into())
            }]
        );
        let e = parse_chunk(r#"{"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":4}}}"#).unwrap();
        assert_eq!(
            e,
            vec![ChatEvent::Usage(Usage {
                input_tokens: 12,
                output_tokens: 3,
                cached_input_tokens: 4
            })]
        );
        assert!(parse_chunk("[DONE]").unwrap().is_empty());
        assert!(parse_chunk("{not json").is_err());
        assert!(parse_chunk(r#"{"error":{"message":"overloaded"}}"#).is_err());
    }
}
