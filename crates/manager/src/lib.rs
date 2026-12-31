// A punycode sample name, on purpose. cspell:ignore bcher
//! The manager (ADR-0063): what runs when an administrator clicks Update, Back up now or Install.
//!
//! It is a service of its own because it needs the container engine, which the API, the worker and
//! the assistant never get. It knows a closed list of [`Action`]s; each one becomes one fixed
//! command of the install's own `install.sh`, the same script a person would run by hand. No text
//! from a request ever reaches a command line, except a version that is a semantic version and is
//! in the signed release list.

pub mod backups;
pub mod client;
pub use client::ManagerClient;
pub mod disk;
pub use disk::Held;
pub mod install;
pub mod job;
pub mod memory;
pub mod native;
pub use memory::{Service, ServiceMemory};
pub mod proof;
pub mod received;
pub mod server;
#[cfg(target_os = "linux")]
pub mod services;
pub mod terminal;
pub mod usage;
pub use usage::Use;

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
    /// The WireGuard and Tailscale tunnels of the ways out (ADR-0137).
    Tunnels,
}

impl Component {
    pub const ALL: [Self; 8] = [
        Self::Antivirus,
        Self::Voice,
        Self::Models,
        Self::Sandbox,
        Self::Relaynest,
        Self::Search,
        Self::Signal,
        Self::Tunnels,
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
            Self::Tunnels => "tunnels",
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
    /// Puts one of the backups of [`Status::backups`] in place of what is there, which is backed up
    /// first (ADR-0136).
    Restore {
        /// The name of its file, as the list gives it: never a path.
        file: String,
        /// With the version of Bragnan that made it, which a newer one replaced (ADR-0267).
        #[serde(default)]
        with_version: bool,
    },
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
    /// Gives a service another limit of memory, or the one Bragnan gives by itself: `install.sh memory`, which
    /// writes one variable and recreates that service alone (ADR-0133).
    Memory {
        service: Service,
        /// In MB; `null` for the limit Bragnan gives by itself.
        #[serde(default)]
        mb: Option<u32>,
    },
    /// Stops and starts every service of the install, once what is under way has finished.
    Restart,
    /// Restarts the machine itself. Docker starts Bragnan again with it.
    Reboot,
}

impl Action {
    /// Whether what a request asks for can reach a command line: a version that is a version, a
    /// domain that is a host name, a file named as the installer names a backup, models deleted only
    /// with the part that has them, a limit of memory a service can start with.
    pub fn is_well_formed(&self) -> bool {
        match self {
            Self::Update { version } => semver::Version::parse(version).is_ok(),
            Self::MainDomain { domain } => bragnan_core::hostname::is_normalized(domain),
            Self::Restore { file, .. } => backups::made_at(file).is_some(),
            Self::Uninstall {
                component,
                delete_models,
            } => !delete_models || *component == Component::Models,
            Self::Memory { service, mb } => mb.is_none_or(|n| service.accepts(n)),
            Self::Backup | Self::Install { .. } | Self::Restart | Self::Reboot => true,
        }
    }
}

/// Which backups stay, as chosen in Administration. A limit of 0 is no limit, and the last backup
/// always stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = BackupLimits)]
pub struct Keep {
    pub count: u32,
    pub days: u32,
    pub gb: u32,
}

impl Keep {
    /// The limits chosen in Administration, if anyone did.
    pub fn from_config(cfg: &bragnan_core::config::Config) -> Option<Self> {
        cfg.backup_limits.map(|l| Self {
            count: l.count,
            days: l.days,
            gb: l.gb,
        })
    }
}

/// What the API and the worker send: an action, and the limits of the backup it may make.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<Keep>,
}

