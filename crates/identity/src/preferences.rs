// cspell:ignore Lilas
//! How a person likes the app to show things: small choices made on the screen itself, kept with
//! the account so that every device shows them alike (ADR-0092).

use bragnan_core::{accents, error::Error, features, layouts, personal, redact};
use serde::{Deserialize, Serialize};

use crate::validate;

/// What was chosen; a choice never made has its default, one from a later version is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// The steps of a finished request are shown at the top of its answer.
    pub steps_open: bool,
    /// The cards of the requests are unfolded beside the sphere (ADR-0094).
    pub cards_open: bool,
    /// How long the card of a request that ended stays once its answer was read: one of
    /// [`CARD_HOURS`], 0 until it is put away.
    pub cards_hours: i32,
    /// Private conversations have a card too, until they are deleted (ADR-0118).
    pub cards_private: bool,
    /// The sphere projects what the assistant is doing, above it (ADR-0126).
    pub hologram: bool,
    /// A right-click opens the menu of Bragnan in a browser, not that of the browser (ADR-0275).
    pub right_click: bool,
    /// How the home screen of the web app is arranged: one of [`layouts::CHOICES`] (ADR-0156).
    pub layout: String,
    /// The same on a phone: one of [`layouts::PHONES`].
    pub layout_phone: String,
    /// The page that opens when they come to Bragnan (ADR-0260), by its id; empty for the home screen.
    pub first_page: String,
    /// The colour of the interface: one of [`accents::CHOICES`] (ADR-0258).
    pub accent: String,
    /// Whether the sphere is on that home screen: one of [`layouts::SPHERE`].
    pub sphere: String,
    /// What the assistant does with what it learns from this person's requests: one of [`LEARNING`].
    pub learning: String,
    /// Whether this person's requests are filed under topics by themselves: one of [`TOPICS`].
    pub topics: String,
    /// Which of their requests give way to one they mark as urgent (ADR-0172): one of [`URGENT`].
    pub urgent: String,
    /// Their requests see each other, tell each other what they found, wait for one another and hand work over
    /// (ADR-0173).
    pub together: bool,
    /// The helpers of one request tell each other what they find (ADR-0188).
    pub helpers_talk: bool,
    /// What this person corrects by hand teaches their assistant (ADR-0134). Off, nothing is learned from it
    /// and nothing learned from it is used, whatever the ones below say.
    pub corrections: bool,
    /// The requests they file under a topic themselves.
    pub corrections_topics: bool,
    /// The files the assistant made that they put in another folder.
    pub corrections_files: bool,
    /// The tasks it created that they change.
    pub corrections_tasks: bool,
    /// What they approve each time: it is proposed to stop asking.
    pub corrections_approvals: bool,
    /// The messages they remove without opening them: it is proposed to stop sending them.
    pub corrections_notifications: bool,
    /// The email drafts they rewrite before sending them.
    pub corrections_drafts: bool,
    /// The tasks left to the assistant are begun by it, without waiting for this person (ADR-0163).
    pub tasks_alone: bool,
    /// The assistant looks after their automations: it proposes better ones and repairs programs (ADR-0194).
    pub automation_care: bool,
    /// Code their assistant writes to be kept is given with its tests (ADR-0294).
    pub tested_code: bool,
    /// What it makes and what is sent to it go to a folder each, when nothing else says where (ADR-0228).
    pub sort_files: bool,
    /// The limits that stop their requests again and again: better ones are proposed (ADR-0223).
    pub corrections_limits: bool,
    /// How many times one request goes on by itself at a limit of the instance: one of [`GO_ON_ALONE`], 0 never.
    pub go_on_alone: i32,
    /// What the assistant does when it tidies their memory: one of [`MEMORY_TIDY`] (ADR-0191).
    pub memory_tidy: String,
    /// How often it is tidied: one of [`MEMORY_TIDY_EVERY`] (ADR-0256).
    pub memory_tidy_every: String,
    /// What the assistant does with what it finds when it reads the day again at night: one of [`MEMORY_REREAD`].
    pub memory_reread: String,
    /// The most their memory spends by itself in a day, in hundredths: one of [`MEMORY_DAILY`], 0 as the instance.
    pub memory_daily: i32,
    /// Where a weighty action that nobody is asked about is looked at once more: one of [`SECOND_OPINION`].
    pub second_opinion: String,
    /// Bragnan proposes what they could have chosen: thinking longer, other models, letting a request go first (ADR-0230).
    pub advice: bool,
    /// What every new request is given unless they choose otherwise for it (ADR-0269): how much it thinks, one of
    /// [`USUAL_THINKING`].
    pub usual_thinking: String,
    /// It is a deep research.
    pub usual_research: bool,
    /// It checks its answer before it gives it.
    pub usual_check: bool,
    /// It gives a quick answer (ADR-0286).
    pub usual_fast: bool,
    /// What the assistant does in it is accepted beforehand (ADR-0283).
    pub usual_accept_all: bool,
    /// The most it may cost, in millionths of the currency of the instance; 0 for no limit of its own.
    pub usual_budget_micros: i64,
    /// How long it may work, in minutes; 0 for no limit of its own.
    pub usual_minutes: i32,
    /// Personal data is taken out of what is sent to every model that is not on their own network (ADR-0197).
    pub hide_personal: bool,
    /// What is hidden besides what is recognized by itself, whatever its capitals.
    pub hidden_words: Vec<String>,
    /// Online models may read what their phone says of their health (ADR-0217).
    pub health_online: bool,
    /// Their time zone was guessed when the account was made, from the server or from nothing: the first device they
    /// open the app on says the right one (ADR-0227). Written by the server alone.
    pub timezone_guessed: bool,
    /// The time zone of a device they prefer not to follow: they are not asked about it again.
    pub timezone_kept: String,
    /// The rows of the avatar's menu that also have a button in the bar at the top, between the search
    /// and the notifications: what [`header_item`] knows. The app shows them in the menu's order.
    pub header: Vec<String>,
    /// The features of the instance this person does not use: their screens are out of this person's menus, and of no
    /// one else's (ADR-0238). Ids of `contracts/features.json`.
    pub hidden_features: Vec<String>,
    /// Those that are hidden until somebody shows them (ADR-0309), and that this person shows. Written by the server alone:
    /// whoever reads the preferences finds the rest in `hidden_features`.
    pub shown_features: Vec<String>,
}

