//! What Bragnan may do on this computer. It is chosen here, kept here, and nothing the instance sends
//! changes it.

use std::path::{Component, Path, PathBuf};

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::order::{Order, What};

/// The most folders, and the most programs, that a computer allows; the instance takes no more.
pub const MOST: usize = 200;
/// The longest path of one of them.
pub const LONGEST: usize = 1024;

/// How long an acceptance holds for the request it was given to ([`What::holds`]).
pub const HOLDS: Duration = Duration::from_secs(15 * 60);

/// When a right asks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// A window of this computer asks, each time.
    #[default]
    Here,
    /// The approval of the app is enough.
    App,
    /// Not each time.
    Never,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub path: PathBuf,
    /// Also change what is in it.
    #[serde(default)]
    pub write: bool,
    #[serde(default)]
    pub ask: Ask,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    /// The whole path.
    pub path: PathBuf,
    #[serde(default)]
    pub ask: Ask,
}

/// Everything is off at first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rights {
    pub folders: Vec<Folder>,
    pub programs: Vec<Program>,
    /// See the screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<Ask>,
    /// Use the mouse and the keyboard, on what the screen shows: nothing without [`Rights::screen`], and never
    /// without a question ([`Ask::Never`] counts as the app).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hands: Option<Ask>,
}

/// What becomes of an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Go,
    AskHere,
    /// The approval of the app is needed, and the order does not have it.
    Unapproved,
    /// No right covers it.
    Refused,
}

impl Rights {
    /// The deepest allowed folder that `path` is in: what is said of a folder counts for what is in it,
    /// until something else is said of a folder inside. A path that climbs (`..`) is in none.
    pub fn folder_of(&self, path: &Path) -> Option<&Folder> {
        if path.components().any(|c| c == Component::ParentDir) {
            return None;
        }
        self.folders
            .iter()
            .filter(|f| path.starts_with(&f.path))
            .max_by_key(|f| f.path.components().count())
    }

    /// Who is asked before the mouse and the keyboard are used. A picture of the screen comes back with each act:
    /// when that is asked on the computer, so is this.
    pub fn asks_for_hands(&self) -> Option<Ask> {
        Some(match (self.screen?, self.hands?) {
            (Ask::Here, _) | (_, Ask::Here) => Ask::Here,
            _ => Ask::App,
        })
    }

