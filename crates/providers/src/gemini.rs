//! Google Gemini API: `streamGenerateContent?alt=sse` (text, images, function calling),
//! `batchEmbedContents`, and audio transcription through `generateContent` with inline audio.
//! The key is sent in the `x-goog-api-key` header (never as a URL parameter).
//! Docs: ai.google.dev/api/generate-content, ai.google.dev/gemini-api/docs/function-calling,
//! ai.google.dev/api/embeddings, ai.google.dev/gemini-api/docs/audio.

use base64::Engine;
use bragnan_net::reqwest::{self, header};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{self, Decoder, SHORT_TIMEOUT};
use crate::media::{self, Wire};
use crate::prompt::lay_out;
use crate::thinking::shown_when_asked;
use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, CreateRequest, EmbedRequest, Embeddings,
    Endpoint, ErrorKind, ModelInfo, Part, Progress, ProviderConfig, ProviderError, ProviderKind, Role,
    Started, Task, TranscribeRequest, Transcript, Usage, endpoint, uses,
};

/// Inline request data is limited to 20 MB, base64 included.
const MAX_INLINE_AUDIO_BYTES: usize = 14 * 1024 * 1024;
/// Prefix of call ids Bragnan generates when Gemini returns none (never sent back to Gemini).
const LOCAL_ID_PREFIX: &str = "gemini_call_";

pub struct Gemini {
    endpoint: Endpoint,
    key: Option<Zeroizing<String>>,
}

impl Gemini {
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
        h.insert("x-goog-api-key", v);
        Ok(h)
    }

    fn wire(&self) -> Result<Wire<'_>, ProviderError> {
        Ok(Wire {
            kind: ProviderKind::Gemini,
            endpoint: &self.endpoint,
            headers: self.headers()?,
            key: &self.key,
        })
    }
}

fn model_path(model: &str) -> Result<String, ProviderError> {
    let model = model.strip_prefix("models/").unwrap_or(model);
    if valid_model_id(model) {
        Ok(model.to_string())
    } else {
        Err(ProviderError::new(
            ErrorKind::ModelNotFound,
            "invalid model identifier",
        ))
    }
}

fn valid_model_id(model: &str) -> bool {
    !model.is_empty()
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

fn part(p: &Part) -> Value {
    match p {
        Part::Text { text } => json!({ "text": text }),
        Part::Image { mime, data } => json!({ "inlineData": { "mimeType": mime, "data": data } }),
        Part::ToolCall {
            id,
            name,
            arguments,
            signature,
        } => {
            let mut call = json!({
                "name": name,
                "args": if arguments.is_object() { arguments.clone() } else { json!({ "raw": arguments }) },
            });
            if !id.starts_with(LOCAL_ID_PREFIX) {
                call["id"] = json!(id);
            }
            let mut v = json!({ "functionCall": call });
            if let Some(sig) = signature.as_ref().filter(|s| !crate::marked(s)) {
                v["thoughtSignature"] = json!(sig);
            }
            v
        }
        Part::ToolResult {
            call_id,
            name,
            content,
            is_error,
        } => {
            let key = if *is_error { "error" } else { "result" };
            let mut resp = json!({ "name": name, "response": { key: content } });
            if !call_id.starts_with(LOCAL_ID_PREFIX) {
                resp["id"] = json!(call_id);
            }
            json!({ "functionResponse": resp })
        }
    }
}

pub(crate) fn body(req: &ChatRequest) -> Value {
    let layout = lay_out(req);
    let contents: Vec<Value> = layout
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.parts.is_empty())
        .map(|(i, m)| {
            let role = match m.role {
                Role::User => "user",
                Role::Assistant => "model",
            };
            let mut parts: Vec<Value> = m.parts.iter().map(part).collect();
            parts.extend(layout.note_for(i).map(|note| json!({ "text": note })));
            json!({ "role": role, "parts": parts })
        })
        .collect();
    let mut gen_cfg = json!({ "maxOutputTokens": req.max_tokens });
    if let Some(t) = req.temperature {
        gen_cfg["temperature"] = json!(t);
    }
    // ai.google.dev/gemini-api/docs/thinking
    if let Some(level) = req.thinking.filter(|_| !req.brief) {
        gen_cfg["thinkingConfig"] = json!({ "thinkingLevel": level.word() });
    }
    if req.show_thoughts && !req.brief && shown_when_asked(ProviderKind::Gemini, &req.model) {
        gen_cfg["thinkingConfig"]["includeThoughts"] = json!(true);
    }
    let mut b = json!({ "contents": contents, "generationConfig": gen_cfg });
    // Only stable text here: Gemini caches the prefixes that repeat by itself.
    if let Some(s) = &layout.system {
        b["systemInstruction"] = json!({ "parts": [{ "text": s }] });
    }
    if !req.tools.is_empty() {
        let decls: Vec<Value> = req
            .tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "parametersJsonSchema": t.parameters }))
            .collect();
        b["tools"] = json!([{ "functionDeclarations": decls }]);
    }
    b
}

