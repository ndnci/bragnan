//! Deterministic offline provider for tests and the public demo (ADR-0007). It cannot be built in
//! production mode, and its answers say plainly that no real model was used.
//!
//! Every capability is covered so the rest of the system can be exercised offline:
//! - chat: echoes the last user message; a `[[tool:NAME {json}]]` directive in that message makes
//!   it call tool NAME (when offered) with the given arguments, several directives one after the
//!   other; after the last tool results it reports them;
//! - embeddings: hashed bag-of-words vectors ([`EMBEDDING_DIM`] dimensions, L2-normalized), so
//!   texts sharing words are closer;
//! - transcription: a fixed sentence describing the audio received;
//! - speech: a short silent WAV.

use bragnan_core::config::Mode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, EmbedRequest, Embeddings, ErrorKind,
    ModelInfo, Part, ProviderError, ProviderKind, Role, Speech, SpeechRequest, TranscribeRequest, Transcript,
    Usage,
};

pub const MODEL: &str = "bragnan-offline-echo";
pub const EMBEDDING_MODEL: &str = "bragnan-offline-embed";
pub const EMBEDDING_DIM: usize = 384;

pub fn allowed(mode: Mode) -> bool {
    mode.allows_fake_providers()
}

pub struct Fake;

impl Fake {
    pub fn new(mode: Mode) -> Result<Self, ProviderError> {
        if !allowed(mode) {
            return Err(ProviderError::new(
                ErrorKind::BadRequest,
                "the offline test model is only available in test or demo mode",
            ));
        }
        Ok(Self)
    }
}

fn last_user(req: &ChatRequest) -> Option<&crate::ChatMessage> {
    req.messages.iter().rev().find(|m| m.role == Role::User)
}

/// Parses `[[tool:NAME {json}]]` from the text (the JSON may itself contain `]]`).
fn tool_directive(text: &str) -> Option<(String, Value)> {
    directive_at(text).map(|(name, args, _)| (name, args))
}

/// The first directive in the text and where it ends.
fn directive_at(text: &str) -> Option<(String, Value, usize)> {
    let start = text.find("[[tool:")? + "[[tool:".len();
    let rest = &text[start..];
    let name_end = rest.find(|c: char| c.is_whitespace() || c == ']')?;
    let name = rest[..name_end].to_string();
    let after = rest[name_end..].trim_start();
    let after_at = text.len() - after.len();
    if after.starts_with("]]") {
        return Some((name, json!({}), after_at + 2));
    }
    let mut values = serde_json::Deserializer::from_str(after).into_iter::<Value>();
    let args = values.next()?.ok()?;
    let tail = &after[values.byte_offset()..];
    let close = tail.len() - tail.trim_start().len();
    tail.trim_start()
        .starts_with("]]")
        .then_some((name, args, after_at + values.byte_offset() + close + 2))
}

/// Every directive of the text, in order: the model calls them one after the other.
fn tool_directives(text: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((name, args, end)) = directive_at(rest) {
        out.push((name, args));
        rest = &rest[end..];
    }
    out
}

enum Plan {
    Text(String),
    /// The `index`-th call of the request (distinct call IDs).
    Call {
        name: String,
        arguments: Value,
        index: usize,
    },
}

/// The request's own words (the last message the person wrote) and how many tool calls the model
/// made since.
fn asked(req: &ChatRequest) -> Option<(String, usize)> {
    let at = req
        .messages
        .iter()
        .rposition(|m| m.role == Role::User && !m.text_content().trim().is_empty())?;
    let calls = req.messages[at + 1..]
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .flat_map(|m| &m.parts)
        .filter(|p| matches!(p, Part::ToolCall { .. }))
        .count();
    Some((req.messages[at].text_content(), calls))
}

fn plan(req: &ChatRequest) -> Plan {
    let Some(last) = last_user(req) else {
        return Plan::Text(reply_text(""));
    };
    let results: Vec<String> = last
        .parts
        .iter()
        .filter_map(|p| match p {
            Part::ToolResult {
                name,
                content,
                is_error,
                ..
            } => Some(if *is_error {
                format!("{name} failed: {content}")
            } else {
                format!("{name} returned: {content}")
            }),
            _ => None,
        })
        .collect();
    if !results.is_empty() {
        // The next directive of the request, if any.
        if let Some((text, done)) = asked(req)
            && let Some((name, arguments)) = tool_directives(&text).into_iter().nth(done)
            && req.tools.iter().any(|t| t.name == name)
        {
            return Plan::Call {
                name,
                arguments,
                index: done,
            };
        }
        return Plan::Text(format!("Offline test model: {}", results.join("; ")));
    }
    let text = last.text_content();
    if let Some((name, arguments)) = tool_directive(&text)
        && req.tools.iter().any(|t| t.name == name)
    {
        return Plan::Call {
            name,
            arguments,
            index: 0,
        };
    }
    let images = last
        .parts
        .iter()
        .filter(|p| matches!(p, Part::Image { .. }))
        .count();
    let mut reply = reply_text(text.trim());
    if images > 0 {
        reply.push_str(&format!(" ({images} image(s) received.)"));
    }
    Plan::Text(reply)
}

