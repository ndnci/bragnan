//! What a run does when a model fails, and when it goes round in circles (ADR-0085).
//!
//! Two independent halves, both decided here without any I/O so that they can be read and tested
//! on their own; the executor applies them:
//! - a failed call is made again after a growing wait when the failure is a passing one, then the
//!   run moves to the next model;
//! - an action repeated without anything new is not made again, then the run gets one fresh start,
//!   then it asks the person.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bragnan_core::config::RequestLimits;
use bragnan_providers::{ChatMessage, ErrorKind, Part, ProviderError, Role};
use serde_json::Value;
use uuid::Uuid;

/// The first wait before a call is made again; it doubles each time.
const FIRST_WAIT: Duration = Duration::from_secs(1);
/// No wait is longer. A provider asking for more is left for the next model.
pub const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// How long a model that kept failing is left alone by the requests that have another one.
const REST: Duration = Duration::from_secs(60);
/// A call that took longer to fail is not made again.
const TOO_LONG: Duration = Duration::from_secs(60);

/// What the administrator chose (Administration → Shared models), and what one request may use
/// (ADR-0098).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reliability {
    /// How many times a call is made again after a passing failure.
    pub retries: u32,
    /// Whether a request goes on with another provider's model once the profile's are exhausted.
    pub failover: bool,
    /// What the first wait is: [`FIRST_WAIT`], or next to nothing in tests.
    pub first_wait: Duration,
    /// What a request may use before it stops or waits for the person.
    pub limits: RequestLimits,
}

impl Reliability {
    pub fn new(retries: u32, failover: bool) -> Self {
        Self {
            retries,
            failover,
            first_wait: FIRST_WAIT,
            limits: RequestLimits::DEFAULT,
        }
    }

    pub fn from_config(cfg: &bragnan_core::config::Config) -> Self {
        Self {
            limits: cfg.requests,
            ..Self::new(cfg.model_retries, cfg.model_failover)
        }
    }

    /// One call, and only the models the profile lists.
    pub const NONE: Self = Self {
        retries: 0,
        failover: false,
        first_wait: FIRST_WAIT,
        limits: RequestLimits::DEFAULT,
    };

    /// How long to wait before making the call again after `error`, when it is worth it. `made`
    /// is how many times it was already made again; `random` is between 0 and 1, so that many
    /// requests refused together do not all come back together. `took` is how long the call took
    /// to fail: one that hung is not made again, the person has waited enough.
    pub fn wait(&self, error: &ProviderError, made: u32, took: Duration, random: f64) -> Option<Duration> {
        if made >= self.retries || !error.kind.passing() || took > TOO_LONG {
            return None;
        }
        if let Some(asked) = error.retry_after {
            return (asked <= LONGEST_WAIT).then_some(asked.max(self.first_wait));
        }
        let full = self
            .first_wait
            .saturating_mul(1 << made.min(16))
            .min(LONGEST_WAIT);
        Some(full.mul_f64(0.5 + random.clamp(0.0, 1.0) / 2.0))
    }
}

/// A number between 0 and 1.
pub fn random() -> f64 {
    let mut byte = [0u8; 1];
    // Without it, the waits are only less spread.
    let _ = getrandom::fill(&mut byte);
    f64::from(byte[0]) / 255.0
}

/// The models left alone for a moment, by provider and name. In this process only: it spares
/// calls that would fail, it decides nothing that must be remembered.
static RESTING: LazyLock<Mutex<HashMap<(Uuid, String), Instant>>> = LazyLock::new(Mutex::default);

/// Leaves a model alone for a moment: it just failed `error` after every new attempt. Only for
/// passing failures: the others are about the request or the key, which may be right next time.
pub fn rest(provider: Option<Uuid>, model: &str, error: &ProviderError) {
    let Some(provider) = provider.filter(|_| error.kind.passing() && error.kind != ErrorKind::Network) else {
        return;
    };
    let until = Instant::now() + error.retry_after.unwrap_or(REST).clamp(REST, 10 * REST);
    let mut resting = RESTING.lock().unwrap_or_else(PoisonError::into_inner);
    resting.retain(|_, until| *until > Instant::now());
    resting.insert((provider, model.to_owned()), until);
}

/// A model that answered is not left alone any more.
pub fn works(provider: Option<Uuid>, model: &str) {
    if let Some(provider) = provider {
        let mut resting = RESTING.lock().unwrap_or_else(PoisonError::into_inner);
        resting.remove(&(provider, model.to_owned()));
    }
}

