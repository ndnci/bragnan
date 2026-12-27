//! An order: what the instance asks of this computer, signed by the key this computer knows it by.

use std::path::{Path, PathBuf};

use aws_lc_rs::signature;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::agents;
use crate::pages::{PageAct, is_site, site_of};

/// The first word of each document: a document the instance signed for something else is never an order.
pub const PROTOCOL: &str = "bragnan-computer/1";

/// The longest life of an order. One that says more is refused.
pub const LASTS: Duration = Duration::minutes(2);

/// The largest order: the largest file, and what goes with it.
const LARGEST: usize = 15 * 1024 * 1024;
/// The longest path of an order, and the longest words of a search.
const LONGEST: usize = 4096;
/// The longest piece of work told to a coding agent, in characters: the person reads all of it.
pub const TASK: usize = 7000;
/// How long a coding agent works on it, the questions it asks on the way included.
pub const CODE_TIME: std::time::Duration = std::time::Duration::from_secs(40 * 60);
/// The most files one order moves or deletes.
pub const MANY: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub protocol: String,
    /// The computer it is for, as the instance knows it.
    pub computer: Uuid,
    /// Above that of every order before it.
    pub number: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub ends: OffsetDateTime,
    /// The person approved it in the app.
    pub approved: bool,
    /// The request it comes from: what the person accepts once may hold for the rest of it ([`What::holds`]).
    pub request: Uuid,
    /// That request has read something from outside: a page, a message, a document.
    pub outside: bool,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum What {
    /// What was allowed here. It touches nothing.
    Rights {},
    /// What is in a folder.
    List {
        path: PathBuf,
    },
    /// The files of a folder, and of those inside it, whose name holds these words.
    Find {
        path: PathBuf,
        words: String,
    },
    Read {
        path: PathBuf,
    },
    Write {
        path: PathBuf,
        /// Base64: a file is not always text.
        content: String,
        /// Without it, a file that is there already is left as it is.
        #[serde(default)]
        replace: bool,
    },
    MakeFolder {
        path: PathBuf,
    },
    /// One question for all of them: forty pictures to rename are one thing to decide.
    Move {
        moves: Vec<Move>,
    },
    /// To the bin of the system.
    Delete {
        paths: Vec<PathBuf>,
    },
    Run {
        program: PathBuf,
        #[serde(default)]
        args: Vec<String>,
        /// Where it starts.
        folder: PathBuf,
    },
    /// A piece of work for a coding agent of the person, in a folder (ADR-0213).
    Code {
        /// As [`agents::KNOWN`] calls it: the program is the one that was chosen here.
        agent: String,
        folder: PathBuf,
        task: String,
    },
    /// A picture of the screen, and the words of its front window.
    Look {},
    /// One thing done with the mouse or the keyboard, on what the last look of the same request showed.
    Act {
        act: Act,
    },
    /// The tabs of a browser that show an allowed site.
    Tabs {},
    /// Opens a page of an allowed site in a new tab, and tells it.
    Open {
        address: String,
    },
    /// What a page says: its text, and what can be pressed or filled in it.
    Page {
        /// The site the tab must still show.
        site: String,
        tab: i64,
        /// Which part of a long text, from 1.
        #[serde(default)]
        part: u32,
    },
    /// One thing done in a page, on what the last look at it told.
    Use {
        site: String,
        tab: i64,
        act: PageAct,
    },
}

/// Each one names what it is done on, as the last look told it: this computer compares, and does nothing when what
/// is there is not that any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case", deny_unknown_fields)]
pub enum Act {
    /// A button, a link, a box: by its number and its name.
    Press { item: u32, name: String },
    /// Writes in a field, in the place of what it holds.
    Fill { item: u32, name: String, text: String },
    /// A place of the picture, for what has no number. `name` says what is there, for the person.
    Click {
        x: i32,
        y: i32,
        name: String,
        #[serde(default)]
        double: bool,
        #[serde(default)]
        right: bool,
    },
    /// Writes where the cursor is.
    Type { text: String },
    /// Keys pressed together, such as `ctrl+s`.
    Keys { keys: String },
    /// Turns the wheel over a place of the picture: down, or up when it is negative.
    Scroll { x: i32, y: i32, turns: i32 },
}

/// The longest text that is written at once: what is compared before it stays true while it is written.
pub const TYPED: usize = 2000;
/// The longest name of something on the screen, as an order repeats it.
const NAMED: usize = 400;
/// The most turns of the wheel.
const TURNS: i32 = 30;