impl Preferences {
    /// As they were kept, with the features that are hidden until somebody shows them among the hidden ones.
    pub fn settled(mut self) -> Self {
        let hidden = std::mem::take(&mut self.hidden_features);
        self.hidden_features = features::hidden(hidden, &self.shown_features);
        self
    }
}

/// The rows of the avatar's menu, besides the workspaces: the places of `apps/web/src/lib/menu.ts` in
/// their order, the theme and signing out.
pub const HEADER_ITEMS: [&str; 17] = [
    "activity",
    "files",
    "memory",
    "vault",
    "tasks",
    "tables",
    "calendar",
    "automations",
    "home",
    "stats",
    "apps",
    "skills",
    "health",
    "account",
    "admin",
    "theme",
    "logout",
];

/// What names a workspace among the shortcuts: `workspace:<its id>`.
pub const HEADER_WORKSPACE: &str = "workspace:";

/// The most shortcuts one person keeps.
pub const HEADER_MAX: usize = 64;

/// Whether `item` is a row of the avatar's menu. A workspace that was left stays harmless: the app
/// shows the ones this person can open.
pub fn header_item(item: &str) -> bool {
    match item.strip_prefix(HEADER_WORKSPACE) {
        Some(id) => uuid::Uuid::try_parse(id).is_ok(),
        None => HEADER_ITEMS.contains(&item),
    }
}

/// As the instance does, or as this person prefers (ADR-0116).
pub const TOPICS: [&str; 4] = ["instance", "auto", "propose", "off"];

/// All of them, as few as it takes for the urgent one to start, or no request is urgent.
pub const URGENT: [&str; 3] = ["all", "needed", "off"];

/// As the instance does, or more carefully than it: proposed first, or not at all (ADR-0095).
pub const LEARNING: [&str; 3] = ["instance", "propose", "off"];

/// The person answers what is proposed, what says the same is put together at once, or nothing is looked at (ADR-0191).
pub const MEMORY_TIDY: [&str; 3] = ["propose", "apply", "off"];

/// Each night, or on one of them (ADR-0256).
pub const MEMORY_TIDY_EVERY: [&str; 3] = ["day", "week", "month"];

/// What is found in the conversations of the day is kept at once, waits for an answer, or nothing is read again (ADR-0256).
pub const MEMORY_REREAD: [&str; 3] = ["apply", "propose", "off"];

