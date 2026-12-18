// Sample text in other languages, on purpose. cspell:ignore heure Quelle
//! Light or main model for a request (M-010).
//!
//! A profile may name a light model (cheaper, faster). It takes a request only when every rule
//! below says the request is simple, and it never acts: as soon as it asks for a tool that
//! changes something, delegates or plans, the run escalates to the profile's main models and that
//! turn is asked again there. The rules are deliberately conservative and explainable; the
//! cost/quality trade-off they make is measured by the evaluation suite (E-001), not assumed.

use crate::memory::consequential;
use crate::tools::builtin::{DELEGATE, UPDATE_PLAN};
use crate::tools::{Effect, Registry, Risk};
use bragnan_providers::Part;

/// Requests longer than this go to the main model.
pub const LIGHT_MAX_CHARS: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Light,
    Main,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Light => "light",
            Tier::Main => "main",
        }
    }
}

/// The tier for a request and why, as a stable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assessment {
    pub tier: Tier,
    pub reason: &'static str,
}

const fn main(reason: &'static str) -> Assessment {
    Assessment {
        tier: Tier::Main,
        reason,
    }
}

/// Whether `message` is simple enough for a light model.
pub fn assess(message: &str, has_images: bool, ambiguous_topic: bool) -> Assessment {
    let text = message.trim();
    if has_images {
        return main("image");
    }
    if text.chars().count() > LIGHT_MAX_CHARS {
        return main("long_request");
    }
    if ambiguous_topic {
        return main("ambiguous_topic");
    }
    if consequential(text) {
        return main("action");
    }
    if text.contains("```") {
        return main("code");
    }
    let steps = text
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            l.starts_with("- ")
                || l.starts_with("* ")
                || l.split_once(['.', ')']).is_some_and(|(n, _)| {
                    !n.is_empty() && n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit())
                })
        })
        .count();
    if steps >= 2 {
        return main("multi_step");
    }
    Assessment {
        tier: Tier::Light,
        reason: "simple",
    }
}

/// The first call in a light model's turn that needs the main model: a tool that changes
/// something or is risky, delegation, planning, or a tool unknown to the registry.
pub fn escalation<'a>(registry: &Registry, calls: &'a [Part]) -> Option<&'a str> {
    calls.iter().find_map(|p| match p {
        Part::ToolCall { name, .. } => {
            let plain_read = registry
                .get(name)
                .map(|t| t.def())
                .is_some_and(|d| d.effect == Effect::Read && d.risk == Risk::Low);
            (!plain_read || name == DELEGATE || name == UPDATE_PLAN).then_some(name.as_str())
        }
        _ => None,
    })
}

/// Tools that write or run code (ADR-0076). A run that asks for one moves to the performance
/// models when it may. A new code tool opts in here.
pub const WRITES_CODE: &[&str] = &[
    crate::tools::code::RUN,
    crate::tools::code::RUN_ONLINE,
    crate::tools::app_drafts::WRITE,
    crate::tools::app_drafts::BUILD,
    crate::tools::automation_scripts::CREATE,
    crate::tools::automation_scripts::UPDATE,
    crate::tools::automation_scripts::TEST,
];

/// The first call that writes code, if any.
pub fn writes_code(calls: &[Part]) -> Option<&str> {
    calls.iter().find_map(|p| match p {
        Part::ToolCall { name, .. } if WRITES_CODE.contains(&name.as_str()) => Some(name.as_str()),
        _ => None,
    })
}

/// Whether a turn whose model is `active` moves to the performance models, and for which call:
/// only when the run has them (see [`crate::routing::plan`]) and is not on them yet.
pub fn code_escalation(calls: &[Part], active: usize, perf_from: Option<usize>) -> Option<&str> {
    let perf = perf_from?;
    if active >= perf {
        return None;
    }
    writes_code(calls)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn simple_questions_are_light() {
        assert_eq!(
            assess("What is the capital of Peru?", false, false).tier,
            Tier::Light
        );
        assert_eq!(
            assess("Quelle heure est-il à Tokyo ?", false, false).tier,
            Tier::Light
        );
    }

    #[test]
    fn anything_else_goes_to_the_main_model() {
        assert_eq!(assess("hi", true, false).reason, "image");
        assert_eq!(assess(&"word ".repeat(100), false, false).reason, "long_request");
        assert_eq!(assess("which one?", false, true).reason, "ambiguous_topic");
        assert_eq!(assess("Send the report to Anna", false, false).reason, "action");
        assert_eq!(assess("Fix this:\n```\nx\n```", false, false).reason, "code");
        assert_eq!(
            assess("Plan:\n1. find flights\n2. compare prices", false, false).reason,
            "multi_step"
        );
    }

    fn call(name: &str) -> Part {
        Part::ToolCall {
            id: "c".into(),
            name: name.into(),
            arguments: json!({}),
            signature: None,
        }
    }

    #[test]
    fn writing_code_moves_to_the_performance_models_when_there_are_some() {
        let code = [call("recall"), call("run_code")];
        assert_eq!(code_escalation(&code, 0, Some(2)), Some("run_code"));
        assert_eq!(code_escalation(&code, 1, Some(2)), Some("run_code"));
        // Already there, or none to move to (chosen model, private profile, setting off…).
        assert_eq!(code_escalation(&code, 2, Some(2)), None);
        assert_eq!(code_escalation(&code, 0, None), None);
        assert_eq!(
            code_escalation(&[call("recall"), call("remember")], 0, Some(1)),
            None
        );
        for name in WRITES_CODE {
            assert_eq!(writes_code(&[call(name)]), Some(*name));
        }
    }

    #[test]
    fn acting_escalates_but_reading_does_not() {
        let r = Registry::builtin();
        let call = |name: &str| Part::ToolCall {
            id: "c".into(),
            name: name.into(),
            arguments: json!({}),
            signature: None,
        };
        assert_eq!(escalation(&r, &[call("recall"), call("get_current_time")]), None);
        assert_eq!(
            escalation(&r, &[call("recall"), call("remember")]),
            Some("remember")
        );
        assert_eq!(escalation(&r, &[call(DELEGATE)]), Some(DELEGATE));
        assert_eq!(escalation(&r, &[call("no_such_tool")]), Some("no_such_tool"));
    }
}