impl Act {
    fn sound(&self) -> bool {
        // A new line in a name would look like another line of the journal; in a text, it is one.
        let named = |n: &str| n.len() <= NAMED && !n.chars().any(char::is_control);
        let typed = |t: &str| {
            !t.is_empty()
                && t.chars().count() <= TYPED
                // Not a tab: it goes to the next field, which may be one for a password.
                && !t.chars().any(|c| c.is_control() && c != '\n')
        };
        match self {
            Self::Press { name, .. } | Self::Click { name, .. } => named(name),
            Self::Fill { name, text, .. } => named(name) && (text.is_empty() || typed(text)),
            Self::Type { text } => typed(text),
            Self::Keys { keys } => Keys::read(keys).is_some(),
            Self::Scroll { turns, .. } => *turns != 0 && turns.abs() <= TURNS,
        }
    }

    /// One word for it, that each program has a text for.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Press { .. } => "press",
            Self::Fill { .. } => "fill",
            Self::Click { .. } => "click",
            Self::Type { .. } => "type",
            Self::Keys { .. } => "keys",
            Self::Scroll { .. } => "scroll",
        }
    }

    /// What it is done on.
    pub fn on(&self) -> &str {
        match self {
            Self::Press { name, .. } | Self::Click { name, .. } | Self::Fill { name, .. } => name,
            Self::Keys { keys } => keys,
            Self::Scroll { turns, .. } if *turns > 0 => "↓",
            Self::Scroll { .. } => "↑",
            Self::Type { .. } => "",
        }
    }

    /// What it writes.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Fill { text, .. } | Self::Type { text } => Some(text),
            _ => None,
        }
    }

    /// What is done, never the text that is written.
    fn line(&self) -> String {
        match self {
            Self::Press { name, .. } => format!("press {name:?}"),
            Self::Fill { name, text, .. } => {
                format!("write {} characters in {name:?}", text.chars().count())
            }
            Self::Click { x, y, name, .. } => format!("click {name:?} at {x},{y}"),
            Self::Type { text } => format!("write {} characters", text.chars().count()),
            Self::Keys { keys } => format!("keys {keys}"),
            Self::Scroll { turns, .. } => format!("scroll {}", if *turns > 0 { "down" } else { "up" }),
        }
    }
}

/// Keys pressed together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Function(u8),
    Named(Named),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Enter,
    Tab,
    Escape,
    Space,
    Backspace,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
}

