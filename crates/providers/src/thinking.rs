//! How much a model thinks before it answers (ADR-0170). Every service has its own field for it, and nearly the
//! same words. What a model takes is read in the list of its provider, or in its documentation where the list
//! says nothing; from that, one rule says what "quick" and "deep" ask of it, and when they would change nothing.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ProviderKind;

/// What a person asks for. Without it, the model does as it usually does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thinking {
    /// An answer at once: no thinking, or as little as the model allows.
    Quick,
    /// More thinking than usual.
    Deep,
}

impl Thinking {
    pub fn as_str(self) -> &'static str {
        match self {
            Thinking::Quick => "quick",
            Thinking::Deep => "deep",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Thinking::Quick, Thinking::Deep]
            .into_iter()
            .find(|t| t.as_str() == s)
    }
}

/// How much thinking a request is sent with, from the least to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    None,
    Minimal,
    Low,
    Medium,
    /// It thinks, and how much cannot be said.
    On,
    High,
    Xhigh,
    Max,
}

impl Level {
    /// The word of the services; `On` has none.
    pub fn word(self) -> &'static str {
        match self {
            Level::None => "none",
            Level::Minimal => "minimal",
            Level::Low => "low",
            Level::Medium => "medium",
            Level::On => "on",
            Level::High => "high",
            Level::Xhigh => "xhigh",
            Level::Max => "max",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        [
            Level::None,
            Level::Minimal,
            Level::Low,
            Level::Medium,
            Level::High,
            Level::Xhigh,
            Level::Max,
        ]
        .into_iter()
        .find(|l| l.word() == s)
    }
}

/// What a model takes, and what it does when nothing is asked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thinks {
    /// From the least to the most. Empty: it never thinks, or nothing of it can be chosen.
    pub levels: Vec<Level>,
    /// `None`: its provider does not say.
    pub usual: Option<Level>,
}

/// What asking a model to think less, or more, would change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CanThink {
    pub quick: bool,
    pub deep: bool,
}

impl Thinks {
    pub fn can(&self) -> CanThink {
        CanThink {
            quick: self.level(Thinking::Quick).is_some(),
            deep: self.level(Thinking::Deep).is_some(),
        }
    }

    fn new(mut levels: Vec<Level>, usual: Option<Level>) -> Self {
        levels.sort_unstable();
        levels.dedup();
        Self { levels, usual }
    }

    /// The level to ask for; `None` when it would change nothing.
    pub fn level(&self, asked: Thinking) -> Option<Level> {
        match asked {
            Thinking::Quick => self
                .levels
                .first()
                .copied()
                .filter(|_| self.levels.len() > 1)
                .filter(|l| self.usual.is_none_or(|u| *l < u)),
            Thinking::Deep => {
                let usual = self.usual.unwrap_or(Level::Low);
                let above = || self.levels.iter().copied().filter(|l| *l > usual);
                above().find(|l| *l >= Level::On).or_else(|| above().next_back())
            }
        }
    }
}

impl ProviderKind {
    /// Its list says how much each of its models thinks: one that says nothing was kept before this was read.
    pub fn lists_thinking(self) -> bool {
        matches!(
            self,
            ProviderKind::Openrouter | ProviderKind::Vercel | ProviderKind::Anthropic | ProviderKind::Chatgpt
        )
    }
}

/// What the list of a provider says of a model.
pub(crate) fn listed(kind: ProviderKind, m: &Value) -> Option<Thinks> {
    match kind {
        ProviderKind::Openrouter => openrouter(m),
        ProviderKind::Vercel => vercel(m),
        ProviderKind::Anthropic => anthropic(m),
        ProviderKind::Chatgpt => chatgpt(m),
        _ => None,
    }
}

fn words(list: &Value) -> Vec<Level> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| Level::parse(w.as_str()?))
        .collect()
}

