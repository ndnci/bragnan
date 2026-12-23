//! Which tools the model sees (M-010).
//!
//! Every tool definition costs input tokens on every call, and a long list makes models choose
//! worse. When the registry holds more than [`MAX_OFFERED`] tools, a run is offered:
//! - the core tools (`ToolDef::core`), always;
//! - the tools most relevant to the request: word overlap with the tool's name and description,
//!   plus vector similarity when the instance has an embedder (works across languages);
//! - `find_tools`, so the model can ask for what is missing. A search makes the matching tools
//!   available for the rest of the run.
//!
//! Selection never grants anything: every call still goes through the permission policy. The set
//! is rebuilt from the run's transcript (the `find_tools` results), so a resumed run sees the
//! same tools.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use bragnan_memory::embed::{EmbedKind, Embedder, cosine};
use bragnan_providers::{ChatMessage, Part};

use crate::tools::browser;
use crate::tools::builtin::FIND_TOOLS;
use crate::tools::features::REQUEST;
use crate::tools::skills::{IMPROVE_SKILL, USE_SKILL};
use crate::tools::{Registry, ToolDef};

/// At most this many tools are offered at once (discovered ones come on top). The core tools count: one
/// more of them takes a place from the tools chosen for the request, unless this grows with it.
pub const MAX_OFFERED: usize = 16;
/// Tools returned by one `find_tools` search.
pub const FOUND_PER_SEARCH: usize = 4;
/// What an open page is used with ([`discovered`]).
const PAGE_TOOLS: &str = "browser_read, browser_act";
pub(crate) const FOUND_PREFIX: &str = "Tools now available: ";

/// Tool description vectors per embedding model, computed once per process.
#[derive(Clone, Default)]
pub struct VectorCache(Arc<Mutex<HashMap<String, Arc<Vec<f32>>>>>);

const STOP_WORDS: [&str; 24] = [
    "the", "and", "for", "with", "this", "that", "you", "your", "from", "are", "can", "use", "uses", "when",
    "what", "who", "how", "not", "all", "any", "its", "into", "one", "about",
];

fn words(text: &str) -> BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !STOP_WORDS.contains(w))
        .map(str::to_string)
        .collect()
}

/// Same word, allowing for inflection: equal first five characters (or the whole shorter word).
fn same_stem(a: &str, b: &str) -> bool {
    let n = a.chars().count().min(b.chars().count()).min(5);
    n >= 3 && a.chars().take(n).eq(b.chars().take(n))
}

/// Share of the query's words that the tool's name or description mentions, in `[0, 1]`.
pub fn lexical(query: &BTreeSet<String>, def: &ToolDef) -> f32 {
    if query.is_empty() {
        return 0.0;
    }
    let tool = words(&format!("{} {}", def.name.replace('_', " "), def.description));
    let hits = query
        .iter()
        .filter(|q| tool.iter().any(|t| same_stem(q, t)))
        .count();
    hits as f32 / query.len() as f32
}

fn tool_text(def: &ToolDef) -> String {
    format!("{}: {}", def.name.replace('_', " "), def.description)
}

/// Scores candidate tools against `query`, best first (ties by name, for stable prompts).
pub async fn rank<'a>(
    candidates: Vec<&'a ToolDef>,
    query: &str,
    embedder: Option<&dyn Embedder>,
    cache: &VectorCache,
) -> Vec<(&'a ToolDef, f32)> {
    let q = words(query);
    let mut scored: Vec<(&ToolDef, f32)> = candidates.into_iter().map(|d| (d, lexical(&q, d))).collect();
    if let Some(e) = embedder
        && let Some(similarity) = similarities(e, query, &scored, cache).await
    {
        for ((_, score), sim) in scored.iter_mut().zip(similarity) {
            *score += sim;
        }
    }
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.name.cmp(b.0.name)));
    scored
}