/// As the instance allows, or less: from 2 hundredths of its currency to 5 units, each day.
pub const MEMORY_DAILY: [i32; 8] = [0, 2, 5, 10, 20, 50, 100, 500];

/// Where the assistant acts without asking, everywhere, or nowhere (ADR-0195).
pub const SECOND_OPINION: [&str; 3] = ["free", "always", "never"];

/// As the model does by itself, less, or more (ADR-0170).
pub const USUAL_THINKING: [&str; 3] = ["auto", "quick", "deep"];

/// The most one request may be given: money in millionths of the currency, time in minutes (ADR-0098).
pub const MOST_BUDGET_MICROS: i64 = 1_000_000_000_000;
pub const MOST_MINUTES: i32 = 10_080;

/// An hour, six, a day, three days, a week, a month, three months, for good.
pub const CARD_HOURS: [i32; 8] = [1, 6, 24, 72, 168, 720, 2160, 0];

/// Never, or this many times: each one spends as much again as the instance allows one request.
pub const GO_ON_ALONE: [i32; 6] = [0, 1, 2, 3, 5, 10];

impl Default for Preferences {
    fn default() -> Self {
        Self {
            steps_open: false,
            cards_open: true,
            cards_hours: 0,
            cards_private: true,
            hologram: true,
            right_click: true,
            layout: layouts::INSTANCE.into(),
            layout_phone: layouts::SAME.into(),
            first_page: String::new(),
            accent: accents::INSTANCE.into(),
            sphere: layouts::SPHERE[0].into(),
            learning: LEARNING[0].into(),
            topics: TOPICS[0].into(),
            urgent: URGENT[0].into(),
            together: true,
            helpers_talk: true,
            corrections: true,
            corrections_topics: true,
            corrections_files: true,
            corrections_tasks: true,
            corrections_approvals: true,
            corrections_notifications: true,
            corrections_drafts: true,
            tasks_alone: true,
            automation_care: true,
            tested_code: true,
            sort_files: true,
            corrections_limits: true,
            go_on_alone: 0,
            memory_tidy: MEMORY_TIDY[0].into(),
            memory_tidy_every: MEMORY_TIDY_EVERY[0].into(),
            memory_reread: MEMORY_REREAD[0].into(),
            memory_daily: 0,
            second_opinion: SECOND_OPINION[0].into(),
            advice: true,
            usual_thinking: USUAL_THINKING[0].into(),
            usual_research: false,
            usual_check: false,
            usual_fast: false,
            usual_accept_all: false,
            usual_budget_micros: 0,
            usual_minutes: 0,
            hide_personal: false,
            hidden_words: Vec::new(),
            health_online: false,
            timezone_guessed: false,
            timezone_kept: String::new(),
            header: Vec::new(),
            hidden_features: Vec::new(),
            shown_features: Vec::new(),
        }
    }
}

/// Why these words cannot be kept, as a stable code.
fn check_words(words: &[String]) -> Result<(), &'static str> {
    if words.len() > personal::MOST_WORDS {
        return Err("too_many");
    }
    let length = personal::SHORTEST_WORD..=personal::LONGEST_WORD;
    if words
        .iter()
        .any(|w| !length.contains(&w.trim().chars().count()) || w.chars().any(char::is_control))
    {
        return Err("length");
    }
    // This list is read by the app and shown in it: a password has the vault.
    if words.iter().any(|w| redact::looks_like_secret(w)) {
        return Err("contains_secret");
    }
    Ok(())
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards_private: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hologram: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_click: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_phone: Option<String>,
    /// Empty for the home screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_page: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sphere: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topics: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub urgent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub together: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub helpers_talk: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections_topics: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections_files: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections_tasks: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections_approvals: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections_notifications: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections_drafts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tasks_alone: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automation_care: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tested_code: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_files: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections_limits: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub go_on_alone: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_tidy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_tidy_every: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_reread: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_daily: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second_opinion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advice: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_thinking: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_research: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_check: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_fast: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_accept_all: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_budget_micros: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_personal: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_words: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health_online: Option<bool>,
    /// Empty for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone_kept: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_features: Option<Vec<String>>,
    /// Worked out from the one before when it is written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown_features: Option<Vec<String>>,
}