/// openrouter.ai/docs/use-cases/reasoning-tokens, "Discovering per-model reasoning options".
fn openrouter(m: &Value) -> Option<Thinks> {
    let Some(r) = m.get("reasoning").filter(|r| r.is_object()) else {
        // Those that choose a model by themselves have none either, and take it: nothing is known of them.
        let takes = m
            .get("supported_parameters")
            .and_then(Value::as_array)
            .is_some_and(|p| p.iter().any(|w| w == "reasoning"));
        let says = m.get("supported_parameters").is_some();
        return (says && !takes).then(Thinks::default);
    };
    let always = r.get("mandatory").and_then(Value::as_bool).unwrap_or(false);
    let on = r.get("default_enabled").and_then(Value::as_bool);
    let mut levels = r.get("supported_efforts").map(words).unwrap_or_default();
    let named = !levels.is_empty();
    if !named {
        levels.push(Level::On);
    }
    if always {
        levels.retain(|l| *l != Level::None);
    } else {
        levels.push(Level::None);
    }
    let said = r
        .get("default_effort")
        .and_then(Value::as_str)
        .and_then(Level::parse);
    let usual = match on {
        Some(false) if !always => Some(Level::None),
        _ if named => said,
        Some(true) => Some(Level::On),
        _ if always => Some(Level::On),
        _ => None,
    };
    Some(Thinks::new(levels, usual))
}

/// vercel.com/docs/ai-gateway/models-and-providers, `reasoning_options`: the efforts a model takes, whether it can be
/// told not to think, and whether it takes a number of tokens, which is not asked of any model here. What it does when
/// nothing is asked is not said.
fn vercel(m: &Value) -> Option<Thinks> {
    let options = m
        .get("reasoning_options")
        .and_then(Value::as_array)
        .filter(|o| !o.is_empty());
    let Some(options) = options else {
        // Some that think say nothing of what can be chosen: nothing is known of them.
        let tags = m.get("tags").and_then(Value::as_array)?;
        return (!tags.iter().any(|t| t == "reasoning")).then(Thinks::default);
    };
    let of = |kind: &str| options.iter().find(|o| o["type"] == kind);
    let mut levels = of("effort").map(|o| words(&o["values"])).unwrap_or_default();
    if of("toggle").is_some() {
        if levels.is_empty() {
            levels.push(Level::On);
        }
        levels.push(Level::None);
    }
    Some(Thinks::new(levels, None))
}

/// platform.claude.com/docs/en/api/models/list and .../build-with-claude/effort. A model that thinks only when
/// asked to is asked with `adaptive`; one that takes nothing but a number of tokens is left as it is.
fn anthropic(m: &Value) -> Option<Thinks> {
    let able = |path: &str| m.pointer(path).and_then(Value::as_bool);
    let effort = able("/capabilities/effort/supported")?;
    if !effort || able("/capabilities/thinking/types/adaptive/supported") != Some(true) {
        return Some(Thinks::default());
    }
    let levels: Vec<Level> = [Level::Low, Level::Medium, Level::High, Level::Xhigh, Level::Max]
        .into_iter()
        .filter(|l| able(&format!("/capabilities/effort/{}/supported", l.word())) == Some(true))
        .collect();
    let id = m.get("id").and_then(Value::as_str).unwrap_or_default();
    let medium = [
        "claude-opus-5-6",
        "claude-opus-5-5",
        "claude-sonnet-5-6",
        "claude-haiku-5-5",
    ];
    let by_itself = !["claude-opus-4-", "claude-sonnet-4-"]
        .iter()
        .any(|old| id.starts_with(old));
    let usual = if medium.iter().any(|n| id.starts_with(n)) {
        Level::Medium
    } else if by_itself {
        Level::High
    } else {
        // It does not think unless asked to: any level is more.
        Level::None
    };
    Some(Thinks::new(levels, Some(usual)))
}

