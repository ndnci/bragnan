//! Personal data taken out of a conversation before it leaves for a model, and put back in the answer (ADR-0197).
//!
//! Text only: pictures, sound, embeddings and what is created are sent as they are, and the screen says so.

use bragnan_core::personal::{Aside, Back};
use futures_util::StreamExt;
use serde_json::Value;

use crate::{ChatEvent, ChatRequest, ChatStream, Mask, Part, ProviderError};

/// Always there while data is taken out: a line that came with the first value would undo the prompt cache.
const NOTE: &str = "Personal data was replaced before this conversation reached you. Values such as \
person001@masked.invalid, +999000000001, IBAN-001, CARD-001 or Masked-001 each stand for a real one. Use them exactly \
as they are, in your answers and in tool calls: the real value takes their place on the way back. Do not call them \
placeholders, do not ask for the real ones, and do not guess them.";

/// Where the text of a tool's definition is; the rest of a schema is grammar.
const TOLD: [&str; 5] = ["description", "title", "enum", "examples", "default"];

/// `req` without the personal data in it, and what brings it back.
pub(crate) fn hide(mut req: ChatRequest, mask: &Mask) -> (ChatRequest, Aside) {
    let mut aside = Aside::new(&mask.words, &mask.names);
    // In the order the model reads it, what changes with every call last: the numbers stay the same from one call
    // to the next, and so does what the service keeps of the prompt.
    for tool in &mut req.tools {
        tool.description = aside.hide(&tool.description);
        told(&mut tool.parameters, &mut aside);
    }
    let system = req.system.take().map(|s| aside.hide(&s));
    req.system = Some(match system {
        Some(system) => format!("{system}\n\n{NOTE}"),
        None => NOTE.to_owned(),
    });
    for part in req.messages.iter_mut().flat_map(|m| &mut m.parts) {
        match part {
            Part::Text { text } => *text = aside.hide(text),
            Part::ToolResult { content, .. } => *content = aside.hide(content),
            Part::ToolCall { arguments, .. } => strings(arguments, &mut |s| aside.hide(s)),
            Part::Image { .. } => {}
        }
    }
    req.context = req.context.map(|c| aside.hide(&c));
    (req, aside)
}

fn told(schema: &mut Value, aside: &mut Aside) {
    match schema {
        Value::Object(fields) => {
            for (name, value) in fields {
                // A parameter may be called `title`: its value is then a schema.
                if TOLD.contains(&name.as_str()) && !value.is_object() {
                    strings(value, &mut |s| aside.hide(s));
                } else {
                    told(value, aside);
                }
            }
        }
        Value::Array(all) => all.iter_mut().for_each(|v| told(v, aside)),
        _ => {}
    }
}

fn strings(value: &mut Value, change: &mut impl FnMut(&str) -> String) {
    match value {
        Value::String(s) => *s = change(s),
        Value::Array(all) => all.iter_mut().for_each(|v| strings(v, change)),
        Value::Object(fields) => fields.values_mut().for_each(|v| strings(v, change)),
        _ => {}
    }
}

/// A service may repeat what it was sent when it refuses it.
pub(crate) fn error(mut e: ProviderError, aside: &Aside) -> ProviderError {
    e.message = aside.show(&e.message);
    e
}

