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
use serde_json::Value;

use crate::http;
use crate::responses::{self, By, ResponsesDecoder};
use crate::{
    BoxFuture, ChatProvider, ChatRequest, ChatStream, Endpoint, ErrorKind, ModelInfo, ProviderConfig,
    ProviderError, ProviderKind, TokenSource, endpoint,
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
pub(crate) fn plan_error(code: &str, fallback: ProviderError) -> ProviderError {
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
                responses::body(&req, By::Plan),
                Some(token),
                Box::new(ResponsesDecoder::new(By::Plan)),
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
    use serde_json::json;

    use super::*;
    use crate::http::Decoder;
    use crate::{ChatEvent, ChatMessage, Part, Role, ToolSpec};

    fn body(req: &ChatRequest) -> Value {
        responses::body(req, By::Plan)
    }

    fn request() -> ChatRequest {
        ChatRequest {
            model: "gpt-test".into(),
            system: Some("Be brief.".into()),
            context: Some("Today is Friday.".into()),
            reuse_history: true,
            brief: false,
            thinking: None,
            show_thoughts: false,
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
        let mut d = ResponsesDecoder::new(By::Plan);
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
        let mut d = ResponsesDecoder::new(By::Plan);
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