/// The models of a ChatGPT plan, as its own programs read them (`supported_reasoning_levels`).
fn chatgpt(m: &Value) -> Option<Thinks> {
    let levels = m
        .get("supported_reasoning_levels")?
        .as_array()?
        .iter()
        .filter_map(|l| Level::parse(l.get("effort")?.as_str()?))
        .collect();
    let usual = m
        .get("default_reasoning_level")
        .and_then(Value::as_str)
        .and_then(Level::parse);
    Some(Thinks::new(levels, usual))
}

/// What the documentation says of a model whose list says nothing: ai.google.dev/gemini-api/docs/thinking, and the page
/// of each model in developers.openai.com/api/docs/models. A name that is not in it is not guessed.
pub fn by_name(kind: ProviderKind, id: &str) -> Option<Thinks> {
    use Level::{High, Low, Max, Medium, Minimal, Xhigh};
    const GEMINI: [(&str, &[Level], Level); 12] = [
        ("gemini-4-carbon", &[Low, Medium, High], Medium),
        ("gemini-4-neon", &[Low, Medium, High, Xhigh], High),
        ("gemini-4-hydrogen", &[Low, Medium, High, Xhigh], High),
        ("gemini-helium", &[Minimal, Low, Medium, High, Xhigh], High),
        ("gemini-3.8-flash", &[Low, Medium, High], Medium),
        ("gemini-3.6-flash", &[Minimal, Low, Medium, High], Medium),
        ("gemini-3.5-flash-lite", &[Minimal, Low, Medium, High], Minimal),
        ("gemini-3.1-pro-preview", &[Low, Medium, High], High),
        ("gemini-3.1-flash-lite", &[Minimal, Low, Medium, High], Minimal),
        ("gemini-3-flash-preview", &[Minimal, Low, Medium, High], High),
        ("gemini-3-pro-preview", &[Low, High], High),
        (
            "gemini-robotics-er-2-preview",
            &[Minimal, Low, Medium, High],
            High,
        ),
    ];
    const OPENAI: [(&str, &[Level], Option<Level>); 6] = [
        ("gpt-6.3-astra", &[Low, Medium, High, Xhigh, Max], Some(Medium)),
        // Its page does not say what it does when nothing is asked.
        ("gpt-6.2-sol", &[Low, Medium, High, Xhigh, Max], None),
        (
            "gpt-6.1-terra",
            &[Level::None, Low, Medium, High, Xhigh, Max],
            Some(Medium),
        ),
        (
            "gpt-6-luna",
            &[Level::None, Low, Medium, High, Xhigh, Max],
            Some(Medium),
        ),
        ("gpt-5.5", &[Level::None, Low, Medium, High, Xhigh], Some(Medium)),
        (
            "gpt-5.4",
            &[Level::None, Low, Medium, High, Xhigh],
            Some(Level::None),
        ),
    ];
    if kind == ProviderKind::Openai {
        return OPENAI
            .iter()
            .find(|(name, ..)| *name == undated(id))
            .map(|(_, levels, usual)| Thinks::new(levels.to_vec(), *usual));
    }
    if kind == ProviderKind::Fake {
        return (id == crate::fake::MODEL)
            .then(|| Thinks::new(vec![Level::None, Low, Medium, High], Some(Medium)));
    }
    if kind != ProviderKind::Gemini {
        return None;
    }
    GEMINI
        .iter()
        .find(|(name, ..)| *name == id)
        .map(|(_, levels, usual)| Thinks::new(levels.to_vec(), Some(*usual)))
}

/// Whether what a model thinks is only shown when it is asked to, and can be without making it think more
/// (ADR-0236). The other services send it by themselves, or never do.
pub fn shown_when_asked(kind: ProviderKind, id: &str) -> bool {
    match kind {
        ProviderKind::Anthropic => usually_thinks(id),
        ProviderKind::Gemini | ProviderKind::Openai => by_name(kind, id).is_some(),
        ProviderKind::Chatgpt | ProviderKind::Fake => true,
        _ => false,
    }
}

/// The models of Anthropic that think when nothing is asked, from their fifth generation on
/// (platform.claude.com/docs/en/build-with-claude/thinking/reference/configuration): `claude-opus-5-6`.
fn usually_thinks(id: &str) -> bool {
    let mut parts = id.strip_prefix("claude-").unwrap_or_default().split('-').skip(1);
    parts
        .next()
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| (5..100).contains(&n))
}