impl PreferencesUpdate {
    pub fn check(&self) -> Result<(), Error> {
        if self.cards_hours.is_some_and(|hours| !CARD_HOURS.contains(&hours)) {
            return Err(Error::field("cards_hours", "invalid"));
        }
        if self.go_on_alone.is_some_and(|n| !GO_ON_ALONE.contains(&n)) {
            return Err(Error::field("go_on_alone", "invalid"));
        }
        if self
            .layout
            .as_deref()
            // One of their own is looked for where it is kept (`home_layouts::chosen`).
            .is_some_and(|id| !layouts::CHOICES.contains(&id) && layouts::own(id).is_none())
        {
            return Err(Error::field("layout", "invalid"));
        }
        if self
            .layout_phone
            .as_deref()
            .is_some_and(|id| !layouts::PHONES.contains(&id) && layouts::own(id).is_none())
        {
            return Err(Error::field("layout_phone", "invalid"));
        }
        if self
            .accent
            .as_deref()
            .is_some_and(|id| !accents::CHOICES.contains(&id))
        {
            return Err(Error::field("accent", "invalid"));
        }
        if self
            .sphere
            .as_deref()
            .is_some_and(|how| !layouts::SPHERE.contains(&how))
        {
            return Err(Error::field("sphere", "invalid"));
        }
        if self
            .learning
            .as_deref()
            .is_some_and(|how| !LEARNING.contains(&how))
        {
            return Err(Error::field("learning", "invalid"));
        }
        if self
            .memory_tidy
            .as_deref()
            .is_some_and(|how| !MEMORY_TIDY.contains(&how))
        {
            return Err(Error::field("memory_tidy", "invalid"));
        }
        if self
            .memory_tidy_every
            .as_deref()
            .is_some_and(|every| !MEMORY_TIDY_EVERY.contains(&every))
        {
            return Err(Error::field("memory_tidy_every", "invalid"));
        }
        if self
            .memory_reread
            .as_deref()
            .is_some_and(|how| !MEMORY_REREAD.contains(&how))
        {
            return Err(Error::field("memory_reread", "invalid"));
        }
        if self.memory_daily.is_some_and(|n| !MEMORY_DAILY.contains(&n)) {
            return Err(Error::field("memory_daily", "invalid"));
        }
        if self
            .second_opinion
            .as_deref()
            .is_some_and(|how| !SECOND_OPINION.contains(&how))
        {
            return Err(Error::field("second_opinion", "invalid"));
        }
        if self
            .usual_thinking
            .as_deref()
            .is_some_and(|how| !USUAL_THINKING.contains(&how))
        {
            return Err(Error::field("usual_thinking", "invalid"));
        }
        if self
            .usual_budget_micros
            .is_some_and(|b| !(0..=MOST_BUDGET_MICROS).contains(&b))
        {
            return Err(Error::field("usual_budget_micros", "out_of_range"));
        }
        if self
            .usual_minutes
            .is_some_and(|m| !(0..=MOST_MINUTES).contains(&m))
        {
            return Err(Error::field("usual_minutes", "out_of_range"));
        }
        if let Some(words) = &self.hidden_words {
            check_words(words).map_err(|code| Error::field("hidden_words", code))?;
        }
        if self
            .timezone_kept
            .as_deref()
            .is_some_and(|tz| !tz.is_empty() && validate::timezone(tz).is_err())
        {
            return Err(Error::field("timezone_kept", "invalid"));
        }
        if self.topics.as_deref().is_some_and(|how| !TOPICS.contains(&how)) {
            return Err(Error::field("topics", "invalid"));
        }
        if self.urgent.as_deref().is_some_and(|how| !URGENT.contains(&how)) {
            return Err(Error::field("urgent", "invalid"));
        }
        if self
            .header
            .as_ref()
            .is_some_and(|items| items.len() > HEADER_MAX || !items.iter().all(|i| header_item(i)))
        {
            return Err(Error::field("header", "invalid"));
        }
        if let Some(hidden) = &self.hidden_features {
            let once: std::collections::BTreeSet<_> = hidden.iter().collect();
            if once.len() != hidden.len() || hidden.iter().any(|id| features::get(id).is_none()) {
                return Err(Error::field("hidden_features", "invalid"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn hidden_words_are_short_and_no_secrets() {
        let refused = |words: Vec<String>| {
            let update = PreferencesUpdate {
                hidden_words: Some(words),
                ..PreferencesUpdate::default()
            };
            update.check().err().map(|e| e.fields[0].code.clone())
        };
        assert_eq!(refused(vec!["rue des Lilas".into(), "Li".into()]), None);
        assert_eq!(refused(vec!["a ".into()]).as_deref(), Some("length"));
        assert_eq!(refused(vec!["a".repeat(81)]).as_deref(), Some("length"));
        assert_eq!(refused(vec!["ab".into(); 101]).as_deref(), Some("too_many"));
        let token = format!("ghp_{}", "aB3dE6gH9jK2mN5pQ8sT1vW4xY7zA0cD3fG6");
        assert_eq!(refused(vec![token]).as_deref(), Some("contains_secret"));
    }

    #[test]
    fn missing_and_unknown_choices_do_not_matter() {
        assert_eq!(
            serde_json::from_str::<Preferences>("{}").unwrap(),
            Preferences::default()
        );
        // What is not changed is not written: it would take the place of what was chosen.
        assert_eq!(
            serde_json::to_string(&PreferencesUpdate::default()).unwrap(),
            "{}"
        );
        let later: Preferences = serde_json::from_str(r#"{"steps_open":true,"later":1}"#).unwrap();
        assert!(later.steps_open && later.cards_open && later.cards_private && later.hologram);
        assert!(later.right_click);
        assert!(later.corrections && later.corrections_topics && later.corrections_drafts);
        let nothing = serde_json::to_string(&PreferencesUpdate::default()).unwrap();
        assert_eq!(nothing, "{}", "a choice left out is not written");
    }

    #[test]
    fn the_home_screen_is_one_of_the_list() {
        let check = |id: &str| {
            PreferencesUpdate {
                layout: Some(id.into()),
                ..PreferencesUpdate::default()
            }
            .check()
            .is_ok()
        };
        assert!(layouts::CHOICES.iter().all(|id| check(id)));
        assert!(!check("") && !check("another"));
    }

    #[test]
    fn the_colour_is_one_of_the_list() {
        let check = |id: &str| {
            PreferencesUpdate {
                accent: Some(id.into()),
                ..PreferencesUpdate::default()
            }
            .check()
            .is_ok()
        };
        assert!(accents::CHOICES.iter().all(|id| check(id)));
        assert!(!check("") && !check("#ff0000"));
    }

    #[test]
    fn only_features_there_are_can_be_hidden() {
        let check = |ids: &[&str]| {
            PreferencesUpdate {
                hidden_features: Some(ids.iter().map(|i| (*i).to_owned()).collect()),
                ..PreferencesUpdate::default()
            }
            .check()
            .is_ok()
        };
        assert!(check(&[]) && check(&["computers", "contacts"]));
        assert!(!check(&["computers", "computers"]) && !check(&["another"]));
    }

    #[test]
    fn a_feature_hidden_at_first_stays_so_until_it_is_shown() {
        let read = |kept: &str| {
            serde_json::from_str::<Preferences>(kept)
                .unwrap()
                .settled()
                .hidden_features
        };
        assert_eq!(read("{}"), ["home"]);
        assert_eq!(read(r#"{"hidden_features":["contacts"]}"#), ["contacts", "home"]);
        assert_eq!(read(r#"{"hidden_features":["home"]}"#), ["home"]);
        assert!(read(r#"{"shown_features":["home"]}"#).is_empty());
        assert_eq!(features::shown(&["contacts".into()]), ["home"]);
        assert!(features::shown(&["home".into()]).is_empty());
    }

    #[test]
    fn shortcuts_are_rows_of_the_menu() {
        let check = |items: &[&str]| {
            PreferencesUpdate {
                header: Some(items.iter().map(|i| (*i).to_owned()).collect()),
                ..PreferencesUpdate::default()
            }
            .check()
            .is_ok()
        };
        assert!(check(&[]) && check(&["files", "theme", "logout"]));
        assert!(check(&["workspace:0190d5a0-0000-7000-8000-000000000001"]));
        assert!(!check(&["requests"]) && !check(&["workspace:mine"]) && !check(&["files"; HEADER_MAX + 1]));
        // The places are those of the web app, in the same order.
        let menu = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/web/src/lib/menu.ts");
        let menu = std::fs::read_to_string(menu).unwrap();
        let list = menu.split("menuItems: MenuItem[] = [").nth(1).unwrap();
        let list = list.split("];").next().unwrap();
        let mut places: Vec<&str> = list
            .split("{ id: \"")
            .skip(1)
            .map(|i| i.split('"').next().unwrap())
            .collect();
        places.extend(["theme", "logout"]);
        assert_eq!(places, HEADER_ITEMS);
    }
}