#[derive(Default)]
pub(crate) struct ChunkDecoder {
    calls: usize,
}

impl Decoder for ChunkDecoder {
    fn feed(&mut self, _event: Option<&str>, data: &str) -> Result<Vec<ChatEvent>, ProviderError> {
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
                    let text = p.get("text").and_then(Value::as_str).filter(|t| !t.is_empty());
                    if p.get("thought").and_then(Value::as_bool) == Some(true) {
                        out.extend(text.map(|t| ChatEvent::Thought(t.to_string())));
                    } else if let Some(call) = p.get("functionCall") {
                        let id = call
                            .get("id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("{LOCAL_ID_PREFIX}{}", self.calls));
                        self.calls += 1;
                        out.push(ChatEvent::ToolCall {
                            id,
                            name: call
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            arguments: call.get("args").cloned().unwrap_or_else(|| json!({})),
                            signature: p
                                .get("thoughtSignature")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        });
                    } else if let Some(t) = text {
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
            let get = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
            // Thinking tokens are billed as output but reported apart from the answer.
            let thoughts = get("thoughtsTokenCount");
            out.push(ChatEvent::Usage(Usage {
                input_tokens: get("promptTokenCount"),
                output_tokens: get("candidatesTokenCount") + thoughts,
                cached_input_tokens: get("cachedContentTokenCount"),
                cache_write_input_tokens: 0,
                reasoning_tokens: thoughts,
            }));
        }
        Ok(out)
    }
}

impl ChatProvider for Gemini {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Gemini
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let model = model_path(&req.model)?;
            let url = self
                .endpoint
                .join(&format!("models/{model}:streamGenerateContent?alt=sse"))?;
            http::stream_sse(
                &self.endpoint,
                url,
                self.headers()?,
                body(&req),
                self.key.clone(),
                Box::new(ChunkDecoder::default()),
            )
            .await
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async move {
            let v = http::get_json(&self.endpoint, "models?pageSize=200", self.headers()?, &self.key).await?;
            Ok(v.get("models")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter(|m| {
                            // Video models are asked through another API.
                            let films = m
                                .get("name")
                                .and_then(Value::as_str)
                                .is_some_and(|n| uses::by_name(n) == [crate::ModelUse::Video]);
                            films
                                || m.get("supportedGenerationMethods")
                                    .and_then(Value::as_array)
                                    .is_some_and(|s| {
                                        s.iter().any(|x| x == "generateContent" || x == "embedContent")
                                    })
                        })
                        .filter_map(|m| {
                            let id = m.get("name")?.as_str()?.trim_start_matches("models/").to_string();
                            // The list says the same of a model that writes, draws or sings.
                            let uses = ProviderKind::Gemini.usable(uses::by_name(&id));
                            if uses.is_empty() {
                                return None;
                            }
                            Some(ModelInfo {
                                id,
                                uses,
                                display_name: m
                                    .get("displayName")
                                    .and_then(Value::as_str)
                                    .map(str::to_string),
                                context_window: m.get("inputTokenLimit").and_then(Value::as_u64),
                                sees: None,
                                ..ModelInfo::default()
                            })
                        })
                        .collect()
                })
                .unwrap_or_default())
        })
    }

    fn embed(&self, req: EmbedRequest) -> BoxFuture<'_, Result<Embeddings, ProviderError>> {
        Box::pin(async move {
            let model = model_path(&req.model)?;
            let requests: Vec<Value> = req
                .inputs
                .iter()
                .map(|t| json!({ "model": format!("models/{model}"), "content": { "parts": [{ "text": t }] } }))
                .collect();
            let v = http::post_json(
                &self.endpoint,
                &format!("models/{model}:batchEmbedContents"),
                self.headers()?,
                &json!({ "requests": requests }),
                &self.key,
                SHORT_TIMEOUT,
            )
            .await?;
            parse_embeddings(&v)
        })
    }

    fn transcribe(&self, req: TranscribeRequest) -> BoxFuture<'_, Result<Transcript, ProviderError>> {
        Box::pin(async move {
            if req.audio.len() > MAX_INLINE_AUDIO_BYTES {
                return Err(ProviderError::new(
                    ErrorKind::BadRequest,
                    "Gemini accepts inline audio up to 14 MB",
                ));
            }
            let model = model_path(&req.model)?;
            let mut prompt = String::from("Transcribe this audio verbatim. Answer with the transcript only.");
            if let Some(lang) = req.language.as_deref().filter(|l| l.len() <= 16) {
                prompt.push_str(&format!(" The spoken language is probably {lang}."));
            }
            let audio = base64::engine::general_purpose::STANDARD.encode(&req.audio);
            let body = json!({
                "contents": [{ "role": "user", "parts": [
                    { "inlineData": { "mimeType": req.mime, "data": audio } },
                    { "text": prompt }
                ]}],
                "generationConfig": { "temperature": 0 }
            });
            let v = http::post_json(
                &self.endpoint,
                &format!("models/{model}:generateContent"),
                self.headers()?,
                &body,
                &self.key,
                self.endpoint.patience,
            )
            .await?;
            let text: String = v
                .pointer("/candidates/0/content/parts")
                .and_then(Value::as_array)
                .map(|parts| {
                    parts
                        .iter()
                        .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
                        .filter_map(|p| p.get("text").and_then(Value::as_str))
                        .collect()
                })
                .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "no transcript in the answer"))?;
            Ok(Transcript {
                text: text.trim().to_string(),
            })
        })
    }

    fn create(&self, req: CreateRequest) -> BoxFuture<'_, Result<Started, ProviderError>> {
        Box::pin(async move { media::create(&self.wire()?, &req).await })
    }

    fn follow<'a>(&'a self, task: &'a Task) -> BoxFuture<'a, Result<Progress, ProviderError>> {
        Box::pin(async move { media::follow(&self.wire()?, task).await })
    }

    fn open<'a>(
        &'a self,
        url: &'a str,
        with_key: bool,
    ) -> BoxFuture<'a, Result<reqwest::Response, ProviderError>> {
        Box::pin(async move { media::open(&self.wire()?, url, with_key, media::DOWNLOAD_TIMEOUT).await })
    }
}

