//! What can be turned on or off on an instance (ADR-0157): `contracts/features.json`, which the web app and the
//! installer read too.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use serde::Deserialize;

/// What the name of the setting of a feature that has a switch of its own starts with.
pub const SETTING: &str = "feature_";
/// The variable that sets it, before its name in capitals.
pub const VARIABLE: &str = "BRAGNAN_FEATURE_";

/// What turns a feature on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    /// Its own setting, `feature_<id>`.
    Own,
    /// Another setting of the instance, of the same name, that is `on` or `off`.
    Setting,
    /// A switch of the code sandbox (ADR-0045).
    Sandbox,
    /// Nothing here: it is set up on its own screen.
    Elsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Feature {
    pub id: String,
    /// In English, for the terminal and the installer; the web app has it in every language.
    pub name: String,
    /// One short sentence, in English too.
    pub about: String,
    /// The part of the list it is in.
    pub group: String,
    pub switch: Switch,
    /// On until somebody chooses; for a switch of its own.
    #[serde(default)]
    pub default: bool,
    /// It opens a way in, or lets something out: never turned on from a conversation.
    #[serde(default)]
    pub sensitive: bool,
    /// Those who made it could not try it for real.
    #[serde(default)]
    pub experimental: bool,
    /// The section of Administration that has its details.
    pub section: String,
    /// The tools the assistant has only while it is on.
    #[serde(default)]
    pub tools: Vec<String>,
    /// The addresses of the API, without `/api/v1`, where nothing is added or changed while it is off (ADR-0238).
    /// Reading and removing always work: what is left can be looked at, and taken away.
    #[serde(default)]
    pub paths: Vec<String>,
    /// It has screens in the menus of each person, who may hide them.
    #[serde(default)]
    pub menus: bool,
    /// Those screens are out of the menus of each person until they show them (ADR-0309).
    #[serde(default)]
    pub hidden: bool,
}

impl Feature {
    /// The setting that turns it on, for those that have one.
    pub fn setting(&self) -> Option<String> {
        match self.switch {
            Switch::Own => Some(format!("{SETTING}{}", self.id)),
            Switch::Setting => Some(self.id.clone()),
            Switch::Sandbox | Switch::Elsewhere => None,
        }
    }
}

#[derive(Deserialize)]
struct Contract {
    features: Vec<Feature>,
}

static FEATURES: LazyLock<Vec<Feature>> = LazyLock::new(|| {
    serde_json::from_str::<Contract>(include_str!("../../../contracts/features.json"))
        .map(|c| c.features)
        .unwrap_or_default()
});

pub fn all() -> &'static [Feature] {
    &FEATURES
}

pub fn get(id: &str) -> Option<&'static Feature> {
    FEATURES.iter().find(|f| f.id == id)
}

/// The features a person hides: those they chose, and those that are hidden until somebody shows them, but the ones they did.
pub fn hidden(chosen: Vec<String>, shown: &[String]) -> Vec<String> {
    let mut all = chosen;
    for f in FEATURES.iter().filter(|f| f.hidden) {
        if !all.contains(&f.id) && !shown.contains(&f.id) {
            all.push(f.id.clone());
        }
    }
    all
}

/// Of those that are hidden until somebody shows them, the ones that are not in `hidden`.
pub fn shown(hidden: &[String]) -> Vec<String> {
    let all = FEATURES.iter().filter(|f| f.hidden);
    all.filter(|f| !hidden.contains(&f.id))
        .map(|f| f.id.clone())
        .collect()
}

/// Those that have a switch of their own.
pub fn own() -> impl Iterator<Item = &'static Feature> {
    FEATURES.iter().filter(|f| f.switch == Switch::Own)
}

/// Which features with a switch of their own are on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct On(BTreeSet<&'static str>);

impl Default for On {
    fn default() -> Self {
        Self(own().filter(|f| f.default).map(|f| f.id.as_str()).collect())
    }
}

impl On {
    /// From what `get` gives for each variable. The error is the one that is neither `on` nor `off`.
    pub fn read(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut on = BTreeSet::new();
        for f in own() {
            let variable = format!("{VARIABLE}{}", f.id.to_ascii_uppercase());
            let is = match get(&variable).as_deref().map(str::trim) {
                None | Some("") => f.default,
                Some("on") => true,
                Some("off") => false,
                Some(_) => return Err(variable),
            };
            if is {
                on.insert(f.id.as_str());
            }
        }
        Ok(Self(on))
    }

    pub fn has(&self, id: &str) -> bool {
        self.0.contains(id)
    }

    /// Turns `id` on, whatever was chosen: the instance is set up with it.
    pub fn add(&mut self, id: &str) {
        if let Some(f) = own().find(|f| f.id == id) {
            self.0.insert(f.id.as_str());
        }
    }

    /// The feature that is off and that adding or changing something at `path` needs.
    pub fn closed(&self, path: &str) -> Option<&'static Feature> {
        let under = |line: &String| {
            path.strip_prefix(line.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        own().find(|f| !self.has(&f.id) && f.paths.iter().any(under))
    }

    /// Those that are on.
    pub fn ids(&self) -> impl Iterator<Item = &'static str> {
        self.0.iter().copied()
    }

    /// The tools of those that are off.
    pub fn off_tools(&self) -> Vec<&'static str> {
        own()
            .filter(|f| !self.has(&f.id))
            .flat_map(|f| f.tools.iter().map(String::as_str))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_contract_is_read_and_holds_together() {
        assert!(!all().is_empty(), "contracts/features.json is not read");
        let mut ids = HashSet::new();
        for f in all() {
            assert!(ids.insert(&f.id), "{} twice", f.id);
            assert!(
                f.switch == Switch::Own || !f.default,
                "{}: its own switch says what it starts with",
                f.id
            );
            assert!(
                !(f.default && (f.sensitive || f.experimental)),
                "{}: what is sensitive or was not tried for real starts off",
                f.id
            );
        }
    }

    #[test]
    fn what_is_off_closes_its_addresses_and_no_other() {
        let mut on = On::default();
        assert!(on.has("computers") && !on.has("github"));
        assert_eq!(
            on.closed("/github/connect").map(|f| f.id.as_str()),
            Some("github")
        );
        assert!(on.closed("/github-pages").is_none() && on.closed("/computers/{id}").is_none());
        on.add("github");
        on.add("no such thing");
        assert!(on.closed("/github").is_none());
        for path in own().flat_map(|f| &f.paths) {
            assert!(path.starts_with('/') && !path.ends_with('/'), "{path}");
        }
    }

    #[test]
    fn a_variable_turns_one_on_and_nothing_else_is_accepted() {
        let with = |value: &str| {
            let value = value.to_owned();
            On::read(move |v| (v == "BRAGNAN_FEATURE_OPENAI_API").then(|| value.clone()))
        };
        assert!(!On::default().has("openai_api"));
        assert!(with("on").unwrap().has("openai_api"));
        assert_eq!(with("off").unwrap(), On::default());
        assert_eq!(with("").unwrap(), On::default());
        assert_eq!(with("yes").unwrap_err(), "BRAGNAN_FEATURE_OPENAI_API");
    }
}
