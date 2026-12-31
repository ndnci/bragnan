//! The photos that come with Bragnan, to put behind a page (ADR-0266): `contracts/backgrounds.json`, which the web app and the phone
//! app read too. The web app serves them.

/// Their names. One is never taken away: pages keep it.
pub const READY: &[&str] = &[
    "lisbon",
    "sea",
    "mountains",
    "forest",
    "ferns",
    "tulips",
    "desert",
    "balloon",
    "stars",
    "aurora",
    "city",
    "lights",
    "facade",
    "wood",
    "coffee",
];

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_list_is_the_one_of_the_contract() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/backgrounds.json")).unwrap();
        let ids: Vec<&str> = contract["pictures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, READY);
    }
}
