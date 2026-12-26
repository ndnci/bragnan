//! The looks a file can have: colours and fonts, the same in the three kinds.

use serde::Deserialize;

/// A look, by the name the assistant gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// Blue on white, for work.
    #[default]
    Plain,
    /// Deep green.
    Forest,
    /// Warm orange and red.
    Sunset,
    /// Black and grey, headings with serifs.
    Classic,
    /// Slides on a dark background; the other files are written on white all the same.
    Night,
}

/// Colours are written as six hexadecimal digits, as the files do.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Style {
    /// The background of an opening slide.
    pub deep: &'static str,
    pub paper: &'static str,
    pub ink: &'static str,
    pub muted: &'static str,
    /// The background of a card, or of one row in two.
    pub soft: &'static str,
    pub line: &'static str,
    /// The six colours of charts; the first is also the one of headings and of the heads of tables.
    pub accents: [&'static str; 6],
    pub headings: &'static str,
    pub body: &'static str,
}

impl Look {
    pub const ALL: [&'static str; 5] = ["plain", "forest", "sunset", "classic", "night"];

    pub(crate) fn style(self) -> Style {
        let plain = Style {
            deep: "14294B",
            paper: "FFFFFF",
            ink: "1F2937",
            muted: "5B6472",
            soft: "F1F5FB",
            line: "D5DCE6",
            accents: ["2557A7", "0F8B8D", "C2571A", "7A4FB5", "4B7F2B", "B4325A"],
            headings: "Calibri",
            body: "Calibri",
        };
        match self {
            Look::Plain => plain,
            Look::Forest => Style {
                deep: "16362B",
                soft: "F0F6F2",
                line: "D3E0D8",
                accents: ["23694D", "8A6A12", "2E6E8E", "A0482C", "5B7F1E", "6B4C8A"],
                ..plain
            },
            Look::Sunset => Style {
                deep: "4A1D24",
                soft: "FDF4EF",
                line: "EBD9CF",
                accents: ["B3401F", "8C2F5B", "9A6A00", "3C6E71", "6A4C93", "2F6690"],
                ..plain
            },
            Look::Classic => Style {
                deep: "1C1C1E",
                ink: "1C1C1E",
                muted: "5C5C61",
                soft: "F4F4F5",
                line: "D4D4D8",
                accents: ["3F3F46", "9A3412", "1D4E89", "4D7C0F", "86198F", "A16207"],
                headings: "Georgia",
                ..plain
            },
            Look::Night => Style {
                deep: "0B1020",
                paper: "121A2E",
                ink: "EEF2FA",
                muted: "A9B4C9",
                soft: "1D2842",
                line: "33415F",
                accents: ["7FB2FF", "5AD1C2", "FFB36B", "C6A1FF", "A6DB7C", "FF8FAB"],
                ..plain
            },
        }
    }

    /// The look on a sheet of paper: a dark background is for a screen.
    pub(crate) fn on_paper(self) -> Style {
        match self {
            Look::Night => Look::Plain.style(),
            other => other.style(),
        }
    }
}
