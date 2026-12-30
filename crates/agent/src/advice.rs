//! What the person could have chosen, proposed where it helps (ADR-0230): thinking longer, asking other models, a deep
//! research, letting something they ask again and again come by itself, or a request that cannot wait go first. People do not know every choice of the composer, nor when
//! each is worth it.
//!
//! The assistant writes the first four with its answer, as a view: no model is asked anything more. What was asked again
//! is counted here, and the last one is read in the words of the person, without a model. None of them does anything by itself: the person presses.

use std::collections::BTreeSet;

use bragnan_core::error::Error;
use bragnan_core::features::On;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_providers::thinking::Thinking;
use time::Date;
use uuid::Uuid;

use crate::goals;
use crate::private::Private;
use crate::runs::Run;
use crate::urgent::{self, Rule};

pub const FEATURE: &str = "advice";

/// In a row that nobody took, before it stops.
const IGNORED: i64 = 5;
/// How long it stops, in days. The next one that nobody takes stops it again.
const QUIET_DAYS: i32 = 30;

/// On how many days, today included, nearly the same thing was asked before it is proposed that it comes by itself.
const DAYS: usize = 3;
/// How far back, in days, and how many of the latest messages are looked at.
const LOOKED_BACK: i32 = 60;
const LOOKED_AT: i64 = 300;
/// Longer than this, a message is a text they pasted.
const SHORT: i32 = 600;
/// The share of the words of two messages that both have, to ask for the same thing.
const ALIKE: f32 = 0.5;
/// With fewer words that say something, two messages are alike by chance ("Go on", "Thank you").
const ENOUGH: usize = 2;

/// Words that say that it cannot wait, in every language of Bragnan: exact ones only. cspell:disable
const PRESSING: [&str; 25] = [
    "urgent",
    "urgently",
    "asap",
    "urgence",
    "urgente",
    "dringend",
    "eilig",
    "spoed",
    "brådskande",
    "haster",
    "kiireellinen",
    "kiire",
    "срочно",
    "терміново",
    "acil",
    "təcili",
    "عاجل",
    "շտապ",
    "სასწრაფოდ",
    "तुरंत",
    "至急",
    "緊急",
    "긴급",
    "紧急",
    "加急",
];
// cspell:enable

/// What can be proposed under this answer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ways {
    pub think: bool,
    pub compare: bool,
    pub research: bool,
    /// The answer goes over what they asked before it is given (ADR-0237).
    pub check: bool,
    /// They asked for nearly the same thing on several days: it could come by itself.
    pub automate: bool,
    /// It goes on by itself until all of it is done (ADR-0193).
    pub goal: bool,
}

impl Ways {
    fn open(self, way: &str) -> bool {
        match way {
            "think" => self.think,
            "compare" => self.compare,
            "research" => self.research,
            "check" => self.check,
            "automate" => self.automate,
            "goal" => self.goal,
            _ => false,
        }
    }

    /// `answer` without an advice that is not open: a model may write one that nobody asked it for, and the person or
    /// the instance may want none.
    pub fn only(self, answer: &str) -> String {
        const START: &str = "```view:advice";
        if !answer.contains(START) || bragnan_views::advised(answer).is_some_and(|way| self.open(way)) {
            return answer.to_owned();
        }
        let mut kept = String::with_capacity(answer.len());
        let mut rest = answer;
        while let Some((before, view)) = rest.split_once(START) {
            kept.push_str(before.trim_end());
            rest = view.split_once("\n```").map_or("", |(_, after)| after);
        }
        kept.push_str(rest);
        kept.trim_end().to_owned()
    }

    /// What the instructions of the request say of it; nothing when no way is open.
    pub fn guide(self) -> Option<String> {
        let open: Vec<&str> = [
            (
                self.check,
                "check (your next answer is gone over point by point before they see it, and corrected): they gave several conditions to \
                 respect at once, such as a diet, a budget or a number of things, in something long, or they say that you missed one",
            ),
            (
                self.think,
                "think (you take longer over it): the question is hard and part of your answer is unsure, or they doubt your answer, even when \
                 you are sure of it",
            ),
            (
                self.compare,
                "compare (other models answer the same message): they are still not satisfied after you went over it again",
            ),
            (
                self.research,
                "research (a deep research): it takes many sources to read and compare, more than you could here",
            ),
            (
                self.goal,
                "goal (you go on by yourself, turn after turn, until all of it is done): they asked for long work, you did only a part of \
                 it here, and you can do the rest without them",
            ),
        ]
        .into_iter()
        .filter_map(|(open, what)| open.then_some(what))
        .collect();
        let mut told = String::new();
        if !open.is_empty() {
            told = format!(
                "\nThe person may not know what else Bragnan can do with this request. When one of these would clearly \
                 give them a better answer, end yours with one view:advice, and do not speak of it in the text: {}. Most \
                 answers need none: never after small talk, a simple question, or something you did for them.",
                open.join("; ")
            );
        }
        if self.automate {
            told.push_str(
                "\nThe person asked for nearly the same thing on several days lately, and may not know that you can do it by \
                 yourself at a fixed hour. If a new answer each day or week would serve them, end yours with one view:advice \
                 whose way is automate, even after a simple question, and whose why says what would come and how often; do \
                 not speak of it in the text. Not when their message is a remark about an answer, or something to do once.",
            );
        }
        (!told.is_empty()).then_some(told)
    }
}