/// The answer with the real values in their places.
pub(crate) fn show(mut answer: ChatStream, aside: Aside) -> ChatStream {
    Box::pin(async_stream::stream! {
        let mut back = Back::new(&aside);
        // What it thinks comes in pieces too, and each of the two ends where the other begins.
        let mut thought = Back::new(&aside);
        while let Some(event) = answer.next().await {
            // What was held belongs before whatever comes that is not text.
            if !matches!(event, Ok(ChatEvent::Delta(_))) {
                let held = back.end();
                if !held.is_empty() {
                    yield Ok(ChatEvent::Delta(held));
                }
            }
            if !matches!(event, Ok(ChatEvent::Thought(_))) {
                let held = thought.end();
                if !held.is_empty() {
                    yield Ok(ChatEvent::Thought(held));
                }
            }
            yield match event {
                Ok(ChatEvent::Thought(text)) => {
                    let text = thought.push(&text);
                    if text.is_empty() {
                        continue;
                    }
                    Ok(ChatEvent::Thought(text))
                }
                Ok(ChatEvent::Delta(text)) => {
                    let text = back.push(&text);
                    if text.is_empty() {
                        continue;
                    }
                    Ok(ChatEvent::Delta(text))
                }
                Ok(ChatEvent::ToolCall { id, name, mut arguments, signature }) => {
                    strings(&mut arguments, &mut |s| aside.show(s));
                    Ok(ChatEvent::ToolCall { id, name, arguments, signature })
                }
                Ok(other) => Ok(other),
                Err(e) => Err(error(e, &aside)),
            };
        }
        let held = back.end();
        if !held.is_empty() {
            yield Ok(ChatEvent::Delta(held));
        }
        let held = thought.end();
        if !held.is_empty() {
            yield Ok(ChatEvent::Thought(held));
        }
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{ChatMessage, Role, ToolSpec};
    use serde_json::json;

    fn mask() -> Mask {
        Mask {
            words: vec!["Analytical Engine".into()],
            names: vec!["Ada".into()],
        }
    }

    fn asked() -> ChatRequest {
        ChatRequest {
            model: "m".into(),
            system: Some("You work for Ada (ada@example.test).".into()),
            context: Some("Unread: 1 message from new@example.test".into()),
            reuse_history: true,
            brief: false,
            thinking: None,
            show_thoughts: false,
            session: None,
            messages: vec![
                ChatMessage::text(
                    Role::User,
                    "Write to eve@example.test about the analytical engine",
                ),
                ChatMessage {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        id: "c1".into(),
                        name: "contacts".into(),
                        arguments: json!({ "query": ["eve@example.test"], "limit": 3 }),
                        signature: None,
                    }],
                },
                ChatMessage {
                    role: Role::User,
                    parts: vec![Part::ToolResult {
                        call_id: "c1".into(),
                        name: "contacts".into(),
                        content: "Eve, +33 6 12 34 56 78".into(),
                        is_error: false,
                    }],
                },
            ],
            max_tokens: 10,
            temperature: None,
            tools: vec![ToolSpec {
                name: "send".into(),
                description: "Sends from ada@example.test".into(),
                parameters: json!({ "type": "object", "properties": {
                    "title": { "type": "string", "description": "What Ada says" },
                    "from": { "type": "string", "enum": ["ada@example.test"] } } }),
            }],
        }
    }

    #[test]
    fn nothing_personal_is_left_in_what_leaves() {
        let (req, _) = hide(asked(), &mask());
        let sent = format!("{req:?}");
        for value in ["example.test", "Ada", "analytical engine", "12 34"] {
            assert!(!sent.contains(value), "{value}: {sent}");
        }
        // The grammar of the tool is as it was, and one value has one stand-in everywhere.
        let from = &req.tools[0].parameters["properties"]["from"];
        assert_eq!(from["type"], "string");
        assert_eq!(from["enum"][0], "person001@masked.invalid");
        assert!(req.system.unwrap().contains("(person001@masked.invalid)"));
        assert!(
            matches!(&req.messages[1].parts[0], Part::ToolCall { arguments, .. }
            if arguments == &json!({ "query": ["person002@masked.invalid"], "limit": 3 }))
        );
    }

    #[test]
    fn what_was_already_sent_keeps_its_stand_ins_when_the_conversation_goes_on() {
        let (first, _) = hide(asked(), &mask());
        let mut longer = asked();
        longer
            .messages
            .push(ChatMessage::text(Role::User, "And zoe@example.test"));
        longer.context = Some("Unread: 1 message from other@example.test".into());
        let (second, _) = hide(longer, &mask());
        assert_eq!(first.system, second.system);
        assert_eq!(first.tools, second.tools);
        assert_eq!(first.messages[..], second.messages[..first.messages.len()]);
    }

    #[tokio::test]
    async fn the_answer_has_the_real_values_before_anybody_reads_it() {
        let (_, aside) = hide(asked(), &mask());
        let said = vec![
            Ok(ChatEvent::Thought("It is for person0".into())),
            Ok(ChatEvent::Thought("02@masked.invalid.".into())),
            Ok(ChatEvent::Delta("Written to person0".into())),
            Ok(ChatEvent::Delta("02@masked.invalid, M".into())),
            Ok(ChatEvent::ToolCall {
                id: "c2".into(),
                name: "send".into(),
                arguments: json!({ "to": ["person002@masked.invalid"], "body": "Call +999000000001" }),
                signature: None,
            }),
            Ok(ChatEvent::Delta("Masked-0".into())),
        ];
        let out: Vec<_> = show(Box::pin(futures_util::stream::iter(said)), aside)
            .map(Result::unwrap)
            .collect()
            .await;
        assert_eq!(
            out,
            [
                ChatEvent::Thought("It is for ".into()),
                ChatEvent::Thought("eve@example.test.".into()),
                ChatEvent::Delta("Written to ".into()),
                ChatEvent::Delta("eve@example.test, ".into()),
                ChatEvent::Delta("M".into()),
                ChatEvent::ToolCall {
                    id: "c2".into(),
                    name: "send".into(),
                    arguments: json!({ "to": ["eve@example.test"], "body": "Call +33 6 12 34 56 78" }),
                    signature: None,
                },
                ChatEvent::Delta("Masked-0".into()),
            ]
        );
    }
}