pub fn is_resting(provider: Option<Uuid>, model: &str) -> bool {
    provider.is_some_and(|provider| {
        RESTING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(provider, model.to_owned()))
            .is_some_and(|until| *until > Instant::now())
    })
}

/// How long a model that refused tools is asked without them. Its server may be set up for them meanwhile.
const NO_TOOLS: Duration = Duration::from_secs(60 * 60);

/// The models that refused tools, by provider and name: they answer without (ADR-0141). In this process
/// only: once forgotten, one refused call tells it again.
static WITHOUT_TOOLS: LazyLock<Mutex<HashMap<(Uuid, String), Instant>>> = LazyLock::new(Mutex::default);

/// A model just said that it cannot use tools.
pub fn refused_tools(provider: Option<Uuid>, model: &str) {
    let Some(provider) = provider else { return };
    let mut without = WITHOUT_TOOLS.lock().unwrap_or_else(PoisonError::into_inner);
    without.retain(|_, until| *until > Instant::now());
    without.insert((provider, model.to_owned()), Instant::now() + NO_TOOLS);
}

/// Whether a model said not long ago that it cannot use tools.
pub fn refuses_tools(provider: Option<Uuid>, model: &str) -> bool {
    provider.is_some_and(|provider| {
        WITHOUT_TOOLS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(provider, model.to_owned()))
            .is_some_and(|until| *until > Instant::now())
    })
}

/// The models that refused pictures, the same way (ADR-0145).
static WITHOUT_PICTURES: LazyLock<Mutex<HashMap<(Uuid, String), Instant>>> = LazyLock::new(Mutex::default);

/// A model just said that it does not see pictures.
pub fn refused_pictures(provider: Option<Uuid>, model: &str) {
    let Some(provider) = provider else { return };
    let mut without = WITHOUT_PICTURES.lock().unwrap_or_else(PoisonError::into_inner);
    without.retain(|_, until| *until > Instant::now());
    without.insert((provider, model.to_owned()), Instant::now() + NO_TOOLS);
}

/// Whether a model said not long ago that it does not see pictures.
pub fn refuses_pictures(provider: Option<Uuid>, model: &str) -> bool {
    provider.is_some_and(|provider| {
        WITHOUT_PICTURES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(provider, model.to_owned()))
            .is_some_and(|until| *until > Instant::now())
    })
}

/// An action the run asked for, as the guard sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub tool: String,
    pub arguments: Value,
    /// Reading changes nothing: the same reading may be right again after a change.
    pub reads: bool,
    /// What it gave; `None` while it has not been made.
    pub result: Option<Outcome>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub content: String,
    pub is_error: bool,
}

impl Action {
    fn same(&self, other: &Action) -> bool {
        self.tool == other.tool && self.arguments == other.arguments
    }
}

/// What to do with the next action, given those before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Make,
    /// Made, and the model is told that it already did this.
    MakeAndSay,
    /// Not made: it already gave this.
    Known(String),
    /// Not made: the run goes round in circles.
    Circles,
}

/// An action that keeps giving the same thing is made twice, its result is given back the third
/// time, and the fourth is a circle.
const MADE: usize = 2;
const GIVEN_BACK: usize = 3;
/// The same action when its result changes each time (the next page, a state that moves).
const SAME_ACTION: usize = 5;
/// Readings in a row that all gave the same thing, whatever was asked.
const SAME_ANSWERS: usize = 5;
/// An error this short says nothing on its own ("failed").
const TELLING: usize = 2;

/// Looks at what the run already did before it makes `next`.
pub fn judge(before: &[Action], next: &Action) -> Verdict {
    // After a change, what was read before may read differently.
    let since_change = before
        .iter()
        .rposition(|a| !a.reads && a.result.as_ref().is_some_and(|r| !r.is_error) && !a.same(next))
        .map_or(0, |i| i + 1);
    let relevant = if next.reads {
        &before[since_change..]
    } else {
        before
    };
    let same: Vec<_> = relevant.iter().filter(|a| a.same(next)).collect();
    let last = same.iter().rev().find_map(|a| a.result.as_ref());
    // Scrolling a page is the same action each time, and gives something else: that is not stuck.
    let times = same
        .iter()
        .filter(|a| a.result.is_none() || a.result.as_ref() == last)
        .count();

    if next.reads {
        // Other words, same answer ("Nothing found"): asking again differently does not help.
        let same_answers = relevant
            .iter()
            .rev()
            .take_while(|a| a.tool == next.tool)
            .filter_map(|a| a.result.as_ref())
            .collect::<Vec<_>>();
        if let Some(last) = same_answers.first().filter(|r| r.content.len() > TELLING) {
            let in_a_row = same_answers
                .iter()
                .take_while(|r| r.content == last.content)
                .count();
            if in_a_row >= SAME_ANSWERS {
                return Verdict::Circles;
            }
        }
    }
    if times >= GIVEN_BACK || same.len() >= SAME_ACTION {
        return Verdict::Circles;
    }
    if times >= MADE {
        return last.map_or(Verdict::Circles, |r| Verdict::Known(r.content.clone()));
    }
    if times > 0 {
        return Verdict::MakeAndSay;
    }
    Verdict::Make
}

