//! How the home screen of the web app can be arranged (ADR-0156): `contracts/layouts.json`, which the web app
//! reads too.

/// What a person chooses among, what they have until they do first.
pub const LAYOUTS: &[&str] = &["presence", "presence-thread"];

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
    }
}
