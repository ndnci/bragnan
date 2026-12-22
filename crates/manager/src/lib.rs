// A punycode sample name, on purpose. cspell:ignore bcher
//! The manager (ADR-0063): what runs when an administrator clicks Update, Back up now or Install.
//!
//! It is a service of its own because it needs the container engine, which the API, the worker and
//! the assistant never get. It knows a closed list of [`Action`]s; each one becomes one fixed
//! command of the install's own `install.sh`, the same script a person would run by hand. No text
//! from a request ever reaches a command line, except a version that is a semantic version and is
//! in the signed release list.

pub mod client;
pub use client::ManagerClient;
pub mod install;
pub mod job;
pub mod server;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Optional parts of an install, turned on and off with a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerComponent)]
pub enum Component {
    /// ClamAV, which checks uploaded files.
    Antivirus,
    /// Speech to text and voices on this server.
    Voice,
    /// Models that run on this server (ADR-0087).
    Models,
    /// The code sandbox; gVisor must already be on the machine.
    Sandbox,
    /// Relaynest, which gives people addresses on the instance's own domain (ADR-0074).
    Relaynest,
    /// SearXNG, the search engine of this server (ADR-0099).
    Search,
    /// signal-cli, the Signal account the assistant speaks as (ADR-0104).
    Signal,
}

impl Component {
    pub const ALL: [Self; 7] = [
        Self::Antivirus,
        Self::Voice,
        Self::Models,
        Self::Sandbox,
        Self::Relaynest,
        Self::Search,
        Self::Signal,
    ];

    /// Its name for `install.sh`, which is also its Compose service and profile.
    pub fn name(self) -> &'static str {
        match self {
            Self::Antivirus => "antivirus",
            Self::Voice => "voice",
            Self::Models => "models",
            Self::Sandbox => "sandbox",
            Self::Relaynest => "relaynest",
            Self::Search => "search",
            Self::Signal => "signal",
        }
    }

    /// Its Compose service that says whether it runs.
    pub fn service(self) -> &'static str {
        match self {
            Self::Relaynest => "relaynest-api",
            other => other.name(),
        }
    }
}

/// Everything the manager can do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[schema(as = ServerAction)]
pub enum Action {
    /// Moves to a newer version of the signed release list, after a backup.
    Update {
        version: String,
    },
    /// Backs up the database, the files and, when backups are encrypted, the vault key.
    Backup,
    Install {
        component: Component,
    },
    Uninstall {
        component: Component,
        /// With the models it downloaded, which are kept otherwise: only for `models`.
        #[serde(default)]
        delete_models: bool,
    },
    /// Makes a verified domain the main one (ADR-0075): `install.sh main-domain`, which writes
    /// `BRAGNAN_PUBLIC_URL` (and Caddy's `BRAGNAN_DOMAIN`) and recreates what uses them. The name
    /// must already be in its stored form ([`bragnan_core::hostname::is_normalized`]).
    MainDomain {
        domain: String,
    },
}