impl Order {
    /// An action alone is one too: a version before this one sends it, while an update replaces the
    /// manager first.
    pub fn read(body: &[u8]) -> Option<Self> {
        serde_json::from_slice(body).ok().or_else(|| {
            let action = serde_json::from_slice(body).ok()?;
            Some(Self { action, keep: None })
        })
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
    /// Workers end what they have in hand; nothing else starts.
    Finishing,
    BackingUp,
    Downloading,
    /// The database and the files of a backup take the place of the present ones, kept aside.
    Restoring,
    Starting,
    /// The new version, or what was restored, did not start: what was there before is coming back.
    GoingBack,
}

/// One job, as kept in the install's `manager` folder.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = ServerJob)]
pub struct Job {
    pub id: uuid::Uuid,
    pub action: Action,
    /// The limits of the backup it may make, when they were chosen in the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(ignore)]
    pub keep: Option<Keep>,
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
    /// The oldest backups kept, in days, and their total size, in GB; 0 for no limit.
    #[serde(default)]
    pub backups_kept_days: u32,
    #[serde(default)]
    pub backups_kept_gb: u32,
    /// The backups in the install's `backups` folder, newest first. Empty from older managers.
    #[serde(default)]
    pub backups: Vec<backups::BackupFile>,
    /// The manager can restart the machine: not where Docker runs without root. Older managers
    /// cannot either.
    #[serde(default)]
    pub can_reboot: bool,
    /// The memory each service may use. Empty from managers older than this field, which cannot change it.
    #[serde(default)]
    pub memory: Vec<ServiceMemory>,
    /// What runs Bragnan. Unknown from managers older than this field.
    #[serde(default)]
    pub engine: Option<Engine>,
    /// The job that runs, or the last one.
    pub job: Option<Job>,
}

/// What runs Bragnan on its machine (`BRAGNAN_ENGINE`), chosen when it was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerEngine)]
pub enum Engine {
    Docker,
    Podman,
    /// Services of the machine (ADR-0262).
    None,
}

/// The shortest token accepted between the API and the manager.
pub const MIN_TOKEN: usize = 32;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn an_order_is_an_action_with_or_without_the_limits_of_the_backups() {
        let alone = Order::read(br#"{"kind":"update","version":"1.2.3"}"#).unwrap();
        assert_eq!(alone.keep, None);
        let whole = br#"{"action":{"kind":"reboot"},"keep":{"count":3,"days":0,"gb":20}}"#;
        let whole = Order::read(whole).unwrap();
        assert_eq!(
            (whole.action, whole.keep.map(|k| k.gb)),
            (Action::Reboot, Some(20))
        );
        assert!(Order::read(br#"{"kind":"shell","command":"id"}"#).is_none());
    }

    #[test]
    fn a_backup_is_restored_by_the_name_of_its_file_alone() {
        let read = |file: &str| {
            Action::Restore {
                file: file.into(),
                with_version: false,
            }
            .is_well_formed()
        };
        assert!(read("bragnan-20270110T031500Z.tar"));
        for no in [
            "../.env",
            "/etc/passwd",
            "bragnan-20270110T031500Z.tar.sha256",
            "--yes",
            "",
        ] {
            assert!(!read(no), "{no}");
        }
        // A restore asked without saying it keeps the version that runs, as before.
        let asked: Action =
            serde_json::from_str(r#"{"kind":"restore","file":"bragnan-20270110T031500Z.tar"}"#).unwrap();
        assert!(matches!(
            asked,
            Action::Restore {
                with_version: false,
                ..
            }
        ));
    }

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
    fn the_memory_of_a_known_service_is_a_number_it_can_start_with() {
        let read = |s: &str| serde_json::from_str::<Action>(s);
        assert!(
            read(r#"{"kind":"memory","service":"worker","mb":4096}"#)
                .unwrap()
                .is_well_formed()
        );
        assert!(
            read(r#"{"kind":"memory","service":"worker","mb":null}"#)
                .unwrap()
                .is_well_formed()
        );
        assert!(
            !read(r#"{"kind":"memory","service":"worker","mb":64}"#)
                .unwrap()
                .is_well_formed()
        );
        assert!(read(r#"{"kind":"memory","service":"postgres","mb":4096}"#).is_err());
        assert!(read(r#"{"kind":"memory","service":"worker","mb":"4g --dir /"}"#).is_err());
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