/// Whether anything is proposed to this person now: they and the instance let it, and they did not leave the last ones.
async fn wanted(tx: &mut Tx, features: &On) -> Result<bool, Error> {
    if !features.has(FEATURE) || !bragnan_identity::profile::preferences(tx).await?.advice {
        return Ok(false);
    }
    let left: bool = sqlx::query_scalar(
        "SELECT count(*) = $1 AND bool_and(NOT advice_taken) AND max(created_at) > now() - make_interval(days => $2)
           FROM (SELECT advice_taken, created_at FROM runs
                  WHERE user_id = app_user() AND advice IS NOT NULL
                  ORDER BY created_at DESC LIMIT $1) latest",
    )
    .bind(IGNORED)
    .bind(QUIET_DAYS)
    .fetch_one(&mut **tx)
    .await
    .map(|left: Option<bool>| left.unwrap_or(false))
    .map_err(db_err)?;
    Ok(!left)
}

/// Whether the person asked this themselves, in an ordinary conversation where a button can be pressed.
fn ordinary(run: &Run) -> bool {
    run.trigger == "user"
        && run.parent_run_id.is_none()
        && run.purpose.is_none()
        && run.interprets.is_none()
        && !run.compared
        && run.space_id.is_none()
        && run.private.as_deref().and_then(Private::parse) != Some(Private::Blank)
}

/// What may be proposed under the answer of `run`. `can`: what the instance, the role and the model allow.
pub async fn ways(tx: &mut Tx, features: &On, run: &Run, can: Ways) -> Result<Ways, Error> {
    if !ordinary(run) || !wanted(tx, features).await? {
        return Ok(Ways::default());
    }
    Ok(Ways {
        automate: can.automate && asked_again(tx, run).await?,
        think: can.think && run.thinking() != Some(Thinking::Deep),
        compare: can.compare,
        research: can.research && run.research.is_none(),
        check: can.check && !run.self_check,
        // One at a time in a conversation.
        goal: can.goal && goals::of_conversation(tx, run.conversation_id).await?.is_none(),
    })
}

/// A message of the person, among the latest.
#[derive(sqlx::FromRow)]
struct Asked {
    run: Uuid,
    text: String,
    /// The day it was sent, where they are.
    day: Date,
    /// Under its answer, it was proposed that it comes by itself.
    proposed: bool,
}

/// Whether the message of `run` asks for what the person asked for on other days, and nothing does it by itself yet. It is
/// proposed once for the same thing, whatever they made of it.
async fn asked_again(tx: &mut Tx, run: &Run) -> Result<bool, Error> {
    let asked: Vec<Asked> = sqlx::query_as(
        "SELECT r.id AS run, m.content AS text, (r.created_at AT TIME ZONE u.timezone)::date AS day,
                r.advice IS NOT DISTINCT FROM 'automate' AS proposed
           FROM runs r JOIN messages m ON m.id = r.input_message_id
           JOIN conversations v ON v.id = r.conversation_id JOIN users u ON u.id = r.user_id
          WHERE r.user_id = app_user() AND r.trigger = 'user' AND r.parent_run_id IS NULL AND r.purpose IS NULL
            AND r.interprets IS NULL AND NOT r.compared AND v.private IS NULL
            AND r.created_at > now() - make_interval(days => $2) AND char_length(m.content) <= $3
          ORDER BY r.id = $1 DESC, r.created_at DESC LIMIT $4",
    )
    .bind(run.id)
    .bind(LOOKED_BACK)
    .bind(SHORT)
    .bind(LOOKED_AT)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    // Its own message comes first, unless it is a text they pasted or a private one.
    if asked.first().is_none_or(|a| a.run != run.id) {
        return Ok(false);
    }
    let done: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws(' ', name, description, action_config->>'prompt') FROM automations
          WHERE user_id = app_user() AND status = 'active'",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let texts: Vec<&str> = asked
        .iter()
        .map(|a| a.text.as_str())
        .chain(done.iter().map(String::as_str))
        .collect();
    let words = words(tx, &texts).await?;
    let (said, automated) = words.split_at(asked.len().min(words.len()));
    let Some((now, before)) = said.split_first() else {
        return Ok(false);
    };
    if now.len() < ENOUGH || automated.iter().any(|a| within(now, a)) {
        return Ok(false);
    }
    let alike: Vec<&Asked> = asked
        .iter()
        .skip(1)
        .zip(before)
        .filter(|(_, words)| alike(now, words))
        .map(|(a, _)| a)
        .collect();
    let days: BTreeSet<Date> = alike.iter().map(|a| a.day).chain([asked[0].day]).collect();
    Ok(days.len() >= DAYS && alike.iter().all(|a| !a.proposed))
}