fn parse_embeddings(v: &Value) -> Result<Embeddings, ProviderError> {
    let vectors = v
        .get("embeddings")
        .and_then(Value::as_array)
        .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "no embeddings in the answer"))?
        .iter()
        .map(|e| {
            e.get("values")
                .and_then(Value::as_array)
                .and_then(|a| a.iter().map(|x| x.as_f64().map(|f| f as f32)).collect())
        })
        .collect::<Option<Vec<Vec<f32>>>>()
        .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "malformed embedding"))?;
    Ok(Embeddings {
        vectors,
        usage: Usage::default(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{ChatMessage, ToolSpec};

    #[test]
    fn parses_chunks_and_tells_thoughts_apart() {
        let mut d = ChunkDecoder::default();
        let c = r#"{"candidates":[{"content":{"parts":[{"text":"plan","thought":true},{"text":"Hello"}]},"finishReason":"STOP"}],
                    "usageMetadata":{"promptTokenCount":9,"candidatesTokenCount":2}}"#;
        let e = d.feed(None, c).unwrap();
        assert_eq!(e[0], ChatEvent::Thought("plan".into()));
        assert_eq!(e[1], ChatEvent::Delta("Hello".into()));
        assert_eq!(
            e[2],
            ChatEvent::Done {
                finish_reason: Some("stop".into())
            }
        );
        assert_eq!(
            e[3],
            ChatEvent::Usage(Usage {
                input_tokens: 9,
                output_tokens: 2,
                cached_input_tokens: 0,
                cache_write_input_tokens: 0,
                reasoning_tokens: 0
            })
        );
    }

    #[test]
    fn function_calls_keep_signatures_and_get_ids() {
        let mut d = ChunkDecoder::default();
        let c = r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"get_weather","args":{"city":"Rome"}},"thoughtSignature":"sig=="}]}}]}"#;
        let e = d.feed(None, c).unwrap();
        assert_eq!(
            e,
            vec![ChatEvent::ToolCall {
                id: "gemini_call_0".into(),
                name: "get_weather".into(),
                arguments: json!({"city": "Rome"}),
                signature: Some("sig==".into())
            }]
        );
    }

    #[test]
    fn request_body_replays_calls_with_signatures_and_omits_local_ids() {
        let req = ChatRequest {
            model: "gemini-test".into(),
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
                        id: "gemini_call_0".into(),
                        name: "get_weather".into(),
                        arguments: json!({"city": "Rome"}),
                        signature: Some("sig==".into()),
                    }],
                },
                ChatMessage {
                    role: Role::User,
                    parts: vec![Part::ToolResult {
                        call_id: "gemini_call_0".into(),
                        name: "get_weather".into(),
                        content: "sunny".into(),
                        is_error: false,
                    }],
                },
            ],
            max_tokens: 10,
            temperature: None,
            tools: vec![ToolSpec {
                name: "get_weather".into(),
                description: "Weather".into(),
                parameters: json!({"type": "object", "additionalProperties": false}),
            }],
        };
        let b = body(&req);
        let call = &b["contents"][0]["parts"][0];
        assert_eq!(call["thoughtSignature"], "sig==");
        assert!(call["functionCall"].get("id").is_none());
        assert_eq!(
            b["contents"][1]["parts"][0]["functionResponse"]["response"]["result"],
            "sunny"
        );
        assert_eq!(
            b["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]["additionalProperties"],
            false
        );
    }

    #[test]
    fn model_ids_cannot_inject_paths() {
        assert!(valid_model_id("gemini-2.5-flash"));
        assert!(!valid_model_id("../../x"));
        assert!(!valid_model_id("a?key=1"));
    }
}
