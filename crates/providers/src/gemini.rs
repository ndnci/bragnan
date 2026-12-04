//! Google Gemini API, `streamGenerateContent?alt=sse`. The key is sent in the `x-goog-api-key`
//! header (never as a URL parameter). Docs: ai.google.dev/api/generate-content.

use bragnan_net::reqwest::header;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::openai::stream_sse;
use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, Endpoint, ErrorKind, ModelInfo,
    ProviderConfig, ProviderError, ProviderKind, REQUEST_TIMEOUT, Role, Usage, endpoint, network_error,
};

pub struct Gemini {
    endpoint: Endpoint,
    key: Zeroizing<String>,
}

impl Gemini {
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
        h.insert("x-goog-api-key", v);
        Ok(h)
    }

    fn url(&self, path: &str) -> Result<bragnan_net::Url, ProviderError> {
        self.endpoint
            .base
            .join(path)
            .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "invalid base URL"))
    }
}

fn valid_model_id(model: &str) -> bool {
    !model.is_empty()
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

fn body(req: &ChatRequest) -> Value {
    let contents: Vec<Value> = req
        .messages
        .iter()
        .map(|m| {
            let role = match m.role {
                Role::User => "user",
                Role::Assistant => "model",
            };
            json!({ "role": role, "parts": [{ "text": m.content }] })
        })
        .collect();
    let mut gen_cfg = json!({ "maxOutputTokens": req.max_tokens });
    if let Some(t) = req.temperature {
        gen_cfg["temperature"] = json!(t);
    }
    let mut b = json!({ "contents": contents, "generationConfig": gen_cfg });
    if let Some(s) = &req.system {
        b["systemInstruction"] = json!({ "parts": [{ "text": s }] });
    }
    b
}

pub(crate) fn parse_chunk(_event: Option<&str>, data: &str) -> Result<Vec<ChatEvent>, ProviderError> {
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
    if let Some(cand) = v.pointer("/candidates/0") {
        if let Some(parts) = cand.pointer("/content/parts").and_then(Value::as_array) {
            for p in parts {
                // Skip "thought" parts: Bragnan never requests nor stores chain-of-thought.
                if p.get("thought").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                if let Some(t) = p.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                    out.push(ChatEvent::Delta(t.to_string()));
                }
            }
        }
        if let Some(r) = cand.get("finishReason").and_then(Value::as_str) {
            out.push(ChatEvent::Done {
                finish_reason: Some(r.to_lowercase()),
            });
        }
    }
    if let Some(u) = v.get("usageMetadata") {
        out.push(ChatEvent::Usage(Usage {
            input_tokens: u.get("promptTokenCount").and_then(Value::as_u64).unwrap_or(0),
            output_tokens: u.get("candidatesTokenCount").and_then(Value::as_u64).unwrap_or(0),
            cached_input_tokens: u
                .get("cachedContentTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        }));
    }
    Ok(out)
}

impl ChatProvider for Gemini {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Gemini
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let model = req
                .model
                .strip_prefix("models/")
                .unwrap_or(&req.model)
                .to_string();
            if !valid_model_id(&model) {
                return Err(ProviderError::new(
                    ErrorKind::ModelNotFound,
                    "invalid model identifier",
                ));
            }
            let url = self.url(&format!("models/{model}:streamGenerateContent?alt=sse"))?;
            let client = bragnan_net::client_for(&url, self.endpoint.policy, REQUEST_TIMEOUT).await?;
            stream_sse(
                client,
                url,
                self.headers()?,
                body(&req),
                Some(self.key.clone()),
                parse_chunk,
            )
            .await
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            let url = self.url("models?pageSize=200")?;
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
            Ok(v.get("models")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter(|m| {
                            m.get("supportedGenerationMethods")
                                .and_then(Value::as_array)
                                .is_some_and(|s| s.iter().any(|x| x == "generateContent"))
                        })
                        .filter_map(|m| {
                            Some(ModelInfo {
                                id: m.get("name")?.as_str()?.trim_start_matches("models/").to_string(),
                                display_name: m
                                    .get("displayName")
                                    .and_then(Value::as_str)
                                    .map(str::to_string),
                                context_window: m.get("inputTokenLimit").and_then(Value::as_u64),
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
    fn parses_chunks_and_skips_thoughts() {
        let c = r#"{"candidates":[{"content":{"parts":[{"text":"plan","thought":true},{"text":"Hello"}]},"finishReason":"STOP"}],
                    "usageMetadata":{"promptTokenCount":9,"candidatesTokenCount":2}}"#;
        let e = parse_chunk(None, c).unwrap();
        assert_eq!(e[0], ChatEvent::Delta("Hello".into()));
        assert_eq!(
            e[1],
            ChatEvent::Done {
                finish_reason: Some("stop".into())
            }
        );
        assert_eq!(
            e[2],
            ChatEvent::Usage(Usage {
                input_tokens: 9,
                output_tokens: 2,
                cached_input_tokens: 0
            })
        );
    }

    #[test]
    fn model_ids_cannot_inject_paths() {
        assert!(valid_model_id("gemini-2.5-flash"));
        assert!(!valid_model_id("../../x"));
        assert!(!valid_model_id("a?key=1"));
    }
}
