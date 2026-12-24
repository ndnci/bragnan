//! What holds a request, a file or a program back, and what can be done about it (ADR-0142). Everything
//! that refuses or waits because something is full says it with a [`Blocked`]: the app shows it with its
//! buttons, and the assistant is told the same ways. The list is `contracts/blocks.json`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Every place of the code sandbox is taken.
    SandboxPrograms,
    /// Every workshop that may be open is.
    SandboxWorkshops,
    /// The person has as many requests under way as their role allows.
    RequestsAtOnce,
    /// The server works on as much as it does at the same time.
    WorkerFull,
    /// The server suffers: what can wait does (ADR-0127).
    ServerStrained,
    StorageQuota,
    FileSize,
    ServiceUnreachable,
}

impl Kind {
    pub const ALL: [Self; 8] = [
        Self::SandboxPrograms,
        Self::SandboxWorkshops,
        Self::RequestsAtOnce,
        Self::WorkerFull,
        Self::ServerStrained,
        Self::StorageQuota,
        Self::FileSize,
        Self::ServiceUnreachable,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SandboxPrograms => "sandbox_programs",
            Self::SandboxWorkshops => "sandbox_workshops",
            Self::RequestsAtOnce => "requests_at_once",
            Self::WorkerFull => "worker_full",
            Self::ServerStrained => "server_strained",
            Self::StorageQuota => "storage_quota",
            Self::FileSize => "file_size",
            Self::ServiceUnreachable => "service_unreachable",
        }
    }

    pub fn ways(self) -> &'static Ways {
        static NONE: Ways = Ways {
            wait: false,
            free: None,
            raise: None,
            look: None,
            server: false,
            told: false,
        };
        CONTRACT.kinds.get(self.as_str()).unwrap_or(&NONE)
    }
}

/// What can be done about one kind.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ways {
    /// It passes by itself.
    pub wait: bool,
    /// The screen where people make room.
    pub free: Option<String>,
    pub raise: Option<Raise>,
    /// The screen that says more.
    pub look: Option<String>,
    /// A larger server is the last way.
    pub server: bool,
    /// Administrators are told when it happens often.
    pub told: bool,
}

/// The setting of the instance that allows more.
#[derive(Debug, Deserialize)]
pub struct Raise {
    pub setting: String,
    pub field: String,
    /// Where an administrator changes it.
    pub screen: String,
}

#[derive(Debug, Default, Deserialize)]
struct Contract {
    often: u32,
    kinds: BTreeMap<String, Ways>,
    silent: BTreeMap<String, String>,
}

static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contracts/blocks.json")).unwrap_or_default()
});

/// How many times in a day before administrators are told.
pub fn often() -> u32 {
    CONTRACT.often.max(1)
}

/// The settings of the instance that hold nothing back, and why.
pub fn silent(setting: &str) -> Option<&'static str> {
    CONTRACT.silent.get(setting).map(String::as_str)
}

/// Something is held back now, with what is known of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    pub kind: Kind,
    /// How much is used, and how much may be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// What this server could take, when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<u32>,
}

impl Blocked {
    pub const fn new(kind: Kind) -> Self {
        Self {
            kind,
            used: None,
            limit: None,
            recommended: None,
        }
    }

    #[must_use]
    pub const fn at(mut self, used: u32, limit: u32) -> Self {
        self.used = Some(used);
        self.limit = Some(limit);
        self
    }

    #[must_use]
    pub const fn could_take(mut self, recommended: u32) -> Self {
        self.recommended = Some(recommended);
        self
    }

    /// The most the setting can be raised to on this server; none when it has no room for more.
    pub fn room(&self) -> Option<u32> {
        match (self.limit, self.recommended) {
            (Some(limit), Some(r)) if r <= limit => None,
            (_, r) => r,
        }
    }

