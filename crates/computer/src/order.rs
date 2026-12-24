//! An order: what the instance asks of this computer, signed by the key this computer knows it by.

use std::path::{Path, PathBuf};

use aws_lc_rs::signature;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// The first word of each document: a document the instance signed for something else is never an order.
pub const PROTOCOL: &str = "bragnan-computer/1";

/// The longest life of an order. One that says more is refused.
pub const LASTS: Duration = Duration::minutes(2);

/// The largest order: the largest file, and what goes with it.
const LARGEST: usize = 15 * 1024 * 1024;
/// The longest path of an order, and the longest words of a search.
const LONGEST: usize = 4096;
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
    /// A picture of the screen, and the words of its front window.
    Look {},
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
        self.paths().iter().any(|(_, write)| *write)
    }

    /// Whether an acceptance holds for the rest of its request, for a while ([`crate::rights::HOLDS`]): nobody can
    /// answer the same question ten times for one thing.
    pub fn holds(&self) -> bool {
        matches!(self, Self::Look {})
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
            Self::Look {} => "look",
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
            _ => true,
        };
        itself && paths.len() <= 2 * MANY && paths.iter().all(|(p, _)| sound(p))
    }

    /// The paths it touches, and whether it changes them. A program can change all that is around it.
    pub fn paths(&self) -> Vec<(&Path, bool)> {
        match self {
            Self::Rights {} | Self::Look {} => vec![],
            Self::List { path } | Self::Find { path, .. } | Self::Read { path } => vec![(path, false)],
            Self::Write { path, .. } | Self::MakeFolder { path } => vec![(path, true)],
            Self::Delete { paths } => paths.iter().map(|p| (p.as_path(), true)).collect(),
            Self::Move { moves } => moves
                .iter()
                .flat_map(|m| [(m.from.as_path(), true), (m.to.as_path(), true)])
                .collect(),
            Self::Run { folder, .. } => vec![(folder, true)],
        }
    }

    /// One line for the journal: what is done and where, never the content of a file.
    pub fn line(&self) -> String {
        let show = |p: &Path| p.display().to_string();
        match self {
            Self::Rights {} => "rights".to_owned(),
            Self::Look {} => "look at the screen".to_owned(),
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
        }
    }
}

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
    ];
    KINDS
        .iter()
        .find_map(|(begins, kind)| Some((*kind, line.strip_prefix(begins)?)))
        .unwrap_or(match line {
            "stop" => ("stop", ""),
            "start again" => ("start", ""),
            "rights" => ("rights", ""),
            "look at the screen" => ("look", ""),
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