    /// What the rights say of an order, before anything is touched.
    pub fn decide(&self, order: &Order) -> Decision {
        let mut asks = Vec::new();
        for (path, write) in order.what.paths() {
            match self.folder_of(path) {
                Some(f) if f.write || !write => asks.push(f.ask),
                _ => return Decision::Refused,
            }
        }
        if let What::Run { program, .. } = &order.what {
            match self.programs.iter().find(|p| p.path == *program) {
                Some(p) => asks.push(p.ask),
                None => return Decision::Refused,
            }
        }
        match order.what {
            What::Rights {} => return Decision::Go,
            What::Look {} => asks.extend(self.screen),
            // What it does is seen: without the screen, there is no hand.
            What::Act { .. } => asks.extend(self.asks_for_hands()),
            _ => {}
        }
        if asks.is_empty() {
            return Decision::Refused;
        }
        if asks.contains(&Ask::Here) {
            return Decision::AskHere;
        }
        // "Not each time" does not hold for a change once the request has read something from outside: a page
        // could have asked for it. Reading more changes nothing here, and what is read is outside content.
        let outside = order.outside && order.what.changes();
        if (asks.contains(&Ask::App) || outside) && !order.approved {
            return Decision::Unapproved;
        }
        Decision::Go
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::order::tests::order;

    fn rights(ask: Ask) -> Rights {
        Rights {
            folders: vec![
                Folder {
                    path: "/home/ada".into(),
                    write: false,
                    ask,
                },
                Folder {
                    path: "/home/ada/work".into(),
                    write: true,
                    ask,
                },
            ],
            programs: vec![Program {
                path: "/usr/bin/git".into(),
                ask,
            }],
            screen: Some(ask),
            hands: Some(ask),
        }
    }

    fn read(path: &str) -> What {
        What::Read { path: path.into() }
    }

    fn write(path: &str) -> What {
        What::Write {
            path: path.into(),
            content: String::new(),
            replace: false,
        }
    }

    fn run(program: &str, folder: &str) -> What {
        What::Run {
            program: program.into(),
            args: vec![],
            folder: folder.into(),
        }
    }

    fn press() -> What {
        What::Act {
            act: crate::order::Act::Press {
                item: 1,
                name: "Send".into(),
            },
        }
    }

    #[test]
    fn the_hands_need_the_screen_and_always_a_question() {
        let mut r = rights(Ask::Never);
        let mut asked = order(press());
        assert_eq!(r.decide(&asked), Decision::Unapproved);
        asked.approved = true;
        assert_eq!(r.decide(&asked), Decision::Go);
        r.hands = Some(Ask::Here);
        assert_eq!(r.decide(&asked), Decision::AskHere);
        (r.screen, r.hands) = (Some(Ask::Here), Some(Ask::App));
        assert_eq!(r.decide(&asked), Decision::AskHere, "each act shows the screen");
        assert_eq!(r.asks_for_hands(), Some(Ask::Here), "and it is said");
        r.screen = None;
        assert_eq!(r.decide(&asked), Decision::Refused);
        (r.screen, r.hands) = (Some(Ask::Never), None);
        assert_eq!(r.decide(&asked), Decision::Refused);
    }

    #[test]
    fn nothing_is_allowed_at_first() {
        for what in [
            read("/home/ada/a"),
            write("/home/ada/a"),
            run("/usr/bin/git", "/home/ada"),
            What::Look {},
            press(),
        ] {
            assert_eq!(Rights::default().decide(&order(what)), Decision::Refused);
        }
    }

    #[test]
    fn an_order_stays_inside_what_was_chosen() {
        let r = rights(Ask::Never);
        for (what, decision) in [
            (read("/home/ada/notes.txt"), Decision::Go),
            (read("/home/ada/work/a"), Decision::Go),
            (write("/home/ada/work/a"), Decision::Go),
            (write("/home/ada/notes.txt"), Decision::Refused),
            (read("/home/adam/notes.txt"), Decision::Refused),
            (read("/etc/passwd"), Decision::Refused),
            (read("/home/ada/work/../../eve/notes.txt"), Decision::Refused),
            (read("/home/ada/work/../notes.txt"), Decision::Refused),
            (run("/usr/bin/git", "/home/ada/work"), Decision::Go),
            (run("/usr/bin/git", "/home/ada"), Decision::Refused),
            (run("/usr/bin/git", "/tmp"), Decision::Refused),
            (run("/usr/bin/bash", "/home/ada/work"), Decision::Refused),
            (run("git", "/home/ada/work"), Decision::Refused),
        ] {
            assert_eq!(r.decide(&order(what.clone())), decision, "{what:?}");
        }
    }

    #[test]
    fn the_strictest_question_of_an_order_counts() {
        let mut r = rights(Ask::Never);
        r.programs[0].ask = Ask::Here;
        let mut asked = order(run("/usr/bin/git", "/home/ada/work"));
        asked.approved = true;
        assert_eq!(r.decide(&asked), Decision::AskHere);
    }

    #[test]
    fn the_app_says_that_the_person_approved() {
        let r = rights(Ask::App);
        let mut asked = order(read("/home/ada/a"));
        assert_eq!(r.decide(&asked), Decision::Unapproved);
        asked.approved = true;
        assert_eq!(r.decide(&asked), Decision::Go);
    }

    #[test]
    fn the_screen_is_a_right_of_its_own() {
        let mut r = rights(Ask::Never);
        let mut asked = order(What::Look {});
        asked.outside = true;
        assert_eq!(r.decide(&asked), Decision::Go, "looking changes nothing");
        r.screen = Some(Ask::App);
        assert_eq!(r.decide(&asked), Decision::Unapproved);
        r.screen = Some(Ask::Here);
        assert_eq!(r.decide(&asked), Decision::AskHere);
        r.screen = None;
        assert_eq!(r.decide(&asked), Decision::Refused);
    }

    #[test]
    fn not_each_time_ends_with_outside_content() {
        let r = rights(Ask::Never);
        let mut asked = order(read("/home/ada/work/a"));
        asked.outside = true;
        assert_eq!(r.decide(&asked), Decision::Go, "reading changes nothing");
        asked.what = write("/home/ada/work/a");
        assert_eq!(r.decide(&asked), Decision::Unapproved);
        asked.what = run("/usr/bin/git", "/home/ada/work");
        assert_eq!(r.decide(&asked), Decision::Unapproved);
        asked.approved = true;
        assert_eq!(r.decide(&asked), Decision::Go);
    }
}
