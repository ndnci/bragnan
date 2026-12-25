//! The phrase that wakes Bragnan (ADR-0146). A device listens for it by itself: the server only keeps the
//! phrase and its sounds, for the other devices of the same person. It never receives what was said.

use bragnan_core::error::Error;
use bragnan_db::{Scope, Tx, db_err};
use serde::{Deserialize, Serialize};

/// The model that turns speech into sounds on the devices (`packages/wake/engine.json`).
pub const MODEL: &str = "zh-en-3m-2025-12-20";
const MAX_LINES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    /// Nothing else wakes it; it may have to be said twice.
    Low,
    #[default]
    Normal,
    /// Heard from further away; something else may wake it.
    High,
}

impl Sensitivity {
    fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "low" => Self::Low,
            "high" => Self::High,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = WakePhrase)]
pub struct Phrase {
    pub phrase: String,
    /// One line per way of saying it: the sounds the engine heard, separated by spaces.
    pub sounds: Vec<String>,
    /// The model that heard them.
    pub model: String,
    pub sensitivity: Sensitivity,
}

/// The caller's phrase. One learned with another model is not given: its sounds mean nothing to this one.
pub async fn get(tx: &mut Tx) -> Result<Option<Phrase>, Error> {
    let row: Option<(String, Vec<String>, String, String)> = sqlx::query_as(
        "SELECT phrase, sounds, model, sensitivity FROM wake_phrases WHERE user_id = app_user() AND model = $1",
    )
    .bind(MODEL)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.map(|(phrase, sounds, model, sensitivity)| Phrase {
        phrase,
        sounds,
        model,
        sensitivity: Sensitivity::parse(&sensitivity),
    }))
}

/// A line of sounds: `:`, `#`, `@` and `/` are orders to the engine.
fn is_line(line: &str) -> bool {
    let sounds: Vec<&str> = line.split(' ').collect();
    (4..=24).contains(&sounds.len())
        && sounds.iter().all(|s| {
            (1..=8).contains(&s.chars().count())
                && !s
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control() || ":#@/".contains(c))
        })
}

fn checked(p: Phrase) -> Result<Phrase, Error> {
    let phrase = p.phrase.trim().to_owned();
    if phrase.chars().filter(|c| c.is_alphanumeric()).count() < 4 {
        return Err(Error::field("phrase", "too_short"));
    }
    if phrase.chars().count() > 40 {
        return Err(Error::field("phrase", "too_long"));
    }
    if phrase.chars().any(char::is_control) {
        return Err(Error::field("phrase", "invalid"));
    }
    if p.model != MODEL {
        return Err(Error::field("model", "invalid"));
    }
    if p.sounds.is_empty() || p.sounds.len() > MAX_LINES || !p.sounds.iter().all(|l| is_line(l)) {
        return Err(Error::field("sounds", "invalid"));
    }
    Ok(Phrase { phrase, ..p })
}

pub async fn set(tx: &mut Tx, scope: Scope, p: Phrase) -> Result<Phrase, Error> {
    let p = checked(p)?;
    sqlx::query(
        "INSERT INTO wake_phrases (user_id, tenant_id, phrase, sounds, model, sensitivity)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (user_id) DO UPDATE SET phrase = EXCLUDED.phrase, sounds = EXCLUDED.sounds,
             model = EXCLUDED.model, sensitivity = EXCLUDED.sensitivity, updated_at = now()",
    )
    .bind(scope.user_id)
    .bind(scope.tenant_id)
    .bind(&p.phrase)
    .bind(&p.sounds)
    .bind(&p.model)
    .bind(p.sensitivity.as_str())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(p)
}

/// Forgets the phrase: no device of this person listens any more.
pub async fn forget(tx: &mut Tx) -> Result<(), Error> {
    sqlx::query("DELETE FROM wake_phrases WHERE user_id = app_user()")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase(phrase: &str, sounds: &[&str]) -> Phrase {
        Phrase {
            phrase: phrase.into(),
            sounds: sounds.iter().map(|s| (*s).to_owned()).collect(),
            model: MODEL.into(),
            sensitivity: Sensitivity::Normal,
        }
    }

    #[test]
    fn a_phrase_is_long_enough_and_its_sounds_give_no_order_to_the_engine() {
        let heard = "OW1 K EY1 B R AE1 G N AH0 N";
        assert_eq!(
            checked(phrase("  Ok Bragnan ", &[heard]))
                .expect("a phrase that can be kept")
                .phrase,
            "Ok Bragnan"
        );
        assert!(checked(phrase("Hé !", &[heard])).is_err());
        assert!(checked(phrase(&"a".repeat(41), &[heard])).is_err());
        for sounds in [
            "",
            "OW1 K EY1",
            "OW1 K EY1 :9",
            "OW1 K EY1 B #0",
            "OW1 K EY1 B @X",
            "OW1  K EY1 B",
            "OW1 K EY1\nB R",
        ] {
            assert!(checked(phrase("Ok Bragnan", &[sounds])).is_err(), "{sounds:?}");
        }
        assert!(checked(phrase("Ok Bragnan", &[])).is_err());
        assert!(checked(phrase("Ok Bragnan", &[heard; 9])).is_err());
        let other = Phrase {
            model: "another".into(),
            ..phrase("Ok Bragnan", &[heard])
        };
        assert!(checked(other).is_err());
    }

    #[test]
    fn the_devices_have_the_same_model() {
        let engine: serde_json::Value =
            serde_json::from_str(include_str!("../../../packages/wake/engine.json"))
                .expect("the engine of the devices");
        assert_eq!(engine["model"]["id"], MODEL);
    }
}