/// The words of each text that say what it is about: without the empty ones of the person's language, nor their endings.
async fn words(tx: &mut Tx, texts: &[&str]) -> Result<Vec<BTreeSet<String>>, Error> {
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let texts: Vec<String> = texts.iter().map(|t| spaced(t)).collect();
    let words: Vec<Vec<String>> = sqlx::query_scalar(
        "SELECT tsvector_to_array(to_tsvector($1::regconfig, t)) FROM unnest($2::text[]) WITH ORDINALITY AS x (t, n)
          ORDER BY n",
    )
    .bind(bragnan_memory::lang::ts_config(&locale))
    .bind(&texts)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(words.into_iter().map(BTreeSet::from_iter).collect())
}

/// `text` without its numbers and its marks: a date changes each time. What is written without spaces between words is cut
/// in pairs of letters.
fn spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last: Option<char> = None;
    for c in text.chars() {
        if joined(c) {
            if let Some(last) = last {
                out.extend([' ', last, c, ' ']);
            }
            last = Some(c);
            continue;
        }
        last = None;
        out.push(if c.is_alphabetic() || is_mark(c) { c } else { ' ' });
    }
    out
}

/// Whether both say mostly the same.
fn alike(a: &BTreeSet<String>, b: &BTreeSet<String>) -> bool {
    let both = a.intersection(b).count();
    both >= ENOUGH && both as f32 >= ALIKE * (a.len() + b.len() - both) as f32
}

/// Whether most of what `a` says is in `b`, which may say much more.
fn within(a: &BTreeSet<String>, b: &BTreeSet<String>) -> bool {
    let both = a.intersection(b).count();
    both >= ENOUGH && both as f32 >= ALIKE * a.len() as f32
}

/// The person had something made that comes by itself, in the conversation of `run`: the last advice to do so is followed.
pub async fn automated(tx: &mut Tx, run: Uuid) -> Result<(), Error> {
    followed(tx, run, "automate").await
}

