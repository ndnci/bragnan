//! The colours of the interface (ADR-0258): `contracts/accents.json`, which the web app and the phone app read too.

/// What a person chooses among: the colour of the instance, which they have until they choose, or one of [`ACCENTS`].
pub const CHOICES: &[&str] = &[
    INSTANCE, "violet", "blue", "sky", "teal", "green", "amber", "orange", "red", "pink", "grey",
];

/// The one of the instance (`accent`), whatever it becomes.
pub const INSTANCE: &str = "instance";

/// The colours there are.
pub const ACCENTS: &[&str] = CHOICES.split_at(1).1;

/// What an instance starts with, until its administrators choose another.
pub const FIRST: &str = ACCENTS[0];

/// The colour `text` names.
pub fn find(text: &str) -> Option<&'static str> {
    ACCENTS.iter().copied().find(|id| *id == text.trim())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_list_is_the_one_of_the_contract() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/accents.json")).unwrap();
        let ids: Vec<&str> = contract["accents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ACCENTS);
        assert_eq!(
            (find(" teal "), find(INSTANCE), find("mauve")),
            (Some("teal"), None, None)
        );
    }
}