impl Keys {
    /// Only what works inside a window. What reaches the system itself is refused: the key of the system's menu, the
    /// ones that open a terminal or a box to run a program, that change the session or that end it.
    pub fn read(text: &str) -> Option<Self> {
        let mut keys = Self {
            ctrl: false,
            alt: false,
            shift: false,
            key: Key::Char(' '),
        };
        let mut parts: Vec<&str> = text.split('+').collect();
        let last = parts.pop()?;
        for part in parts {
            let held = match part {
                "ctrl" => &mut keys.ctrl,
                "alt" => &mut keys.alt,
                "shift" => &mut keys.shift,
                _ => return None,
            };
            if std::mem::replace(held, true) {
                return None;
            }
        }
        keys.key = match last {
            "enter" => Key::Named(Named::Enter),
            "tab" => Key::Named(Named::Tab),
            "escape" => Key::Named(Named::Escape),
            "space" => Key::Named(Named::Space),
            "backspace" => Key::Named(Named::Backspace),
            "delete" => Key::Named(Named::Delete),
            "home" => Key::Named(Named::Home),
            "end" => Key::Named(Named::End),
            "pageup" => Key::Named(Named::PageUp),
            "pagedown" => Key::Named(Named::PageDown),
            "up" => Key::Named(Named::Up),
            "down" => Key::Named(Named::Down),
            "left" => Key::Named(Named::Left),
            "right" => Key::Named(Named::Right),
            other => {
                let mut chars = other.chars();
                match (chars.next()?, chars.next()) {
                    (c, None) if c.is_ascii_lowercase() || c.is_ascii_digit() => Key::Char(c),
                    ('f', Some(_)) => {
                        let n: u8 = other.get(1..)?.parse().ok()?;
                        (1..=12).contains(&n).then_some(Key::Function(n))?
                    }
                    _ => return None,
                }
            }
        };
        // A character alone is a text to write, not keys.
        let alone = !(keys.ctrl || keys.alt);
        if matches!(keys.key, Key::Char(_)) && alone {
            return None;
        }
        // Both together, and what a system does with Alt or Ctrl by itself.
        let system = match keys.key {
            _ if keys.ctrl && keys.alt => true,
            Key::Function(_) => keys.alt || keys.ctrl,
            Key::Named(Named::Tab | Named::Escape | Named::Space) => keys.alt || keys.ctrl,
            _ => false,
        };
        (!system).then_some(keys)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

impl What {
    /// Whether something on the computer is not the same after it, as far as anyone can tell.
    pub fn changes(&self) -> bool {
        // Opening an address tells it to its site, and some addresses do something by themselves.
        matches!(self, Self::Act { .. } | Self::Use { .. } | Self::Open { .. })
            || self.paths().iter().any(|(_, write)| *write)
    }

    /// Whether an acceptance holds for the rest of its request, for a while ([`crate::rights::HOLDS`]): nobody can
    /// answer the same question ten times for one thing.
    pub fn holds(&self) -> bool {
        matches!(
            self,
            Self::Look {} | Self::Act { .. } | Self::Open { .. } | Self::Page { .. } | Self::Use { .. }
        )
    }

    /// The site of a page it is about.
    pub fn site(&self) -> Option<String> {
        match self {
            Self::Open { address } => site_of(address),
            Self::Page { site, .. } | Self::Use { site, .. } => Some(site.clone()),
            _ => None,
        }
    }

    /// How the lines begin whose acceptance is one of `self` too ([`Self::covers`]).
    pub fn accepted_by(&self) -> Vec<String> {
        let site = self.site().unwrap_or_default();
        match self {
            Self::Look {} => vec![LOOKS.to_owned(), ACTS.to_owned()],
            Self::Act { .. } => vec![ACTS.to_owned()],
            Self::Page { .. } => vec![
                format!("{READS}{site}: "),
                format!("{OPENS}{site}: "),
                format!("{USES}{site}: "),
            ],
            Self::Open { .. } => vec![format!("{OPENS}{site}: "), format!("{USES}{site}: ")],
            Self::Use { .. } => vec![format!("{USES}{site}: ")],
            _ => vec![],
        }
    }

    /// Whether the acceptance of `self` is one of `other` too, when it holds: whoever lets Bragnan use the mouse lets
    /// it see what it does, and not the other way round.
    pub fn covers(&self, other: &Self) -> bool {
        match other {
            Self::Look {} => self.holds(),
            Self::Act { .. } => matches!(self, Self::Act { .. }),
            // For that site only.
            Self::Page { .. } => self.site().is_some() && self.site() == other.site(),
            Self::Open { .. } => {
                matches!(self, Self::Open { .. } | Self::Use { .. }) && self.site() == other.site()
            }
            Self::Use { .. } => matches!(self, Self::Use { .. }) && self.site() == other.site(),
            _ => false,
        }
    }

    /// One word for what it does.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Rights {} => "rights",
            Self::List { .. } => "list",
            Self::Find { .. } => "find",
            Self::Read { .. } => "read",
            Self::Write { replace: false, .. } => "write",
            Self::Write { replace: true, .. } => "replace",
            Self::MakeFolder { .. } => "make_folder",
            Self::Move { .. } => "move",
            Self::Delete { .. } => "delete",
            Self::Run { .. } => "run",
            Self::Code { .. } => "code",
            Self::Look {} => "look",
            Self::Act { .. } => "act",
            Self::Tabs {} => "tabs",
            Self::Open { .. } => "open",
            Self::Page { .. } => "page",
            Self::Use { .. } => "use",
        }
    }

    /// Whether it can be shown to its person as it is: no path that is endless or that writes on other lines.
    pub fn sound(&self) -> bool {
        let sound = |p: &Path| {
            p.as_os_str().len() <= LONGEST && p.to_str().is_some_and(|p| !p.chars().any(char::is_control))
        };
        let paths = self.paths();
        let itself = match self {
            Self::Run { program, .. } => sound(program),
            Self::Find { words, .. } => words.len() <= LONGEST,
            Self::Code { agent, task, .. } => {
                agents::known(agent).is_some()
                    && !task.trim().is_empty()
                    && task.chars().count() <= TASK
                    && !task.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
            }
            Self::Act { act } => act.sound(),
            Self::Open { address } => site_of(address).is_some(),
            Self::Page { site, .. } => is_site(site),
            Self::Use { site, act, .. } => is_site(site) && act.sound(),
            _ => true,
        };
        itself && paths.len() <= 2 * MANY && paths.iter().all(|(p, _)| sound(p))
    }