const SAID: &str =
    "\n\n[You already did exactly this in this request. Do not do it again unless something changed.]";
const KNOWN: &str = "Not done again: you already did exactly this, and it gave the same thing each time. Use \
                     what it gave, try something else, or answer. It gave:\n";
const RESTART: &str = "[System notice] You are going round in circles";

/// A result the model is told it already had.
pub fn say(content: &str) -> String {
    format!("{content}{SAID}")
}

/// What the model gets instead of doing the same thing a third time.
pub fn given_back(content: &str) -> String {
    format!("{KNOWN}{content}")
}

/// A result without what was added around it.
fn plain(content: &str) -> &str {
    let content = content.strip_prefix(KNOWN).unwrap_or(content);
    content.strip_suffix(SAID).unwrap_or(content)
}

/// The actions of a transcript, in order; `reads` says whether a tool changes nothing.
pub fn actions(transcript: &[ChatMessage], reads: impl Fn(&str) -> bool) -> Vec<Action> {
    let results: HashMap<&str, Outcome> = transcript
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|p| match p {
            Part::ToolResult {
                call_id,
                content,
                is_error,
                ..
            } => Some((
                call_id.as_str(),
                Outcome {
                    content: plain(content).to_owned(),
                    is_error: *is_error,
                },
            )),
            _ => None,
        })
        .collect();
    transcript
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|p| match p {
            Part::ToolCall {
                id, name, arguments, ..
            } => Some(Action {
                tool: name.clone(),
                arguments: arguments.clone(),
                reads: reads(name),
                result: results.get(id.as_str()).cloned(),
            }),
            _ => None,
        })
        .collect()
}

/// How many actions failed in a row at the end of the transcript, since its fresh start if any.
pub fn failures_in_a_row(transcript: &[ChatMessage]) -> usize {
    transcript
        .iter()
        .rev()
        .take_while(|m| !is_restart(m))
        .flat_map(|m| m.parts.iter().rev())
        .filter_map(|p| match p {
            Part::ToolResult { is_error, .. } => Some(*is_error),
            _ => None,
        })
        .take_while(|failed| *failed)
        .count()
}

/// What gives the run its fresh start: where it is, and what is asked of it now.
pub fn restart_notice(why: &str) -> ChatMessage {
    ChatMessage::text(
        Role::User,
        format!(
            "{RESTART}: {why}. Stop, and look at the request again. What you already learned is above and \
             still right: do not ask for it again. In one sentence, say why the last actions did not help. \
             Then take another way to reach the goal (another tool, other words, a smaller step), or, if \
             you have enough, answer now. If you cannot go on without the user, say what is missing."
        ),
    )
}

fn is_restart(m: &ChatMessage) -> bool {
    m.role == Role::User && m.text_content().starts_with(RESTART)
}

/// Whether the run already had its fresh start.
pub fn restarted(transcript: &[ChatMessage]) -> bool {
    transcript.iter().any(is_restart)
}

