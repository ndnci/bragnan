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
    "focus",
];

/// The one of the instance (`home_layout`), whatever it becomes.
pub const INSTANCE: &str = "instance";

/// The arrangements there are.
pub const LAYOUTS: &[&str] = CHOICES.split_at(1).1;

/// What a person chooses for their phone: as on a wide screen ([`SAME`]), or one of those that differ there.
pub const PHONES: &[&str] = &[SAME, "presence", "presence-thread", "classic", "focus"];

/// The arrangement of the wide screen, in the room a phone has.
pub const SAME: &str = "same";

/// Whether the sphere is there: as the arrangement has it, or always, or never.
pub const SPHERE: &[&str] = &["layout", "on", "off"];

/// What an instance starts with, until its administrators choose another.
pub const FIRST: &str = LAYOUTS[0];

/// Those there were, with the closest one: what somebody wrote in the environment of an instance goes on working.
const FORMER: &[(&str, &str)] = &[("workbench-flow", "workbench")];

/// The arrangement `text` names.
pub fn find(text: &str) -> Option<&'static str> {
    let text = text.trim();
    let text = FORMER.iter().find(|(id, _)| *id == text).map_or(text, |f| f.1);
    LAYOUTS.iter().copied().find(|id| *id == text)
}

/// Each arrangement in words and drawn in characters: `contracts/layouts.txt`, which `scripts/layout-art.mjs`
/// writes from the English texts of the web app and the zones it draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawn {
    pub phone: bool,
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub lines: Vec<&'static str>,
}

/// `# wide classic`, its name, its sentence, then the drawing.
pub fn drawn() -> Vec<Drawn> {
    include_str!("../../../contracts/layouts.txt")
        .split("# ")
        .filter_map(|one| {
            let mut lines = one.lines();
            let (screen, id) = lines.next()?.split_once(' ')?;
            Some(Drawn {
                phone: screen == "phone",
                id,
                name: lines.next()?,
                about: lines.next()?,
                lines: lines.collect(),
            })
        })
        .collect()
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
        let phones: Vec<&str> = contract["phones"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["id"].as_str().unwrap())
            .collect();
        assert_eq!(phones, PHONES[1..]);
        assert!(phones.iter().all(|id| LAYOUTS.contains(id)));
        assert_eq!((CHOICES[0], PHONES[0]), (INSTANCE, SAME));
        assert_eq!(find(" presence "), Some("presence"));
        assert_eq!(find("workbench-flow"), Some("workbench"), "one there was");
        assert!(
            FORMER
                .iter()
                .all(|(id, now)| !LAYOUTS.contains(id) && LAYOUTS.contains(now))
        );
        let drawn = |phone| -> Vec<&str> {
            let all = drawn().into_iter().filter(|d| d.phone == phone);
            all.map(|d| d.id).collect()
        };
        assert_eq!((drawn(false), drawn(true)), (LAYOUTS.to_vec(), phones));
        assert_eq!(find(INSTANCE), None, "an instance has an arrangement of its own");
    }
}