    /// The paths it touches, and whether it changes them. A program can change all that is around it.
    pub fn paths(&self) -> Vec<(&Path, bool)> {
        match self {
            Self::Rights {}
            | Self::Look {}
            | Self::Act { .. }
            | Self::Tabs {}
            | Self::Open { .. }
            | Self::Page { .. }
            | Self::Use { .. } => vec![],
            Self::List { path } | Self::Find { path, .. } | Self::Read { path } => vec![(path, false)],
            Self::Write { path, .. } | Self::MakeFolder { path } => vec![(path, true)],
            Self::Delete { paths } => paths.iter().map(|p| (p.as_path(), true)).collect(),
            Self::Move { moves } => moves
                .iter()
                .flat_map(|m| [(m.from.as_path(), true), (m.to.as_path(), true)])
                .collect(),
            Self::Run { folder, .. } | Self::Code { folder, .. } => vec![(folder, true)],
        }
    }

    /// One line for the journal: what is done and where, never the content of a file.
    pub fn line(&self) -> String {
        let show = |p: &Path| p.display().to_string();
        match self {
            Self::Rights {} => "rights".to_owned(),
            Self::Look {} => LOOKS.to_owned(),
            Self::Act { act } => format!("{ACTS}{}", act.line()),
            Self::Tabs {} => TABS.to_owned(),
            Self::Open { address } => format!("{OPENS}{}: {address}", self.site().unwrap_or_default()),
            Self::Page { site, tab, .. } => format!("{READS}{site}: tab {tab}"),
            Self::Use { site, act, .. } => format!("{USES}{site}: {}", act.line()),
            Self::List { path } => format!("list {}", show(path)),
            Self::Find { path, words } => format!("find {words:?} in {}", show(path)),
            Self::Read { path } => format!("read {}", show(path)),
            Self::Write { path, replace, .. } => {
                format!("{} {}", if *replace { "replace" } else { "write" }, show(path))
            }
            Self::MakeFolder { path } => format!("make folder {}", show(path)),
            Self::Move { moves } => {
                let each = moves
                    .iter()
                    .map(|m| format!("{} to {}", show(&m.from), show(&m.to)));
                format!("move {}", each.collect::<Vec<_>>().join(", "))
            }
            Self::Delete { paths } => {
                let each = paths.iter().map(|p| show(p));
                format!("delete {}", each.collect::<Vec<_>>().join(", "))
            }
            Self::Run {
                program,
                args,
                folder,
            } => format!("run {} {args:?} in {}", show(program), show(folder)),
            Self::Code { agent, folder, .. } => format!("{CODES}{agent} in {}", show(folder)),
        }
    }
}

/// How the lines of a look and of an act begin: what was accepted for one is found by them.
pub const LOOKS: &str = "look at the screen";
pub const ACTS: &str = "use the screen: ";
/// The same for the pages of a browser: the site follows, then `: `.
pub const TABS: &str = "look at the tabs";
pub const OPENS: &str = "open a page of ";
pub const READS: &str = "look at a page of ";
pub const USES: &str = "use a page of ";
/// How the line of a work given to a coding agent begins, and that of each thing it asked on the way.
pub const CODES: &str = "code with ";
pub const STEPS: &str = "coding agent: ";
/// The rights were written by another program, and are again what the person chose.
pub const PUT_BACK: &str = "put the rights back";

/// The kind of what a line of [`What::line`] says, for a text in the person's language, and what it is about.
pub fn kind(line: &str) -> (&'static str, &str) {
    const KINDS: &[(&str, &str)] = &[
        ("list ", "list"),
        ("find ", "find"),
        ("read ", "read"),
        ("write ", "write"),
        ("replace ", "replace"),
        ("make folder ", "make_folder"),
        ("move ", "move"),
        ("delete ", "delete"),
        ("run ", "run"),
        (ACTS, "act"),
        (OPENS, "open"),
        (READS, "page"),
        (USES, "use"),
        (CODES, "code"),
        (STEPS, "step"),
    ];
    KINDS
        .iter()
        .find_map(|(begins, kind)| Some((*kind, line.strip_prefix(begins)?)))
        .unwrap_or(match line {
            "stop" => ("stop", ""),
            "start again" => ("start", ""),
            "rights" => ("rights", ""),
            PUT_BACK => ("put_back", ""),
            LOOKS => ("look", ""),
            TABS => ("tabs", ""),
            _ => ("other", line),
        })
}