fn reply_text(last: &str) -> String {
    let excerpt: String = last.chars().take(200).collect();
    format!(
        "Offline test model (no AI provider is connected): I received your message “{excerpt}”. \
         Connect a model provider in My Bragnan → Models for real answers."
    )
}

/// The reply is a pure function of the request, so tests are reproducible.
pub fn reply_for(req: &ChatRequest) -> String {
    match plan(req) {
        Plan::Text(t) => t,
        Plan::Call { name, .. } => format!("(tool call: {name})"),
    }
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

/// Deterministic hashed bag-of-words embedding, L2-normalized.
pub fn embed_text(text: &str) -> Vec<f32> {
    let mut v = vec![0f32; EMBEDDING_DIM];
    for w in words(text) {
        let h = Sha256::digest(w.as_bytes());
        let idx = u16::from_le_bytes([h[0], h[1]]) as usize % EMBEDDING_DIM;
        let sign = if h[2] & 1 == 0 { 1.0 } else { -1.0 };
        v[idx] += sign;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        v.iter_mut().for_each(|x| *x /= norm);
    }
    v
}

/// A valid 16-bit mono PCM WAV of `ms` milliseconds of silence at 16 kHz.
pub fn silent_wav(ms: u32) -> Vec<u8> {
    let samples = 16 * ms;
    let data_len = samples * 2;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&16_000u32.to_le_bytes());
    b.extend_from_slice(&32_000u32.to_le_bytes()); // byte rate
    b.extend_from_slice(&2u16.to_le_bytes()); // block align
    b.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    b
}

