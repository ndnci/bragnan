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

/// What a person sets to make an arrangement of their own (ADR-0259), with the values of each: the first one is the
/// usual one.
pub const MADE: &[(&str, &[&str])] = &[
    ("flow", &["one", "thread"]),
    ("list", &["beside", "left", "right", "button"]),
    ("sphere", &["above", "side", "small", "none"]),
    ("answer", &["here", "side"]),
    ("greeting", &["shown", "hidden"]),
    ("box", &["bottom", "middle"]),
    ("fit", &["scrolls", "whole"]),
    ("steps", &["folded", "open"]),
    ("width", &["usual", "narrow", "wide", "full"]),
    ("text", &["usual", "small", "large"]),
    ("density", &["usual", "compact", "airy"]),
    ("sky", &["live", "calm"]),
    ("swipe", &["no", "yes"]),
    (
        "colour",
        &[
            "mine", "violet", "blue", "sky", "teal", "green", "amber", "orange", "red", "pink", "grey",
        ],
    ),
];

/// What the choice of one of them begins with: `own:<its id>`.
const OWN: &str = "own:";
/// What the arrangement of an instance begins with when its administrators made it.
const OF_ADMINISTRATORS: &str = "made:";

/// An arrangement made by somebody, always written the same way: two that look the same are the same text.
/// `flow=thread,list=left`: what is left out has its usual value.
pub fn made(text: &str) -> Option<String> {
    let mut given = std::collections::BTreeMap::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (id, value) = part.split_once('=')?;
        let (id, values) = MADE.iter().find(|(known, _)| *known == id.trim())?;
        let value = values.iter().find(|v| **v == value.trim())?;
        if given.insert(*id, *value).is_some() {
            return None;
        }
    }
    // One thing at a time beside the conversation.
    if given.get("sphere") == Some(&"side") && given.get("answer") == Some(&"side") {
        return None;
    }
    // What would change nothing has its usual value: an answer beside is beside a thread, and a thread shows whole
    // answers (`packages/client/src/layouts.ts` does the same).
    if given.get("answer") == Some(&"side") {
        given.insert("flow", "thread");
    } else if given.get("flow") == Some(&"thread") {
        given.remove("fit");
    }
    let all: Vec<String> = MADE
        .iter()
        .map(|(id, values)| format!("{id}={}", given.get(id).unwrap_or(&values[0])))
        .collect();
    Some(all.join(","))
}

/// The id in a choice that names an arrangement of the person's own.
pub fn own(choice: &str) -> Option<&str> {
    choice.strip_prefix(OWN)
}

/// The arrangement of an instance, one of [`LAYOUTS`] or one its administrators made, as it is kept.
pub fn of_instance(text: &str) -> Option<String> {
    match text.trim().strip_prefix(OF_ADMINISTRATORS) {
        Some(settings) => made(settings).map(|m| format!("{OF_ADMINISTRATORS}{m}")),
        None => find(text).map(str::to_owned),
    }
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
    fn one_made_by_a_person_is_always_written_the_same_way() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/layouts.json")).unwrap();
        let there: Vec<(&str, Vec<&str>)> = contract["made"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let values = m["values"].as_array().unwrap().iter();
                (
                    m["id"].as_str().unwrap(),
                    values.map(|v| v.as_str().unwrap()).collect(),
                )
            })
            .collect();
        let here: Vec<(&str, Vec<&str>)> = MADE.iter().map(|(id, v)| (*id, v.to_vec())).collect();
        assert_eq!(there, here);
        let colours = &MADE.iter().find(|(id, _)| *id == "colour").unwrap().1;
        assert_eq!(colours[1..], *crate::accents::ACCENTS);

        let usual = made("").unwrap();
        assert!(usual.starts_with("flow=one,list=beside,"), "{usual}");
        assert_eq!(made(&usual).as_ref(), Some(&usual));
        assert_eq!(made("list=left, flow=thread"), made("flow=thread,list=left"));
        assert_eq!(
            made("flow=thread,fit=whole"),
            made("flow=thread"),
            "it changes nothing"
        );
        assert_eq!(made("answer=side"), made("answer=side,flow=thread"));
        for wrong in [
            "flow",
            "flow=two",
            "colours=red",
            "flow=one,flow=thread",
            "sphere=side,answer=side",
        ] {
            assert_eq!(made(wrong), None, "{wrong}");
        }
        assert_eq!(of_instance("classic").as_deref(), Some("classic"));
        assert_eq!(of_instance("made:").unwrap(), format!("made:{usual}"));
        assert_eq!((of_instance("made:flow=two"), of_instance("own:1")), (None, None));
        assert_eq!((own("own:1"), own("classic")), (Some("1"), None));
    }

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
