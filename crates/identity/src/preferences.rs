//! How a person likes the app to show things: small choices made on the screen itself, kept with
//! the account so that every device shows them alike (ADR-0092).

use serde::{Deserialize, Serialize};

/// What was chosen; a choice never made has its default, one from a later version is ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// The steps of a finished request are shown at the top of its answer.
    pub steps_open: bool,
}

/// The choices to change; the others stay.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferencesUpdate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps_open: Option<bool>,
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
        assert!(later.steps_open);
        let nothing = serde_json::to_string(&PreferencesUpdate::default()).unwrap();
        assert_eq!(nothing, "{}", "a choice left out is not written");
    }
}