/// The name without the date of its version (`gpt-5.5-2026-04-23`).
fn undated(id: &str) -> &str {
    let Some(at) = id.len().checked_sub(11).filter(|at| id.is_char_boundary(*at)) else {
        return id;
    };
    let (name, date) = id.split_at(at);
    let is_date = date.bytes().enumerate().all(|(i, b)| match i {
        0 | 5 | 8 => b == b'-',
        _ => b.is_ascii_digit(),
    });
    if is_date { name } else { id }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::Level::{High, Low, Max, Medium, Minimal, On, Xhigh};
    use super::*;
    use serde_json::json;

    fn asked(t: &Thinks) -> (Option<Level>, Option<Level>) {
        (t.level(Thinking::Quick), t.level(Thinking::Deep))
    }

    /// The entries are those of the list of OpenRouter on 2026-12-25.
    #[test]
    fn quick_is_the_least_and_deep_is_more_than_usual() {
        let or = |r: Value| asked(&listed(ProviderKind::Openrouter, &json!({ "reasoning": r })).unwrap());
        // DeepSeek V4 Flash.
        assert_eq!(
            or(
                json!({"mandatory": false, "default_enabled": true, "supported_efforts": ["max", "high", "low", "none"], "default_effort": "high"})
            ),
            (Some(Level::None), Some(Max))
        );
        // It always thinks, and usually a little.
        assert_eq!(
            or(
                json!({"mandatory": true, "supported_efforts": ["xhigh", "high", "medium", "low", "minimal"], "default_effort": "medium"})
            ),
            (Some(Minimal), Some(High))
        );
        // It does not think unless asked to: already as quick as it can be.
        assert_eq!(
            or(
                json!({"mandatory": false, "default_enabled": false, "supported_efforts": ["high", "medium", "low", "none"], "default_effort": "medium"})
            ),
            (None, Some(High))
        );
        // It usually thinks as much as it can.
        assert_eq!(
            or(
                json!({"mandatory": true, "default_enabled": true, "supported_efforts": ["max", "high", "low"], "default_effort": "max"})
            ),
            (Some(Low), None)
        );
        // On or off, nothing between.
        assert_eq!(
            or(json!({"mandatory": false, "default_enabled": true})),
            (Some(Level::None), None)
        );
        assert_eq!(
            or(json!({"mandatory": false, "default_enabled": false})),
            (None, Some(On))
        );
        assert_eq!(or(json!({"mandatory": false})), (Some(Level::None), Some(On)));
        // Always, and nothing to choose.
        assert_eq!(or(json!({"mandatory": true})), (None, None));
    }

    #[test]
    fn a_model_that_never_thinks_is_not_one_nothing_is_known_of() {
        let or = |m: Value| listed(ProviderKind::Openrouter, &m);
        assert_eq!(
            or(json!({"id": "a", "supported_parameters": ["tools"]})),
            Some(Thinks::default())
        );
        // The ones that choose a model by themselves.
        assert_eq!(
            or(json!({"id": "a", "supported_parameters": ["reasoning"]})),
            None
        );
        assert_eq!(or(json!({"id": "a"})), None);
        // Another service: its list is not read this way.
        assert_eq!(
            listed(ProviderKind::Groq, &json!({"reasoning": {"mandatory": false}})),
            None
        );
    }

    /// The entries are those of the list of Vercel on 2026-12-28.
    #[test]
    fn vercel_says_it_with_its_options() {
        let vercel = |m: Value| listed(ProviderKind::Vercel, &m);
        let with = |options: Value| asked(&vercel(json!({ "reasoning_options": options })).unwrap());
        // DeepSeek V4.1 Flash.
        assert_eq!(
            with(json!([{"type": "toggle"}, {"type": "effort", "values": ["none", "low", "high", "max"]}])),
            (Some(Level::None), Some(High))
        );
        // Claude Sonnet 5.6: it cannot be told not to think.
        assert_eq!(
            with(json!([{"type": "effort", "values": ["low", "medium", "high", "xhigh", "max"]}])),
            (Some(Low), Some(High))
        );
        // Gemini 3 Flash: "none" is not one of its efforts, and it can be told not to think.
        assert_eq!(
            with(
                json!([{"type": "toggle"}, {"type": "effort", "values": ["minimal", "low", "medium", "high"]}])
            ),
            (Some(Level::None), Some(High))
        );
        // On or off, nothing between.
        assert_eq!(
            with(json!([{"type": "toggle"}, {"type": "budget_tokens", "min": 1024}])),
            (Some(Level::None), Some(On))
        );
        // Nothing but a number of tokens.
        assert_eq!(with(json!([{"type": "budget_tokens"}])), (None, None));
        // It never thinks; it thinks and nothing more is said; nothing is said at all.
        assert_eq!(vercel(json!({"tags": ["tool-use"]})), Some(Thinks::default()));
        assert_eq!(vercel(json!({"tags": ["reasoning"]})), None);
        assert_eq!(vercel(json!({"id": "a"})), None);
    }

    #[test]
    fn anthropic_says_it_model_by_model() {
        let model = |id: &str, effort: bool, adaptive: bool, words: &[&str]| {
            let mut e = json!({ "supported": effort });
            for w in words {
                e[*w] = json!({ "supported": true });
            }
            let m = json!({ "id": id, "capabilities": {
                "effort": e, "thinking": { "types": { "adaptive": { "supported": adaptive } } } } });
            asked(&listed(ProviderKind::Anthropic, &m).unwrap())
        };
        let all = ["low", "medium", "high", "xhigh", "max"];
        assert_eq!(
            model("claude-opus-5-6", true, true, &all),
            (Some(Low), Some(High))
        );
        assert_eq!(
            model("claude-fable-5-2", true, true, &all),
            (Some(Low), Some(Xhigh))
        );
        // It does not think by itself.
        assert_eq!(model("claude-opus-4-8", true, true, &all), (None, Some(High)));
        // It only takes a number of tokens.
        assert_eq!(model("claude-haiku-4-5", false, false, &[]), (None, None));
    }

    #[test]
    fn the_plan_and_gemini_are_read_too() {
        let plan = json!({ "slug": "m", "default_reasoning_level": "medium", "supported_reasoning_levels": [
            { "effort": "low", "description": "" }, { "effort": "medium", "description": "" },
            { "effort": "high", "description": "" }, { "effort": "ultra", "description": "" } ] });
        assert_eq!(
            asked(&listed(ProviderKind::Chatgpt, &plan).unwrap()),
            (Some(Low), Some(High))
        );
        let gemini = |id: &str| by_name(ProviderKind::Gemini, id).map(|t| asked(&t));
        assert_eq!(gemini("gemini-3.6-flash"), Some((Some(Minimal), Some(High))));
        assert_eq!(gemini("gemini-3.1-flash-lite"), Some((None, Some(High))));
        assert_eq!(gemini("gemini-4-neon"), Some((Some(Low), Some(Xhigh))));
        assert_eq!(gemini("gemini-9"), None);
        let openai = |id: &str| by_name(ProviderKind::Openai, id).map(|t| asked(&t));
        assert_eq!(openai("gpt-6-luna"), Some((Some(Level::None), Some(High))));
        assert_eq!(openai("gpt-6.3-astra"), Some((Some(Low), Some(High))));
        assert_eq!(openai("gpt-6.2-sol"), Some((Some(Low), Some(High))));
        assert_eq!(openai("gpt-5.4-2026-03-05"), Some((None, Some(High))));
        assert_eq!(openai("gpt-5.4-mini"), None);
        assert_eq!(by_name(ProviderKind::Groq, "gemini-4-neon"), None);
        assert!(Medium < On && On < High);
    }
}
