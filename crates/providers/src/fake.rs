//! Deterministic offline provider for tests and the public demo (ADR-0007). It cannot be built in
//! production mode, and its answers say plainly that no real model was used.

use bragnan_core::config::Mode;

use crate::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, ErrorKind, ModelInfo, ProviderError,
    ProviderKind, Role, Usage,
};

pub const MODEL: &str = "bragnan-offline-echo";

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

/// The reply is a pure function of the last user message, so tests are reproducible.
pub fn reply_for(req: &ChatRequest) -> String {
    let last = req
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::User)
        .map(|m| m.content.trim())
        .unwrap_or("");
    let excerpt: String = last.chars().take(200).collect();
    format!(
        "Offline test model (no AI provider is connected): I received your message “{excerpt}”. \
         Connect a model provider in Settings → Models for real answers."
    )
}

impl ChatProvider for Fake {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Fake
    }

    fn chat(&self, req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            let text = reply_for(&req);
            let input = req
                .messages
                .iter()
                .map(|m| m.content.split_whitespace().count() as u64)
                .sum::<u64>();
            let words: Vec<String> = text.split_inclusive(' ').map(str::to_string).collect();
            let output = words.len() as u64;
            Ok(Box::pin(async_stream::stream! {
                for w in words {
                    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                    yield Ok(ChatEvent::Delta(w));
                }
                yield Ok(ChatEvent::Usage(Usage { input_tokens: input, output_tokens: output, cached_input_tokens: 0 }));
                yield Ok(ChatEvent::Done { finish_reason: Some("stop".into()) });
            }) as ChatStream)
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async {
            Ok(vec![ModelInfo {
                id: MODEL.into(),
                display_name: Some("Offline test model".into()),
                context_window: Some(8192),
            }])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_in_production() {
        assert!(Fake::new(Mode::Production).is_err());
        assert!(Fake::new(Mode::Development).is_err());
        assert!(Fake::new(Mode::Test).is_ok());
        assert!(Fake::new(Mode::Demo).is_ok());
    }
}
