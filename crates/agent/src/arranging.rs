//! Which arrangements of the home screen suit what a person describes in their own words (ADR-0156): a request of
//! its own, like looking for a past one (ADR-0119). It is private, knows nothing of the person, has no tool,
//! and changes nothing: the person chooses among what it answers.

use bragnan_core::layouts;
use serde::{Deserialize, Serialize};

/// The screen an arrangement is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = LayoutScreen)]
pub enum Screen {
    #[default]
    Wide,
    Phone,
}

impl Screen {
    /// What such a request is for (`runs.purpose`).
    pub fn purpose(self) -> &'static str {
        match self {
            Self::Wide => "layout",
            Self::Phone => "layout_phone",
        }
    }

    pub fn of(purpose: Option<&str>) -> Option<Self> {
        [Self::Wide, Self::Phone]
            .into_iter()
            .find(|s| purpose == Some(s.purpose()))
    }

    /// The arrangements there are, and how to answer: lines a screen can show as results.
    pub fn guide(self) -> String {
        let phone = self == Self::Phone;
        let list: Vec<String> = layouts::drawn()
            .into_iter()
            .filter(|d| d.phone == phone)
            .map(|d| format!("- {}: {}. {}", d.id, d.name, d.about))
            .collect();
        format!(
            "\nThe user describes how they would like the home screen of Bragnan to be {}. These are the \
             arrangements there are, by identifier; the sphere is the round presence that shows what you are \
             doing, and can be added to or taken away from each of them:\n{}\n\
             Answer with those that suit them, the best first, three at most, one per line and nothing else, \
             exactly in this form:\n\
             - identifier: in one short sentence, why it suits them, in the language they write in\n\
             Keep the identifiers as they are, and never write one in the sentence. When none suits, say so in one \
             sentence. Do not change the arrangement and do not offer to: they choose it themselves on the screen \
             they are reading.",
            if phone { "on their phone" } else { "on a computer" },
            list.join("\n"),
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn it_is_told_every_arrangement_of_the_screen_and_only_those() {
        for (screen, ids) in [
            (Screen::Wide, layouts::LAYOUTS),
            (Screen::Phone, &layouts::PHONES[1..]),
        ] {
            assert_eq!(Screen::of(Some(screen.purpose())), Some(screen));
            let guide = screen.guide();
            let told: Vec<&str> = guide
                .lines()
                .filter_map(|l| l.strip_prefix("- ")?.split_once(": ").map(|(id, _)| id))
                .filter(|id| *id != "identifier")
                .collect();
            assert_eq!(told, ids);
        }
        assert_eq!(
            Screen::of(Some(crate::requests::Finding::Requests.purpose())),
            None
        );
        assert_eq!(Screen::of(None), None);
    }
}