/// Cosine similarity of the query with each tool, or `None` when the embedder fails (the words
/// still count).
async fn similarities(
    e: &dyn Embedder,
    query: &str,
    tools: &[(&ToolDef, f32)],
    cache: &VectorCache,
) -> Option<Vec<f32>> {
    let key = |d: &ToolDef| format!("{}\u{0}{}\u{0}{}", e.model(), d.name, d.description.len());
    let missing: Vec<&ToolDef> = {
        let c = cache.0.lock().ok()?;
        tools
            .iter()
            .map(|(d, _)| *d)
            .filter(|d| !c.contains_key(&key(d)))
            .collect()
    };
    // Every tool at once is far more than a model takes: a few at a time, each kept as it comes.
    for batch in missing.chunks(e.max_batch().max(1)) {
        let vectors = e
            .embed(batch.iter().map(|d| tool_text(d)).collect(), EmbedKind::Passage)
            .await
            .ok()?;
        let mut c = cache.0.lock().ok()?;
        for (d, v) in batch.iter().zip(vectors) {
            c.insert(key(d), Arc::new(v));
        }
    }
    let q = e
        .embed(vec![query.chars().take(2000).collect()], EmbedKind::Query)
        .await
        .ok()?
        .into_iter()
        .next()?;
    let c = cache.0.lock().ok()?;
    Some(
        tools
            .iter()
            .map(|(d, _)| c.get(&key(d)).map_or(0.0, |v| cosine(&q, v)))
            .collect(),
    )
}

/// The tools to offer for a request.
pub async fn select(
    registry: &Registry,
    query: &str,
    embedder: Option<&dyn Embedder>,
    cache: &VectorCache,
    max: usize,
) -> BTreeSet<String> {
    let all: Vec<&ToolDef> = registry.defs().filter(|d| d.name != FIND_TOOLS).collect();
    if all.len() <= max {
        return all.iter().map(|d| d.name.to_string()).collect();
    }
    let mut offered: BTreeSet<String> = all
        .iter()
        .filter(|d| d.core)
        .map(|d| d.name.to_string())
        .collect();
    offered.insert(FIND_TOOLS.to_string());
    // A tool the request names exactly (a person, or a skill's steps) is offered first.
    for d in all.iter().filter(|d| !d.core && names(query, d.name)) {
        if offered.len() >= max {
            break;
        }
        offered.insert(d.name.to_string());
    }
    let rest: Vec<&ToolDef> = all
        .into_iter()
        .filter(|d| !d.core && !offered.contains(d.name))
        .collect();
    let with_vectors = embedder.is_some();
    for (d, score) in rank(rest, query, embedder, cache).await {
        if offered.len() >= max {
            break;
        }
        // Without vectors, a tool that shares no word with the request is not relevant.
        if with_vectors || score > 0.0 {
            offered.insert(d.name.to_string());
        }
    }
    offered
}

/// Whether `text` holds `name` as a whole identifier (not inside a longer one).
fn names(text: &str, name: &str) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(name).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(ident)
            && !text[at + name.len()..].chars().next().is_some_and(ident)
    })
}

/// Tools that `find_tools` made available earlier in the run, a feature turned on for it
/// (`request_feature`, ADR-0091), or the use of another one: a page that was opened is there to be read.
pub fn discovered(transcript: &[ChatMessage]) -> BTreeSet<String> {
    transcript
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|p| match p {
            Part::ToolResult {
                name,
                content,
                is_error: false,
                ..
            } if name == FIND_TOOLS || name == REQUEST => content.lines().next()?.strip_prefix(FOUND_PREFIX),
            // Following a skill may show what to correct in it (ADR-0095).
            Part::ToolResult {
                name,
                is_error: false,
                ..
            } if name == USE_SKILL => Some(IMPROVE_SKILL),
            Part::ToolResult {
                name,
                is_error: false,
                ..
            } if name == browser::OPEN => Some(PAGE_TOOLS),
            _ => None,
        })
        .flat_map(|line| line.trim_end_matches('.').split(", "))
        .map(str::to_string)
        .collect()
}