/// What travels: the exact text that was signed, and its signature.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Signed {
    pub document: String,
    pub signature: String,
    /// The number of the order, beside what was signed: only to name in the answer an order that cannot be
    /// read. Nothing is decided by it.
    #[serde(default)]
    pub number: u64,
}

/// Why an order is not one. Said to the instance as a code, and nothing is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Invalid {
    #[error("it was not signed by this computer's instance")]
    Signature,
    #[error("it is not an order this program knows")]
    Unknown,
    #[error("it is for another computer")]
    OtherComputer,
    #[error("its time has passed")]
    Ended,
    #[error("it was given already")]
    Again,
}

/// The instance this computer obeys, and what the instance calls it.
#[derive(Debug, Clone)]
pub struct Known {
    /// The raw Ed25519 key, pinned when this computer was paired.
    pub key: Vec<u8>,
    pub computer: Uuid,
}

impl Known {
    /// Reads an order. Its number still has to be kept with [`Numbers::take`].
    pub fn read(&self, signed: &Signed, now: OffsetDateTime) -> Result<Order, Invalid> {
        if signed.document.len() > LARGEST {
            return Err(Invalid::Unknown);
        }
        let proof = URL_SAFE_NO_PAD
            .decode(&signed.signature)
            .map_err(|_| Invalid::Signature)?;
        signature::UnparsedPublicKey::new(&signature::ED25519, &self.key)
            .verify(signed.document.as_bytes(), &proof)
            .map_err(|_| Invalid::Signature)?;
        let order: Order = serde_json::from_str(&signed.document).map_err(|_| Invalid::Unknown)?;
        if order.protocol != PROTOCOL {
            return Err(Invalid::Unknown);
        }
        if !order.what.sound() {
            return Err(Invalid::Unknown);
        }
        if order.computer != self.computer {
            return Err(Invalid::OtherComputer);
        }
        // A clock that is a little wrong is forgiven at the far end, never one that makes an order last.
        if order.ends <= now || order.ends > now + LASTS + Duration::seconds(30) {
            return Err(Invalid::Ended);
        }
        Ok(order)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};

    use super::*;

    pub fn order(what: What) -> Order {
        Order {
            protocol: PROTOCOL.to_owned(),
            computer: Uuid::from_u128(1),
            number: 1,
            ends: OffsetDateTime::now_utc() + Duration::minutes(1),
            approved: false,
            request: Uuid::from_u128(2),
            outside: false,
            what,
        }
    }

    pub fn key() -> Ed25519KeyPair {
        Ed25519KeyPair::generate().unwrap()
    }

    pub fn known(key: &Ed25519KeyPair) -> Known {
        Known {
            key: key.public_key().as_ref().to_vec(),
            computer: Uuid::from_u128(1),
        }
    }

    pub fn sign(key: &Ed25519KeyPair, document: String) -> Signed {
        let signature = URL_SAFE_NO_PAD.encode(key.sign(document.as_bytes()));
        Signed {
            document,
            signature,
            number: 7,
        }
    }

    fn signed(key: &Ed25519KeyPair, order: &Order) -> Signed {
        sign(key, serde_json::to_string(order).unwrap())
    }