/// The transcript after a fresh start: of results that said the same thing, only the last is kept
/// in full, so that the circle does not draw the model back in.
pub fn condensed(transcript: Vec<ChatMessage>) -> Vec<ChatMessage> {
    if !restarted(&transcript) {
        return transcript;
    }
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<ChatMessage> = transcript
        .into_iter()
        .rev()
        .map(|mut m| {
            for p in m.parts.iter_mut().rev() {
                if let Part::ToolResult { name, content, .. } = p
                    && !seen.insert((name.clone(), plain(content).to_owned()))
                {
                    *content = "[The same as below.]".into();
                }
            }
            m
        })
        .collect();
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const QUICK: Duration = Duration::from_millis(80);

    fn busy(retry_after: Option<u64>) -> ProviderError {
        ProviderError {
            retry_after: retry_after.map(Duration::from_secs),
            ..ProviderError::new(ErrorKind::RateLimited, "busy")
        }
    }

    #[test]
    fn the_wait_doubles_up_to_its_limit_and_then_stops() {
        let five = Reliability::new(5, true);
        let waits: Vec<u64> = (0..5)
            .map(|n| five.wait(&busy(None), n, QUICK, 1.0).expect("some").as_secs())
            .collect();
        assert_eq!(waits, [1, 2, 4, 8, 16]);
        assert_eq!(five.wait(&busy(None), 5, QUICK, 1.0), None);
        assert_eq!(
            Reliability::new(10, true).wait(&busy(None), 9, QUICK, 1.0),
            Some(LONGEST_WAIT)
        );
        // Never less than half of it.
        assert_eq!(
            five.wait(&busy(None), 2, QUICK, 0.0),
            Some(Duration::from_secs(2))
        );
        assert_eq!(Reliability::NONE.wait(&busy(None), 0, QUICK, 1.0), None);
    }

    #[test]
    fn the_provider_s_own_wait_is_kept_unless_it_is_too_long() {
        let five = Reliability::new(5, true);
        assert_eq!(
            five.wait(&busy(Some(12)), 0, QUICK, 0.0),
            Some(Duration::from_secs(12))
        );
        assert_eq!(five.wait(&busy(Some(0)), 3, QUICK, 0.0), Some(FIRST_WAIT));
        assert_eq!(five.wait(&busy(Some(31)), 0, QUICK, 0.0), None);
        // Nor is a call that hung made again.
        assert_eq!(five.wait(&busy(None), 0, Duration::from_secs(61), 0.0), None);
    }

    #[test]
    fn what_would_fail_again_is_not_tried_again() {
        let five = Reliability::new(5, true);
        for (kind, again) in [
            (ErrorKind::RateLimited, true),
            (ErrorKind::Unavailable, true),
            (ErrorKind::Network, true),
            (ErrorKind::Auth, false),
            (ErrorKind::Quota, false),
            (ErrorKind::BadRequest, false),
            (ErrorKind::ModelNotFound, false),
            (ErrorKind::Blocked, false),
        ] {
            let wait = five.wait(&ProviderError::new(kind, "x"), 0, QUICK, 0.5);
            assert_eq!(wait.is_some(), again, "{kind:?}");
        }
    }

    #[test]
    fn a_model_that_kept_failing_rests_until_it_works() {
        let id = Some(Uuid::now_v7());
        rest(id, "m", &ProviderError::new(ErrorKind::Auth, "x"));
        assert!(!is_resting(id, "m"), "a key may be right next time");
        rest(id, "m", &busy(None));
        assert!(is_resting(id, "m"));
        assert!(!is_resting(id, "other"));
        assert!(!is_resting(None, "m"));
        works(id, "m");
        assert!(!is_resting(id, "m"));
    }

    fn action(tool: &str, arguments: &Value, result: &str) -> Action {
        Action {
            tool: tool.into(),
            arguments: arguments.clone(),
            reads: !tool.starts_with("create"),
            result: Some(Outcome {
                content: result.into(),
                is_error: false,
            }),
        }
    }

    fn next(tool: &str, arguments: &Value) -> Action {
        Action {
            result: None,
            ..action(tool, arguments, "")
        }
    }

    #[test]
    fn the_same_action_is_made_twice_then_answered_from_memory_then_a_circle() {
        let a = json!({"q": "x"});
        let mut before = Vec::new();
        assert_eq!(judge(&before, &next("search", &a)), Verdict::Make);
        before.push(action("search", &a, "one thing"));
        assert_eq!(judge(&before, &next("search", &a)), Verdict::MakeAndSay);
        before.push(action("search", &a, "one thing"));
        assert_eq!(
            judge(&before, &next("search", &a)),
            Verdict::Known("one thing".into())
        );
        before.push(action("search", &a, "one thing"));
        assert_eq!(judge(&before, &next("search", &a)), Verdict::Circles);
        assert_eq!(judge(&before, &next("read", &a)), Verdict::Make);
    }

    #[test]
    fn the_same_action_that_gives_something_new_is_not_stuck() {
        let a = json!({"by": "page"});
        let pages: Vec<String> = (0..5).map(|i| format!("page {i}")).collect();
        let before: Vec<_> = pages.iter().map(|p| action("scroll", &a, p)).collect();
        assert_eq!(judge(&before[..4], &next("scroll", &a)), Verdict::MakeAndSay);
        assert_eq!(judge(&before, &next("scroll", &a)), Verdict::Circles);
    }

    #[test]
    fn two_actions_taking_turns_are_a_circle_too() {
        let (a, b) = (json!({"q": "a"}), json!({"q": "b"}));
        let before: Vec<_> = (0..3)
            .flat_map(|_| [action("search", &a, "A"), action("read", &b, "B")])
            .collect();
        assert_eq!(
            judge(&before[..4], &next("search", &a)),
            Verdict::Known("A".into())
        );
        assert_eq!(judge(&before, &next("search", &a)), Verdict::Circles);
    }

    #[test]
    fn reading_again_after_a_change_is_right_and_the_same_change_is_not() {
        let (list, one, two, three) = (json!({}), json!({"t": 1}), json!({"t": 2}), json!({"t": 3}));
        let before = [
            action("list", &list, "0"),
            action("create", &one, "ok"),
            action("list", &list, "1"),
            action("create", &two, "ok"),
            action("list", &list, "2"),
            action("create", &three, "ok"),
        ];
        assert_eq!(judge(&before, &next("list", &list)), Verdict::Make);
        let twice = [
            action("create", &one, "ok"),
            action("list", &list, "1"),
            action("create", &one, "ok"),
            action("list", &list, "1"),
        ];
        assert_eq!(judge(&twice, &next("create", &one)), Verdict::Known("ok".into()));
    }

    #[test]
    fn readings_that_all_say_the_same_are_a_circle_whatever_was_asked() {
        let questions: Vec<Value> = (0..6).map(|i| json!({ "q": i })).collect();
        let before: Vec<_> = questions[..5]
            .iter()
            .map(|q| action("search", q, "Nothing found."))
            .collect();
        assert_eq!(judge(&before[..4], &next("search", &questions[5])), Verdict::Make);
        assert_eq!(judge(&before, &next("search", &questions[5])), Verdict::Circles);
        assert_eq!(judge(&before, &next("read", &questions[5])), Verdict::Make);
    }

    fn asked(id: &str, name: &str) -> ChatMessage {
        ChatMessage {
            role: Role::Assistant,
            parts: vec![Part::ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: json!({}),
                signature: None,
            }],
        }
    }

    fn gave(id: &str, name: &str, content: String, is_error: bool) -> ChatMessage {
        ChatMessage {
            role: Role::User,
            parts: vec![Part::ToolResult {
                call_id: id.into(),
                name: name.into(),
                content,
                is_error,
            }],
        }
    }

    #[test]
    fn what_is_added_around_a_result_does_not_make_it_another_one() {
        let transcript = [
            asked("1", "search"),
            gave("1", "search", "one thing".into(), false),
            asked("2", "search"),
            gave("2", "search", say("one thing"), false),
            asked("3", "search"),
            gave("3", "search", given_back("one thing"), false),
            asked("4", "search"),
        ];
        let all = actions(&transcript, |_| true);
        assert_eq!(all.len(), 4);
        assert_eq!(judge(&all[..2], &all[3]), Verdict::Known("one thing".into()));
        assert_eq!(judge(&all[..3], &all[3]), Verdict::Circles);
    }

    #[test]
    fn failures_are_counted_across_turns_and_again_after_a_fresh_start() {
        let mut transcript = vec![
            asked("1", "a"),
            gave("1", "a", "ok".into(), false),
            asked("2", "b"),
            gave("2", "b", "no".into(), true),
            asked("3", "c"),
            gave("3", "c", "no".into(), true),
        ];
        assert_eq!(failures_in_a_row(&transcript), 2);
        assert!(!restarted(&transcript));
        transcript.push(restart_notice("several actions failed in a row"));
        assert!(restarted(&transcript));
        assert_eq!(failures_in_a_row(&transcript), 0);
    }

    #[test]
    fn a_fresh_start_keeps_each_result_once() {
        let transcript = vec![
            asked("1", "search"),
            gave("1", "search", "one thing".into(), false),
            asked("2", "search"),
            gave("2", "search", say("one thing"), false),
        ];
        assert_eq!(condensed(transcript.clone()), transcript);
        let after = condensed([transcript, vec![restart_notice("x")]].concat());
        let contents: Vec<_> = after
            .iter()
            .flat_map(|m| &m.parts)
            .filter_map(|p| match p {
                Part::ToolResult { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(contents[0], "[The same as below.]");
        assert!(contents[1].starts_with("one thing"));
    }
}
