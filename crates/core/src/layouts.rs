//! How the home screen of the web app can be arranged (ADR-0156): `contracts/layouts.json`, which the web app
//! reads too.

/// What a person chooses among: the arrangement of the instance, which they have until they choose, or one
/// of [`LAYOUTS`].
pub const CHOICES: &[&str] = &[
    INSTANCE,
    "presence",
    "presence-thread",
    "presence-wide",
    "classic",
    "workbench",
    "workbench-flow",
    "focus",
];

/// The one of the instance (`home_layout`), whatever it becomes.
pub const INSTANCE: &str = "instance";

/// The arrangements there are.
pub const LAYOUTS: &[&str] = CHOICES.split_at(1).1;

/// Whether the sphere is there: as the arrangement has it, or always, or never.
pub const SPHERE: &[&str] = &["layout", "on", "off"];

/// What an instance starts with, until its administrators choose another.
pub const FIRST: &str = LAYOUTS[0];

/// The arrangement `text` names.
pub fn find(text: &str) -> Option<&'static str> {
    LAYOUTS.iter().copied().find(|id| *id == text.trim())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_list_is_the_one_of_the_contract() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/layouts.json")).unwrap();
        let ids: Vec<&str> = contract["layouts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, LAYOUTS);
        assert_eq!(CHOICES[0], INSTANCE);
        assert_eq!(find(" presence "), Some("presence"));
        assert_eq!(find(INSTANCE), None, "an instance has an arrangement of its own");
    }
}