/// Runs a `find_tools` search: the best tools not offered yet. Returns the text for the model and
/// a summary for people.
pub async fn find(
    registry: &Registry,
    offered: &BTreeSet<String>,
    need: &str,
    embedder: Option<&dyn Embedder>,
    cache: &VectorCache,
) -> (String, String) {
    let candidates: Vec<&ToolDef> = registry
        .defs()
        .filter(|d| !d.internal && !offered.contains(d.name))
        .collect();
    let with_vectors = embedder.is_some();
    let found: Vec<&ToolDef> = rank(candidates, need, embedder, cache)
        .await
        .into_iter()
        .filter(|(_, s)| with_vectors || *s > 0.0)
        .take(FOUND_PER_SEARCH)
        .map(|(d, _)| d)
        .collect();
    if found.is_empty() {
        return (
            format!(
                "No other tool matches “{need}”. You already have every tool that could help; tell the \
                 user what cannot be done."
            ),
            "Looked for a tool; none matched.".into(),
        );
    }
    let names: Vec<&str> = found.iter().map(|d| d.name).collect();
    let mut text = format!("{FOUND_PREFIX}{}.", names.join(", "));
    for d in &found {
        text.push_str(&format!("\n- {}: {}", d.name, d.description));
    }
    (text, format!("Found tools: {}.", names.join(", ")))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::time::Duration;

    use bragnan_providers::{BoxFuture, Role};
    use serde_json::{Value, json};

    use super::*;
    use crate::tools::{Effect, Risk, Tool, ToolCtx, ToolError, ToolOutput};

    struct T(ToolDef);
    impl Tool for T {
        fn def(&self) -> &ToolDef {
            &self.0
        }
        fn call(&self, _: ToolCtx, _: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            Box::pin(async { Err(ToolError::Failed("unused".into())) })
        }
    }

    fn tool(name: &'static str, description: &'static str, core: bool) -> Arc<dyn Tool> {
        Arc::new(T(ToolDef {
            name,
            description,
            title: "t",
            parameters: json!({"type": "object"}),
            effect: Effect::Read,
            risk: Risk::Low,
            timeout: Duration::from_secs(1),
            internal: false,
            core,
        }))
    }

    fn registry(n_extra: usize) -> Registry {
        let mut r = Registry::default();
        r.register(tool("recall", "Search the user's memory and documents.", true))
            .unwrap();
        r.register(tool("send_email", "Send an email message to a recipient.", false))
            .unwrap();
        r.register(tool(
            "create_event",
            "Add an event to the user's calendar.",
            false,
        ))
        .unwrap();
        r.register(tool("get_weather", "Weather forecast for a city.", false))
            .unwrap();
        let names: Vec<&'static str> = (0..n_extra)
            .map(|i| &*Box::leak(format!("other_tool_{i}").into_boxed_str()))
            .collect();
        for n in names {
            r.register(tool(n, "Does something unrelated with spreadsheets.", false))
                .unwrap();
        }
        for t in crate::tools::builtin::all()
            .into_iter()
            .filter(|t| t.def().name == FIND_TOOLS)
        {
            r.register(t).unwrap();
        }
        r
    }

    #[tokio::test]
    async fn small_registries_offer_everything() {
        let r = registry(0);
        let s = select(&r, "hello", None, &VectorCache::default(), MAX_OFFERED).await;
        assert_eq!(s.len(), 4);
        assert!(!s.contains(FIND_TOOLS), "no discovery when nothing is hidden");
    }

    #[test]
    fn a_page_that_was_opened_can_be_read() {
        let opened = |is_error| {
            discovered(&[ChatMessage {
                role: Role::User,
                parts: vec![Part::ToolResult {
                    call_id: "c".into(),
                    name: browser::OPEN.into(),
                    content: "Opened https://example.com/.".into(),
                    is_error,
                }],
            }])
        };
        assert!(opened(false).contains(browser::READ) && opened(false).contains(browser::ACT));
        assert!(opened(true).is_empty());
    }

    #[tokio::test]
    async fn large_registries_offer_core_relevant_and_discovery() {
        let r = registry(20);
        let s = select(
            &r,
            "Please send an email to Anna",
            None,
            &VectorCache::default(),
            5,
        )
        .await;
        assert!(s.contains("recall"), "core");
        assert!(s.contains(FIND_TOOLS));
        assert!(s.contains("send_email"), "relevant: {s:?}");
        assert!(!s.contains("get_weather"), "unrelated tools stay out: {s:?}");
        assert!(s.len() <= 5);
    }

    #[tokio::test]
    async fn found_tools_become_available_from_the_transcript() {
        let r = registry(20);
        let offered: BTreeSet<String> = ["recall".to_string()].into();
        let (text, summary) = find(&r, &offered, "calendar events", None, &VectorCache::default()).await;
        assert!(text.starts_with("Tools now available: create_event"), "{text}");
        assert!(summary.contains("create_event"));
        let transcript = vec![ChatMessage {
            role: Role::User,
            parts: vec![Part::ToolResult {
                call_id: "c1".into(),
                name: FIND_TOOLS.into(),
                content: text,
                is_error: false,
            }],
        }];
        let d = discovered(&transcript);
        assert!(d.contains("create_event"), "{d:?}");
        let (none, _) = find(&r, &offered, "zzzz qqqq", None, &VectorCache::default()).await;
        assert!(none.starts_with("No other tool"));
    }

    #[tokio::test]
    async fn tools_named_in_the_request_come_first() {
        let r = registry(20);
        let query = "Spreadsheets, spreadsheets: use get_weather, not other_tool_1x or my_get_weather";
        let s = select(&r, query, None, &VectorCache::default(), 4).await;
        assert!(s.contains("get_weather"), "{s:?}");
        assert!(names("call get_weather.", "get_weather"));
        assert!(!names("my_get_weather", "get_weather"));
        assert!(!names("get_weather2", "get_weather"));
    }

    /// A model that takes three texts at a time, and says how many it was sent.
    #[derive(Default)]
    struct Small {
        sent: Mutex<Vec<usize>>,
    }
    impl Embedder for Small {
        fn model(&self) -> &str {
            "test:small"
        }
        fn dim(&self) -> usize {
            1
        }
        fn local(&self) -> bool {
            true
        }
        fn max_batch(&self) -> usize {
            3
        }
        fn embed<'a>(
            &'a self,
            texts: Vec<String>,
            _: EmbedKind,
        ) -> BoxFuture<'a, Result<Vec<Vec<f32>>, bragnan_core::Error>> {
            self.sent.lock().unwrap().push(texts.len());
            Box::pin(async move { Ok(vec![vec![1.0]; texts.len()]) })
        }
    }

    #[tokio::test]
    async fn the_model_never_gets_all_the_tools_at_once() {
        let (r, model, cache) = (registry(20), Small::default(), VectorCache::default());
        select(&r, "Send an email", Some(&model), &cache, 5).await;
        let sent = std::mem::take(&mut *model.sent.lock().unwrap());
        assert!(sent.iter().all(|n| *n <= 3), "{sent:?}");
        // The tools, then the question.
        let ranked = cache.0.lock().unwrap().len();
        assert!(ranked >= 20, "{ranked}");
        assert_eq!(sent.iter().sum::<usize>(), ranked + 1);
        // Each tool is read once.
        select(&r, "Send an email", Some(&model), &cache, 5).await;
        assert_eq!(*model.sent.lock().unwrap(), [1]);
    }

    #[test]
    fn stems_tolerate_inflection() {
        assert!(same_stem("emails", "email"));
        assert!(same_stem("calendar", "calendars"));
        assert!(!same_stem("send", "sell"));
    }
}