impl Action {
    /// Whether what a request asks for can reach a command line: a version that is a version, a
    /// domain that is a host name, models deleted only with the part that has them.
    pub fn is_well_formed(&self) -> bool {
        match self {
            Self::Update { version } => semver::Version::parse(version).is_ok(),
            Self::MainDomain { domain } => bragnan_core::hostname::is_normalized(domain),
            Self::Uninstall {
                component,
                delete_models,
            } => !delete_models || *component == Component::Models,
            Self::Backup | Self::Install { .. } => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerJobState)]
pub enum State {
    Running,
    Done,
    Failed,
}

/// What a job is doing, or was doing when it stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerJobStep)]
pub enum Step {
    Preparing,
    /// Reading the signed release list and checking the files of the new version.
    Verifying,
    BackingUp,
    Downloading,
    Starting,
    /// The new version did not start: the previous one is coming back.
    GoingBack,
}

/// One job, as kept in the install's `manager` folder.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = ServerJob)]
pub struct Job {
    pub id: uuid::Uuid,
    pub action: Action,
    pub state: State,
    pub step: Step,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub started_at: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub finished_at: Option<time::OffsetDateTime>,
    /// Why it failed, in one line (what the installer said last).
    pub error: Option<String>,
}

/// Where an optional part stands.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = ServerComponentStatus)]
pub struct ComponentStatus {
    pub component: Component,
    pub installed: bool,
    /// Its container runs (and is healthy, when it says so).
    pub running: bool,
}

/// What the manager sees of the machine and the install.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = ServerStatus)]
pub struct Status {
    pub components: Vec<ComponentStatus>,
    /// Memory of the machine, and what is free on the disk of the install, in bytes.
    pub memory_bytes: u64,
    pub memory_available_bytes: u64,
    pub disk_free_bytes: u64,
    /// gVisor is on the machine, so the code sandbox can be installed.
    pub gvisor: bool,
    /// Backups are encrypted, with the vault key inside.
    pub backups_encrypted: bool,
    /// Caddy is in front (the `tls` profile): it gets certificates for the verified domains by
    /// itself (ADR-0075). Absent from managers older than this field.
    #[serde(default)]
    pub tls: bool,
    /// Where the install is on the machine, for the commands to run there. Empty from managers
    /// older than this field.
    #[serde(default)]
    pub folder: String,
    /// That folder belongs to root: its commands need `sudo`.
    #[serde(default)]
    pub folder_of_root: bool,
    /// How many backups are kept (`BACKUP_KEEP`); unknown from managers older than this field.
    #[serde(default)]
    pub backups_kept: Option<u32>,
    /// The job that runs, or the last one.
    pub job: Option<Job>,
}

/// The shortest token accepted between the API and the manager.
pub const MIN_TOKEN: usize = 32;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn relaynest_is_an_optional_part_like_the_others() {
        let action: Action = serde_json::from_str(r#"{"kind":"install","component":"relaynest"}"#).unwrap();
        assert_eq!(
            action,
            Action::Install {
                component: Component::Relaynest
            }
        );
        assert_eq!(Component::Relaynest.name(), "relaynest");
        // Its API is the service whose health says whether it runs.
        assert_eq!(Component::Relaynest.service(), "relaynest-api");
        assert_eq!(Component::Antivirus.service(), "antivirus");
        assert!(Component::ALL.contains(&Component::Relaynest));
        assert!(serde_json::from_str::<Action>(r#"{"kind":"install","component":"mailserver"}"#).is_err());
    }

    #[test]
    fn the_search_engine_is_an_optional_part_like_the_others() {
        let action: Action = serde_json::from_str(r#"{"kind":"install","component":"search"}"#).unwrap();
        assert_eq!(
            action,
            Action::Install {
                component: Component::Search
            }
        );
        assert_eq!(Component::Search.name(), "search");
        assert_eq!(Component::Search.service(), "search");
        assert!(Component::ALL.contains(&Component::Search));
    }

    #[test]
    fn models_are_kept_unless_asked_and_belong_to_their_own_part() {
        let read = |s: &str| serde_json::from_str::<Action>(s).unwrap();
        let kept = read(r#"{"kind":"uninstall","component":"models"}"#);
        assert_eq!(
            kept,
            Action::Uninstall {
                component: Component::Models,
                delete_models: false
            }
        );
        assert!(kept.is_well_formed());
        assert!(read(r#"{"kind":"uninstall","component":"models","delete_models":true}"#).is_well_formed());
        assert!(!read(r#"{"kind":"uninstall","component":"voice","delete_models":true}"#).is_well_formed());
    }

    #[test]
    fn only_a_host_name_becomes_the_main_domain() {
        let main = |d: &str| Action::MainDomain { domain: d.into() }.is_well_formed();
        assert!(main("bragnan.example.org"));
        assert!(main("xn--bcher-kva.example"));
        for bad in [
            "",
            "Bragnan.example.org",
            "bragnan.example.org.",
            "203.0.113.7",
            "*.example.org",
            "example.org --dir /",
            "example.org\nBRAGNAN_MASTER_KEY=x",
            "localhost",
        ] {
            assert!(!main(bad), "{bad:?}");
        }
        let action: Action =
            serde_json::from_str(r#"{"kind":"main_domain","domain":"a.example.org"}"#).unwrap();
        assert!(action.is_well_formed());
        assert!(
            !Action::Update {
                version: "latest".into()
            }
            .is_well_formed()
        );
    }
}