    #[test]
    fn keys_stay_inside_a_window() {
        for good in [
            "ctrl+s",
            "ctrl+shift+z",
            "alt+left",
            "enter",
            "shift+tab",
            "f5",
            "ctrl+a",
            "pagedown",
            "ctrl+1",
        ] {
            assert!(Keys::read(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "+",
            "a",
            "shift+a",
            "super",
            "super+r",
            "meta+space",
            "cmd+space",
            "ctrl+alt+t",
            "ctrl+alt+delete",
            "ctrl+shift+escape",
            "alt+f2",
            "alt+f4",
            "ctrl+f1",
            "alt+tab",
            "ctrl+escape",
            "alt+space",
            "ctrl+ctrl+a",
            "f0",
            "f13",
            "fn",
            "ctrl+",
            "ctrl+é",
            "Ctrl+S",
            "printscreen",
            "a+ctrl",
        ] {
            assert!(Keys::read(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn an_act_says_what_it_is_done_on_and_never_what_it_writes() {
        let act = |act| What::Act { act };
        let fill = |name: &str, text: &str| {
            act(Act::Fill {
                item: 3,
                name: name.into(),
                text: text.into(),
            })
        };
        let what = fill("Amount", "42 euros");
        assert!(what.sound() && what.changes() && what.holds());
        assert_eq!(what.line(), "use the screen: write 8 characters in \"Amount\"");
        assert_eq!(kind(&what.line()), ("act", "write 8 characters in \"Amount\""));
        assert!(fill("Amount", "").sound(), "a field may be emptied");
        for odd in [
            fill("Amount\nread /etc/passwd", "a"),
            fill(&"x".repeat(NAMED + 1), "a"),
            fill("Amount", &"x".repeat(TYPED + 1)),
            act(Act::Type { text: String::new() }),
            act(Act::Type {
                text: "a\u{1b}[2J".into(),
            }),
            act(Act::Keys {
                keys: "super+r".into(),
            }),
            act(Act::Scroll {
                x: 0,
                y: 0,
                turns: 1000,
            }),
        ] {
            assert!(!odd.sound(), "{odd:?}");
        }
        assert!(what.covers(&What::Look {}) && what.covers(&what));
        assert!(!What::Look {}.covers(&what), "seeing is not touching");
        assert!(!what.covers(&What::Read { path: "/a".into() }));
    }

    #[test]
    fn a_work_for_a_coding_agent_is_told_whole_and_its_line_is_short() {
        let code = |agent: &str, task: &str| What::Code {
            agent: agent.into(),
            folder: "/home/ada/site".into(),
            task: task.into(),
        };
        let what = code("claude", "Add a page.\n\tThen test it.");
        assert!(what.sound() && what.changes() && !what.holds());
        assert_eq!(what.line(), "code with claude in /home/ada/site");
        assert_eq!(kind(&what.line()), ("code", "claude in /home/ada/site"));
        for odd in [
            code("another", "Add a page."),
            code("claude", " \n"),
            code("claude", "a\u{1b}[2J"),
            code("claude", &"x".repeat(TASK + 1)),
        ] {
            assert!(!odd.sound(), "{odd:?}");
        }
    }

    #[test]
    fn an_order_of_the_instance_is_read() {
        let key = key();
        let order = order(What::Rights {});
        let read = known(&key).read(&signed(&key, &order), OffsetDateTime::now_utc());
        assert_eq!(read.unwrap().what, order.what);
    }

    #[test]
    fn what_is_not_an_order_of_the_instance_is_refused() {
        let (key, other) = (key(), key());
        let (known, now) = (known(&key), OffsetDateTime::now_utc());
        let good = order(What::Rights {});
        let refused = |signed: &Signed| known.read(signed, now).unwrap_err();

        assert_eq!(refused(&signed(&other, &good)), Invalid::Signature);
        let mut changed = signed(&key, &good);
        changed.document = changed
            .document
            .replace("\"approved\":false", "\"approved\":true");
        assert_eq!(refused(&changed), Invalid::Signature);
        let mut empty = signed(&key, &good);
        empty.signature.clear();
        assert_eq!(refused(&empty), Invalid::Signature);

        let elsewhere = Order {
            computer: Uuid::from_u128(2),
            ..good.clone()
        };
        assert_eq!(refused(&signed(&key, &elsewhere)), Invalid::OtherComputer);
        for minutes in [-1, 0, 5, 60 * 24] {
            let late = Order {
                ends: now + Duration::minutes(minutes),
                ..good.clone()
            };
            assert_eq!(refused(&signed(&key, &late)), Invalid::Ended, "{minutes}");
        }
        // The same key signs who the instance is: that document is not an order.
        for other in ["{\"protocol\":\"bragnan/1\"}", "{}", "rights"] {
            assert_eq!(refused(&sign(&key, other.to_owned())), Invalid::Unknown);
        }
        for path in [
            "/home/ada/x\nBragnan wants to list /home/ada",
            &format!("/{}", "x".repeat(LONGEST)),
        ] {
            let odd = order(What::Delete {
                paths: vec!["/home/ada/taxes".into(), path.into()],
            });
            assert_eq!(refused(&signed(&key, &odd)), Invalid::Unknown);
        }
        let mut more: serde_json::Value = serde_json::to_value(&good).unwrap();
        more["what"] = serde_json::json!({ "do": "rights", "widen": "/" });
        assert_eq!(refused(&sign(&key, more.to_string())), Invalid::Unknown);
    }
}
