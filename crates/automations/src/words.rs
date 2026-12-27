// cspell:ignore unspaced
//! Rules on words (ADR-0194): "when I speak of the visa, remind me of the photos". What a person writes to their
//! assistant is compared with the words of their rules, without any model; one that is found starts the automation.
//!
//! Only their own words count: not what an automation, a goal or a helper asks, nor what the assistant answers. What was
//! written is not kept with the run, only the word that was found.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{schedule, to_jiff};

/// The person writes one of the words of the rule. Its filter: `{words, once_a_day}`.
pub const EVENT: &str = "words.said";
/// Words or short phrases of one rule.
pub const MAX_WORDS: usize = 20;
/// Characters of each of them.
pub const MAX_CHARS: usize = 60;
const MIN_CHARS: usize = 2;

/// The words of a rule as they are kept, or the field that is wrong.
pub(crate) fn rule(filter: &Value) -> Result<Value, (&'static str, &'static str)> {
    let mut words: Vec<String> = Vec::new();
    for w in filter["words"].as_array().ok_or(("words", "required"))? {
        let w = w.as_str().ok_or(("words", "invalid"))?;
        let w = w.split_whitespace().collect::<Vec<_>>().join(" ");
        if w.is_empty() || words.iter().any(|k| k.to_lowercase() == w.to_lowercase()) {
            continue;
        }
        let n = w.chars().count();
        // One sign is a word in Chinese or Japanese, and is in every sentence elsewhere.
        if n < MIN_CHARS && !w.chars().all(unspaced) {
            return Err(("words", "too_short"));
        }
        if n > MAX_CHARS {
            return Err(("words", "too_long"));
        }
        if !w.chars().any(char::is_alphanumeric) {
            return Err(("words", "invalid"));
        }
        words.push(w);
    }
    match words.len() {
        0 => Err(("words", "required")),
        n if n > MAX_WORDS => Err(("words", "too_many")),
        _ => Ok(json!({ "words": words, "once_a_day": filter["once_a_day"].as_bool().unwrap_or(true) })),
    }
}

/// A sign of a writing where a word touches what follows it: no space (Chinese, Japanese, Thai…), or a particle (Korean).
fn unspaced(c: char) -> bool {
    matches!(u32::from(c), 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1100..=0x11FF | 0x1780..=0x17FF | 0x3040..=0x30FF
        | 0x3400..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

/// Whether a text has this word or phrase, whole. Both without capitals nor accents.
fn has(text: &str, word: &str) -> bool {
    let inside = |c: Option<char>, edge: Option<char>| {
        c.is_some_and(|c| c.is_alphanumeric() && !unspaced(c)) && edge.is_some_and(|e| !unspaced(e))
    };
    !word.is_empty()
        && text.match_indices(word).any(|(at, _)| {
            !inside(text[..at].chars().next_back(), word.chars().next())
                && !inside(text[at + word.len()..].chars().next(), word.chars().next_back())
        })
}

#[derive(sqlx::FromRow)]
struct Rule {
    id: Uuid,
    timezone: String,
    once_a_day: bool,
    /// As written, and without capitals nor accents.
    words: Vec<String>,
    plain: Vec<String>,
}

/// The caller wrote `text`: how many automations it starts, at the next pass of the engine.
pub async fn said(tx: &mut Tx, run: Uuid, text: &str, now: OffsetDateTime) -> Result<u64, Error> {
    let rules: Vec<Rule> = sqlx::query_as(
        "SELECT a.id, a.timezone, coalesce((a.event_filter->>'once_a_day')::boolean, true) AS once_a_day,
                array_agg(w.word ORDER BY w.n) AS words, array_agg(contacts_plain(w.word) ORDER BY w.n) AS plain
         FROM automations a, jsonb_array_elements_text(a.event_filter->'words') WITH ORDINALITY AS w(word, n)
         WHERE a.user_id = app_user() AND a.status = 'active' AND a.trigger = 'event' AND a.event_kind = $1
           AND NOT (SELECT private_mode FROM users WHERE id = app_user())
         GROUP BY a.id",
    )
    .bind(EVENT)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    if rules.is_empty() {
        return Ok(0);
    }
    let text: String = sqlx::query_scalar("SELECT contacts_plain($1)")
        .bind(text.split_whitespace().collect::<Vec<_>>().join(" "))
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let mut started = 0;
    for r in rules {
        let Some(at) = r.plain.iter().position(|w| has(&text, w)) else {
            continue;
        };
        let key = if r.once_a_day {
            let zone = schedule::zone(&r.timezone).unwrap_or(jiff::tz::TimeZone::UTC);
            format!("words:{}", to_jiff(now).to_zoned_datetime(zone).date())
        } else {
            format!("words:{run}")
        };
        let row = sqlx::query(
            "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, next_attempt_at,
                dedup_key, input)
             VALUES ($1, app_tenant(), $2, app_user(), 'event', $3, $3, $4, $5)
             ON CONFLICT (automation_id, dedup_key) DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(r.id)
        .bind(now)
        .bind(key)
        .bind(json!({ "event": EVENT, "word": r.words.get(at) }))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        started += row.rows_affected();
    }
    Ok(started)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn whole_words_and_phrases() {
        assert!(has("renew the visa today", "visa"));
        assert!(has("visa", "visa") && has("the visa.", "visa") && has("«visa»", "visa"));
        assert!(!has("visage", "visa") && !has("advisable", "visa"));
        assert!(has("a visage, then a visa", "visa"), "the second one counts");
        assert!(has("call the bank tomorrow", "the bank") && !has("call the banker", "the bank"));
        // Nothing separates the words there. cspell:ignore 护照
        assert!(has("我的护照在哪里", "护照"));
        assert!(!has("anything", ""));
    }

    #[test]
    fn a_rule_is_kept_clean() {
        let kept = rule(&json!({ "words": ["  the   bank ", "The Bank", "visa"], "other": 1 })).unwrap();
        assert_eq!(kept, json!({ "words": ["the bank", "visa"], "once_a_day": true }));
        let often = rule(&json!({ "words": ["visa"], "once_a_day": false })).unwrap();
        assert_eq!(often["once_a_day"], false);
        let wrong = |v: Value| rule(&v).unwrap_err().1;
        assert_eq!(wrong(json!({})), "required");
        assert_eq!(wrong(json!({ "words": [" "] })), "required");
        assert_eq!(wrong(json!({ "words": ["a"] })), "too_short");
        assert_eq!(wrong(json!({ "words": ["??"] })), "invalid");
        assert_eq!(wrong(json!({ "words": ["x".repeat(61)] })), "too_long");
        let many: Vec<String> = (0..21).map(|n| format!("word{n}")).collect();
        assert_eq!(wrong(json!({ "words": many })), "too_many");
    }
}