/// The person did in the conversation of `run` what an answer had proposed there, in words of their own or in ours.
pub async fn followed(tx: &mut Tx, run: Uuid, way: &str) -> Result<(), Error> {
    sqlx::query(
        "UPDATE runs SET advice_taken = true
          WHERE id = (SELECT r.id FROM runs r JOIN runs now ON now.conversation_id = r.conversation_id
                       WHERE now.id = $1 AND r.advice = $2 ORDER BY r.created_at DESC LIMIT 1)",
    )
    .bind(run)
    .bind(way)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// Keeps what `run` proposed.
pub async fn keep(tx: &mut Tx, run: Uuid, way: &str) -> Result<(), Error> {
    sqlx::query("UPDATE runs SET advice = $2, advice_taken = false WHERE id = $1")
        .bind(run)
        .bind(way)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// The person did what `run` had proposed.
pub async fn taken(tx: &mut Tx, run: Uuid, way: &str) -> Result<(), Error> {
    sqlx::query("UPDATE runs SET advice_taken = true WHERE id = $1 AND advice = $2")
        .bind(run)
        .bind(way)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// The next message of a conversation asks for what the answer before it had proposed.
pub async fn taken_by(tx: &mut Tx, next: &Run) -> Result<(), Error> {
    let way = match (next.thinking(), next.research.as_deref()) {
        _ if next.self_check => "check",
        (Some(Thinking::Deep), _) => "think",
        (_, Some("person")) => "research",
        _ => return Ok(()),
    };
    let before: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM runs WHERE conversation_id = $1 AND id <> $2 AND parent_run_id IS NULL
          ORDER BY created_at DESC LIMIT 1",
    )
    .bind(next.conversation_id)
    .bind(next.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    match before {
        Some(before) => taken(tx, before, way).await,
        None => Ok(()),
    }
}

/// Whether a message says that it cannot wait.
fn pressing(text: &str) -> bool {
    let text = text.to_lowercase();
    PRESSING.iter().any(|word| {
        if word.chars().all(joined) {
            return text.contains(word);
        }
        text.split(|c: char| !c.is_alphanumeric() && !is_mark(c))
            .any(|w| w == *word)
    })
}

/// Written without spaces between words, or with endings that stay on them.
fn joined(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}')
}

/// The vowel signs of Hindi belong to their word.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{900}'..='\u{97f}')
}

/// The person's words say that `run` cannot wait, and others of theirs work: it could go first (ADR-0172). Only
/// proposed, as a text they pasted may say it too.
pub async fn could_go_first(tx: &mut Tx, features: &On, run: &Run, text: &str) -> Result<bool, Error> {
    if run.urgent || !ordinary(run) || !pressing(text) || urgent::rule(tx).await? == Rule::Off {
        return Ok(false);
    }
    let others: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM runs WHERE user_id = app_user() AND id <> $1 AND parent_run_id IS NULL
                          AND status IN ('queued', 'running') AND NOT urgent)",
    )
    .bind(run.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if !others || !wanted(tx, features).await? {
        return Ok(false);
    }
    keep(tx, run.id, "urgent").await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ways_that_are_open_are_told() {
        assert_eq!(Ways::default().guide(), None);
        let think = Ways {
            think: true,
            ..Ways::default()
        }
        .guide()
        .unwrap_or_default();
        assert!(think.contains("think (") && !think.contains("compare (") && !think.contains("research ("));
    }

    #[test]
    fn what_comes_by_itself_is_told_alone_or_with_the_others() {
        let automate = Ways {
            automate: true,
            ..Ways::default()
        };
        let alone = automate.guide().unwrap_or_default();
        assert!(
            alone.contains("way is automate") && !alone.contains("clearly"),
            "{alone}"
        );
        let both = Ways {
            think: true,
            ..automate
        }
        .guide()
        .unwrap_or_default();
        assert!(
            both.contains("think (") && both.contains("way is automate"),
            "{both}"
        );
        let answer =
            "Sunny.\n\n```view:advice\n{\"way\": \"automate\", \"why\": \"Each morning at 7.\"}\n```";
        assert_eq!(automate.only(answer), answer);
        assert_eq!(Ways::default().only(answer), "Sunny.");
    }

    #[test]
    fn two_messages_are_alike_by_what_they_say() {
        let words = |text: &str| -> BTreeSet<String> {
            spaced(&text.to_lowercase())
                .split_whitespace()
                .map(str::to_owned)
                .collect()
        };
        assert!(alike(&words("weather Paris"), &words("Weather in Paris, 12/01")));
        assert!(!alike(&words("weather Paris"), &words("news Paris")));
        assert!(
            !alike(&words("continue"), &words("Continue!")),
            "one word says too little"
        );
        // cspell:disable
        assert!(alike(&words("東京の天気は?"), &words("東京の天気は")));
        assert!(!alike(&words("東京の天気は?"), &words("明日の予定は?")));
        // cspell:enable
        assert!(within(
            &words("weather Paris"),
            &words("Each morning, tell me the weather in Paris and Lyon")
        ));
        assert!(!within(
            &words("weather Paris"),
            &words("Each morning, sum up my email")
        ));
    }

    #[test]
    fn what_an_answer_proposes_is_read_when_it_is_whole() {
        let answer = "It is 42.\n\n```view:advice\n{\"way\": \"think\", \"why\": \"To check it.\"}\n```";
        assert_eq!(bragnan_views::advised(answer), Some("think"));
        assert_eq!(bragnan_views::advised("It is 42."), None);
        assert_eq!(
            bragnan_views::advised("```view:advice\n{\"way\": \"urgent\", \"why\": \"No.\"}\n```"),
            None
        );
        assert_eq!(bragnan_views::advised("```view:advice\n{\"way\": \"thi"), None);
    }

    #[test]
    fn a_word_that_says_it_cannot_wait_is_found_whole() {
        // cspell:disable
        for text in [
            "C'est URGENT !",
            "Bitte dringend antworten",
            "这个很紧急",
            "срочно, пожалуйста",
            "यह तुरंत चाहिए",
        ] {
            assert!(pressing(text), "{text}");
        }
        // cspell:enable
        for text in ["The insurgents of 1871", "Detergent", "What is the time?", ""] {
            assert!(!pressing(text), "{text}");
        }
    }
}