impl ChatProvider for Fake {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Fake
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let input = req
                .messages
                .iter()
                .map(|m| m.text_content().split_whitespace().count() as u64)
                .sum::<u64>();
            let plan = plan(&req);
            Ok(Box::pin(async_stream::stream! {
                match plan {
                    Plan::Text(text) => {
                        let words: Vec<String> = text.split_inclusive(' ').map(str::to_string).collect();
                        let output = words.len() as u64;
                        for w in words {
                            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                            yield Ok(ChatEvent::Delta(w));
                        }
                        yield Ok(ChatEvent::Usage(Usage { input_tokens: input, output_tokens: output, cached_input_tokens: 0, cache_write_input_tokens: 0, reasoning_tokens: 0 }));
                        yield Ok(ChatEvent::Done { finish_reason: Some("stop".into()) });
                    }
                    Plan::Call { name, arguments, index } => {
                        yield Ok(ChatEvent::ToolCall { id: format!("fake_call_{index}"), name, arguments, signature: None });
                        yield Ok(ChatEvent::Usage(Usage { input_tokens: input, output_tokens: 1, cached_input_tokens: 0, cache_write_input_tokens: 0, reasoning_tokens: 0 }));
                        yield Ok(ChatEvent::Done { finish_reason: Some("tool_calls".into()) });
                    }
                }
            }) as ChatStream)
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async {
            Ok(vec![
                ModelInfo {
                    id: MODEL.into(),
                    display_name: Some("Offline test model".into()),
                    context_window: Some(8192),
                },
                ModelInfo {
                    id: EMBEDDING_MODEL.into(),
                    display_name: Some("Offline test embeddings".into()),
                    context_window: Some(512),
                },
            ])
        })
    }

    fn embed(&self, req: EmbedRequest) -> BoxFuture<'_, Result<Embeddings, ProviderError>> {
        Box::pin(async move {
            let tokens = req.inputs.iter().map(|t| words(t).count() as u64).sum();
            Ok(Embeddings {
                vectors: req.inputs.iter().map(|t| embed_text(t)).collect(),
                usage: Usage {
                    input_tokens: tokens,
                    ..Usage::default()
                },
            })
        })
    }

    fn transcribe(&self, req: TranscribeRequest) -> BoxFuture<'_, Result<Transcript, ProviderError>> {
        Box::pin(async move {
            Ok(Transcript {
                text: format!(
                    "Offline test transcript: {} bytes of {} received.",
                    req.audio.len(),
                    req.mime
                ),
            })
        })
    }

    fn speak(&self, _req: SpeechRequest) -> BoxFuture<'_, Result<Speech, ProviderError>> {
        Box::pin(async move {
            Ok(Speech {
                mime: "audio/wav".into(),
                audio: silent_wav(250),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{ChatMessage, ToolSpec};

    #[test]
    fn refused_in_production() {
        assert!(Fake::new(Mode::Production).is_err());
        assert!(Fake::new(Mode::Development).is_err());
        assert!(Fake::new(Mode::Test).is_ok());
        assert!(Fake::new(Mode::Demo).is_ok());
    }

    #[test]
    fn tool_directives_only_call_offered_tools() {
        let mut req = ChatRequest {
            model: MODEL.into(),
            system: None,
            context: None,
            reuse_history: false,
            session: None,
            messages: vec![ChatMessage::text(
                Role::User,
                r#"please [[tool:get_time {"tz":"Europe/Paris"}]]"#,
            )],
            max_tokens: 10,
            temperature: None,
            tools: vec![],
        };
        assert!(matches!(plan(&req), Plan::Text(_)));
        req.tools.push(ToolSpec {
            name: "get_time".into(),
            description: "Time".into(),
            parameters: json!({"type": "object"}),
        });
        match plan(&req) {
            Plan::Call { name, arguments, .. } => {
                assert_eq!(name, "get_time");
                assert_eq!(arguments, json!({"tz": "Europe/Paris"}));
            }
            Plan::Text(_) => panic!("expected a tool call"),
        }
    }

    #[test]
    fn several_directives_are_called_one_after_the_other() {
        let tool = |name: &str| ToolSpec {
            name: name.into(),
            description: name.into(),
            parameters: json!({"type": "object"}),
        };
        let call = |id: &str, name: &str| ChatMessage {
            role: Role::Assistant,
            parts: vec![Part::ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: json!({}),
                signature: None,
            }],
        };
        let result = |id: &str, name: &str| ChatMessage {
            role: Role::User,
            parts: vec![Part::ToolResult {
                call_id: id.into(),
                name: name.into(),
                content: "ok".into(),
                is_error: false,
            }],
        };
        let mut req = ChatRequest {
            model: MODEL.into(),
            system: None,
            context: None,
            reuse_history: false,
            session: None,
            messages: vec![ChatMessage::text(
                Role::User,
                r#"open [[tool:a {"x":1}]] then [[tool:b]] done"#,
            )],
            max_tokens: 10,
            temperature: None,
            tools: vec![tool("a"), tool("b")],
        };
        assert!(matches!(plan(&req), Plan::Call { ref name, index: 0, .. } if name == "a"));
        req.messages.push(call("fake_call_0", "a"));
        req.messages.push(result("fake_call_0", "a"));
        assert!(matches!(plan(&req), Plan::Call { ref name, index: 1, .. } if name == "b"));
        req.messages.push(call("fake_call_1", "b"));
        req.messages.push(result("fake_call_1", "b"));
        assert!(matches!(plan(&req), Plan::Text(ref t) if t.contains("b returned: ok")));
    }

    #[test]
    fn directives_may_nest() {
        let (name, args) = tool_directive(r#"x [[tool:delegate {"task":"do [[tool:t {}]]"}]] y"#).unwrap();
        assert_eq!(
            (name.as_str(), args["task"].as_str()),
            ("delegate", Some("do [[tool:t {}]]"))
        );
        assert_eq!(tool_directive("[[tool:now]]").unwrap().1, json!({}));
        assert!(tool_directive("[[tool:now {broken").is_none());
    }

    #[test]
    fn embeddings_are_deterministic_and_similar_for_shared_words() {
        let a = embed_text("meeting with Alice tomorrow");
        let b = embed_text("Alice meeting");
        let c = embed_text("grocery list bananas");
        let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(p, q)| p * q).sum::<f32>();
        assert_eq!(a, embed_text("meeting with Alice tomorrow"));
        assert_eq!(a.len(), EMBEDDING_DIM);
        assert!((dot(&a, &a) - 1.0).abs() < 1e-5);
        assert!(dot(&a, &b) > dot(&a, &c));
    }

    #[test]
    fn silent_wav_has_a_valid_header() {
        let w = silent_wav(100);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(w.len(), 44 + 3200);
    }
}
