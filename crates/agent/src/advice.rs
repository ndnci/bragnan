//! What the person could have chosen, proposed where it helps (ADR-0230): thinking longer, asking other models, a deep
//! research, or letting a request that cannot wait go first. People do not know every choice of the composer, nor when
//! each is worth it.
//!
//! The assistant writes the first three with its answer, as a view: no model is asked anything more. The last one is
//! read in the words of the person, without a model. None of them does anything by itself: the person presses.

use bragnan_core::error::Error;
use bragnan_core::features::On;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_providers::thinking::Thinking;
use uuid::Uuid;

use crate::private::Private;
use crate::runs::Run;
use crate::urgent::{self, Rule};

pub const FEATURE: &str = "advice";

/// In a row that nobody took, before it stops.
const IGNORED: i64 = 5;
/// How long it stops, in days. The next one that nobody takes stops it again.
const QUIET_DAYS: i32 = 30;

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
}

impl Ways {
    fn open(self, way: &str) -> bool {
        match way {
            "think" => self.think,
            "compare" => self.compare,
            "research" => self.research,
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
        ]
        .into_iter()
        .filter_map(|(open, what)| open.then_some(what))
        .collect();
        (!open.is_empty()).then(|| {
            format!(
                "\nThe person may not know what else Bragnan can do with this request. When one of these would clearly \
                 give them a better answer, end yours with one view:advice, and do not speak of it in the text: {}. Most \
                 answers need none: never after small talk, a simple question, or something you did for them.",
                open.join("; ")
            )
        })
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
        think: can.think && run.thinking() != Some(Thinking::Deep),
        compare: can.compare,
        research: can.research && run.research.is_none(),
    })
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
        // These are written without spaces between words.
        if word
            .chars()
            .all(|c| matches!(c, '\u{3000}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}'))
        {
            return text.contains(word);
        }
        text.split(|c: char| !c.is_alphanumeric() && !is_mark(c))
            .any(|w| w == *word)
    })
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
