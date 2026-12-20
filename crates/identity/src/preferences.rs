//! How a person likes the app to show things: small choices made on the screen itself, kept with
//! the account so that every device shows them alike (ADR-0092).

use bragnan_core::error::Error;
use serde::{Deserialize, Serialize};

/// What was chosen; a choice never made has its default, one from a later version is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// The steps of a finished request are shown at the top of its answer.
    pub steps_open: bool,
    /// The cards of the requests are unfolded beside the sphere (ADR-0094).
    pub cards_open: bool,
    /// How long the card of a request that ended stays once its answer was read: one of
    /// [`CARD_HOURS`].
    pub cards_hours: i32,
}

/// An hour, six, a day, three days, a week.
pub const CARD_HOURS: [i32; 5] = [1, 6, 24, 72, 168];

impl Default for Preferences {
    fn default() -> Self {
        Self {
            steps_open: false,
            cards_open: true,
            cards_hours: 24,
        }
    }
}

/// The choices to change; the others stay.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferencesUpdate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps_open: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards_open: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards_hours: Option<i32>,
}

impl PreferencesUpdate {
    pub fn check(&self) -> Result<(), Error> {
        match self.cards_hours {
            Some(hours) if !CARD_HOURS.contains(&hours) => Err(Error::field("cards_hours", "invalid")),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn missing_and_unknown_choices_do_not_matter() {
        assert_eq!(
            serde_json::from_str::<Preferences>("{}").unwrap(),
            Preferences::default()
        );
        let later: Preferences = serde_json::from_str(r#"{"steps_open":true,"later":1}"#).unwrap();
        assert!(later.steps_open && later.cards_open);
        let nothing = serde_json::to_string(&PreferencesUpdate::default()).unwrap();
        assert_eq!(nothing, "{}", "a choice left out is not written");
    }
}