    /// The setting that allows more, unless the server is known to have no room for it.
    pub fn raise(&self) -> Option<&'static Raise> {
        let full = self.recommended.is_some() && self.room().is_none();
        self.kind.ways().raise.as_ref().filter(|_| !full)
    }

    /// In plain English, for the terminal: what is full, and what whoever runs the server can change.
    pub fn plainly(&self) -> String {
        let count = match (self.used, self.limit) {
            (Some(used), Some(limit)) => format!(" ({used} of {limit})"),
            (None, Some(limit)) => format!(" (at most {limit})"),
            _ => String::new(),
        };
        let what = match self.kind {
            Kind::SandboxPrograms => "Every place to run a program is taken",
            Kind::SandboxWorkshops => "Every workshop that can be open is in use",
            Kind::RequestsAtOnce => "You have as many requests in progress as you can",
            Kind::WorkerFull => "The server works on as many requests as it can",
            Kind::ServerStrained => "The server has more work than it can do right now",
            Kind::StorageQuota => "Your storage is full, in MB",
            Kind::FileSize => "The file is larger than allowed, in MB",
            Kind::ServiceUnreachable => "A part of the server that this needs does not answer",
        };
        let mut said = format!("{what}{count}.");
        if self.kind.ways().wait {
            said.push_str(" It goes on by itself as soon as it can.");
        }
        if let Some(r) = self.raise() {
            said.push_str(&format!(
                " An administrator can change it with `bragnan admin settings {}`",
                r.setting
            ));
            match self.room() {
                Some(n) => said.push_str(&format!(": this server can take {n}.")),
                None => said.push('.'),
            }
        } else if self.kind.ways().raise.is_some() {
            said.push_str(" This server has no room for more.");
        }
        said
    }

    /// For the model: what can be done, in the order to say it. The limits are the person's to change.
    pub fn told(&self) -> String {
        let ways = self.kind.ways();
        let mut out = Vec::new();
        if ways.wait {
            out.push("it passes by itself: try again later in this request, or say so".to_owned());
        }
        if let Some(screen) = &ways.free {
            out.push(format!("the person makes room in [this screen]({screen})"));
        }
        if let Some(r) = self.raise() {
            let to = self.room().map_or_else(
                || "with a value that fits what is needed".to_owned(),
                |n| format!("with at most {n}, what this server can take"),
            );
            out.push(format!(
                "propose the setting `{}` with propose_setting, field `{}`, {to}",
                r.setting, r.field
            ));
        } else if ways.server {
            out.push("this server has no room for more: only a larger one would allow it".to_owned());
        }
        if let Some(screen) = &ways.look {
            out.push(format!("[this screen]({screen}) says more"));
        }
        let mut said = format!(
            "What can be done, for you to say in the person's words: {}.",
            out.join("; ")
        );
        if self.raise().is_some() {
            said.push_str(" Never change a limit yourself.");
        }
        said
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn every_kind_has_its_line_and_a_way_out() {
        assert_eq!(CONTRACT.kinds.len(), Kind::ALL.len());
        for kind in Kind::ALL {
            let ways = CONTRACT.kinds.get(kind.as_str()).unwrap();
            assert!(
                ways.wait || ways.free.is_some() || ways.raise.is_some() || ways.look.is_some(),
                "{kind:?} leaves people with nothing to do"
            );
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                serde_json::Value::from(kind.as_str())
            );
            for screen in ways
                .free
                .iter()
                .chain(&ways.look)
                .chain(ways.raise.as_ref().map(|r| &r.screen))
            {
                assert!(crate::app_links::known(screen), "{screen}");
            }
        }
    }

    #[test]
    fn more_is_only_proposed_when_the_server_has_room() {
        let full = Blocked::new(Kind::SandboxPrograms).at(2, 2);
        let room = full.clone().could_take(4).told();
        assert!(
            room.contains("`sandbox_programs`") && room.contains("at most 4"),
            "{room}"
        );
        let small = full.clone().could_take(2);
        assert!(small.raise().is_none());
        assert!(small.told().contains("larger"), "{}", small.told());
        assert!(small.plainly().contains("(2 of 2)") && small.plainly().contains("no room"));
        // An older sandbox does not say what the server can take.
        assert!(full.told().contains("`runs`"));
    }
}
