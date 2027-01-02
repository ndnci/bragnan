//! Typed configuration loaded from environment variables.
//!
//! Every variable is documented in `.env.example`. Missing required values produce explicit errors
//! instead of silent defaults for anything security-relevant.

use std::{fmt, net::SocketAddr, path::PathBuf, str::FromStr};

use crate::platform::{CLAMAV_ADDR, LOCAL_MODELS_URL, SANDBOX_URL, Service, TUNNELS_URL, VOICE_URL};
use crate::proxies::{Network, TrustedProxies};
use crate::redact::Secret;

/// Runtime mode. Fake providers and demo seeding are only allowed in `Demo` and `Test` (ADR-0007).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Production,
    Development,
    Demo,
    Test,
}

impl Mode {
    pub fn allows_fake_providers(self) -> bool {
        matches!(self, Mode::Demo | Mode::Test)
    }
}

impl FromStr for Mode {
    type Err = ConfigError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "production" | "prod" => Ok(Mode::Production),
            "development" | "dev" => Ok(Mode::Development),
            "demo" => Ok(Mode::Demo),
            "test" => Ok(Mode::Test),
            other => Err(ConfigError::Invalid {
                key: "BRAGNAN_MODE",
                reason: format!("unknown mode '{other}' (expected production, development, demo or test)"),
            }),
        }
    }
}

/// How much the assistant does without asking on a new instance, from the most careful (ADR-0097).
pub const INSTALL_MODES: [&str; 3] = ["careful", "free_for_admins", "free"];

/// What one request may use before it stops or waits for the person (ADR-0098).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunLimits {
    /// Calls to the model that decide what to do next.
    pub turns: u32,
    pub actions: u32,
    /// Read and written, its helpers included; what the provider still had of the call before counts for a tenth.
    pub tokens: u64,
    /// Sub-tasks given to helpers, and how many work at the same time.
    pub helpers: u32,
    pub helpers_at_once: u32,
    /// Minutes of work, when that is limited.
    pub minutes: Option<u32>,
}

impl RunLimits {
    /// The most of a quick request (ADR-0286): it answers with what it has then, and never waits there.
    pub const FAST_TURNS: u32 = 8;
    pub const FAST_ACTIONS: u32 = 20;
    pub const FAST_MINUTES: u32 = 3;

    /// Those of a quick request, which never has more than these.
    pub fn fast(self) -> Self {
        Self {
            turns: self.turns.min(Self::FAST_TURNS),
            actions: self.actions.min(Self::FAST_ACTIONS),
            tokens: self.tokens,
            helpers: 0,
            helpers_at_once: self.helpers_at_once,
            minutes: Some(
                self.minutes
                    .map_or(Self::FAST_MINUTES, |m| m.min(Self::FAST_MINUTES)),
            ),
        }
    }
}

/// The limits of the instance: for an ordinary request and for a deep research.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestLimits {
    pub ordinary: RunLimits,
    pub research: RunLimits,
    /// Whether the assistant may turn deep research on by itself.
    pub research_by_agent: bool,
    /// Whether people may choose how much a request thinks (ADR-0170): the assistant proposes it only then.
    pub thinking_choice: bool,
    /// The most times a person may let one request go on by itself at these limits; 0: never (ADR-0223).
    pub go_on_alone: u16,
    /// The tokens of the past and of the work of a request from which their older part is replaced by notes; `None`:
    /// never (ADR-0232).
    pub compact_at: Option<u32>,
}

impl Default for RequestLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl RequestLimits {
    pub const DEFAULT: Self = Self {
        ordinary: RunLimits {
            turns: 12,
            actions: 40,
            tokens: 400_000,
            helpers: 3,
            helpers_at_once: 3,
            minutes: None,
        },
        research: RunLimits {
            turns: 60,
            actions: 300,
            tokens: 4_000_000,
            helpers: 20,
            helpers_at_once: 4,
            minutes: Some(120),
        },
        research_by_agent: true,
        thinking_choice: true,
        go_on_alone: 10,
        compact_at: Some(60_000),
    };

    /// The most helpers that may work side by side in a deep research, whatever the server.
    pub const HELPERS_AT_ONCE: u32 = 50;

    /// How many suit a server: one for each 2 GB of memory, two for each processor at most. An estimate, shown beside
    /// the setting: a helper mostly waits for its model, but its browser and what it reads are on this server.
    pub fn helpers_for(memory_mb: u64, cores: usize) -> u32 {
        // A system reports a little less than the memory sold.
        let by_memory = u32::try_from((memory_mb + 500) / 2000).unwrap_or(u32::MAX);
        let by_cores = u32::try_from(cores.saturating_mul(2)).unwrap_or(u32::MAX);
        by_memory.min(by_cores).clamp(2, 16)
    }

    /// How many times a request may go on by itself.
    pub const GO_ON_TIMES: [u16; 5] = [1, 2, 3, 5, 10];

    /// The limits of a request: those of a deep research when `research`, which never gives less than an ordinary
    /// request has. Its time stays its own: an ordinary request has none.
    pub fn of(&self, research: bool) -> RunLimits {
        let (ordinary, deep) = (self.ordinary, self.research);
        if !research {
            return ordinary;
        }
        RunLimits {
            turns: deep.turns.max(ordinary.turns),
            actions: deep.actions.max(ordinary.actions),
            tokens: deep.tokens.max(ordinary.tokens),
            helpers: deep.helpers.max(ordinary.helpers),
            helpers_at_once: deep.helpers_at_once.max(ordinary.helpers_at_once),
            minutes: deep.minutes,
        }
    }

    fn from_env(get: &impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let d = Self::default();
        let number = |key: &'static str, default: u32, min: u32, max: u32| {
            let n: u32 = parse_or(get, key, default)?;
            if (min..=max).contains(&n) {
                return Ok(n);
            }
            Err(ConfigError::Invalid {
                key,
                reason: format!("must be between {min} and {max}"),
            })
        };
        let thousands = |n: u32| u64::from(n) * 1000;
        let helpers = number("BRAGNAN_REQUEST_HELPERS", d.ordinary.helpers, 0, 50)?;
        Ok(Self {
            ordinary: RunLimits {
                turns: number("BRAGNAN_REQUEST_TURNS", d.ordinary.turns, 4, 200)?,
                actions: number("BRAGNAN_REQUEST_ACTIONS", d.ordinary.actions, 5, 2000)?,
                tokens: thousands(number("BRAGNAN_REQUEST_KTOKENS", 400, 50, 100_000)?),
                helpers,
                helpers_at_once: helpers.clamp(1, 3),
                minutes: None,
            },
            research: RunLimits {
                turns: number("BRAGNAN_RESEARCH_TURNS", d.research.turns, 4, 1000)?,
                actions: number("BRAGNAN_RESEARCH_ACTIONS", d.research.actions, 5, 10_000)?,
                tokens: thousands(number("BRAGNAN_RESEARCH_KTOKENS", 4000, 50, 1_000_000)?),
                helpers: number("BRAGNAN_RESEARCH_HELPERS", d.research.helpers, 0, 200)?,
                helpers_at_once: number(
                    "BRAGNAN_RESEARCH_HELPERS_AT_ONCE",
                    d.research.helpers_at_once,
                    1,
                    Self::HELPERS_AT_ONCE,
                )?,
                minutes: Some(number("BRAGNAN_RESEARCH_MINUTES", 120, 5, 10_080)?),
            },
            // Read with the features: the caller says it.
            thinking_choice: d.thinking_choice,
            research_by_agent: match get("BRAGNAN_RESEARCH_BY_AGENT").as_deref().map(str::trim) {
                None | Some("" | "on") => true,
                Some("off") => false,
                Some(_) => {
                    return Err(ConfigError::Invalid {
                        key: "BRAGNAN_RESEARCH_BY_AGENT",
                        reason: "must be on or off".into(),
                    });
                }
            },
            go_on_alone: match get("BRAGNAN_GO_ON_ALONE").as_deref().map(str::trim) {
                None | Some("") => d.go_on_alone,
                Some("off") => 0,
                Some(times) => times
                    .parse()
                    .ok()
                    .filter(|n| Self::GO_ON_TIMES.contains(n))
                    .ok_or_else(|| ConfigError::Invalid {
                        key: "BRAGNAN_GO_ON_ALONE",
                        reason: "must be off, 1, 2, 3, 5 or 10".into(),
                    })?,
            },
            compact_at: {
                let at = number("BRAGNAN_COMPACT_AT_KTOKENS", 60, 10, 1000)? * 1000;
                match get("BRAGNAN_COMPACTION").as_deref().map(str::trim) {
                    None | Some("" | "on") => Some(at),
                    Some("off") => None,
                    Some(_) => {
                        return Err(ConfigError::Invalid {
                            key: "BRAGNAN_COMPACTION",
                            reason: "must be on or off".into(),
                        });
                    }
                }
            },
        })
    }
}

/// How long private conversations may stay after their last message, in hours: an hour, a day, a week or
/// thirty days.
pub const PRIVATE_HOURS: [u32; 4] = [1, 24, 168, 720];

/// How people reach an instance whose server has no open port (`install.sh way-in`, ADR-0210).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WayIn {
    /// The devices signed in to the Tailscale of whoever runs the server, and nobody else.
    Tailscale,
    /// Tailscale too, opened to anyone who has the address (Funnel).
    TailscalePublic,
    /// A tunnel of their Cloudflare account, on a domain they have there.
    Cloudflare,
}

impl WayIn {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "tailscale" => Some(Self::Tailscale),
            "tailscale-public" => Some(Self::TailscalePublic),
            "cloudflare" => Some(Self::Cloudflare),
            _ => None,
        }
    }

    /// The address is one that Tailscale gives: no other domain can take its place.
    pub fn gives_the_address(self) -> bool {
        self != Self::Cloudflare
    }
}

/// Whether requests are filed under topics by themselves (ADR-0116).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Filing {
    /// Each request joins the topic it is about, or opens one; the person is told and can undo it.
    #[default]
    Auto,
    /// It stays with what is on screen, and the other topic is proposed.
    Propose,
    /// It stays with what is on screen.
    Off,
}

/// What writes down what people say (ADR-0287), for who chose nothing in My Bragnan.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Dictation {
    /// `BRAGNAN_DICTATION`: `device`, `server` or `provider`.
    pub by: DictationBy,
    /// `BRAGNAN_DICTATION_PROVIDER`: a provider shared with everyone.
    pub provider: Option<uuid::Uuid>,
    /// `BRAGNAN_DICTATION_MODEL`: one of its models, or of the voice service; the usual one when empty.
    pub model: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DictationBy {
    /// The browser or the phone of each person.
    #[default]
    Device,
    /// The voice service of the instance.
    Server,
    /// A provider, which is paid.
    Provider,
}

/// Whom a person finds by name when they invite into a shared space they run (ADR-0302). A role with `find_people` or
/// `people` finds everyone, whatever this says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PeopleFound {
    /// Those they invited here, and the members of the spaces they made.
    #[default]
    Invited,
    /// Also the members of every space they are in.
    Spaces,
    Everyone,
    /// Nobody: people are invited by their address.
    Nobody,
}

impl PeopleFound {
    pub const ALL: &'static [&'static str] = &["invited", "spaces", "everyone", "nobody"];

    /// Its name in the settings and for the database.
    pub const fn as_str(self) -> &'static str {
        match self {
            PeopleFound::Invited => "invited",
            PeopleFound::Spaces => "spaces",
            PeopleFound::Everyone => "everyone",
            PeopleFound::Nobody => "nobody",
        }
    }

    fn read(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        Ok(match get("BRAGNAN_PEOPLE_FOUND").as_deref().map(str::trim) {
            None | Some("" | "invited") => PeopleFound::Invited,
            Some("spaces") => PeopleFound::Spaces,
            Some("everyone") => PeopleFound::Everyone,
            Some("nobody") => PeopleFound::Nobody,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_PEOPLE_FOUND",
                    reason: format!("must be one of {}", Self::ALL.join(", ")),
                });
            }
        })
    }
}

impl Dictation {
    pub const BY: &'static [&'static str] = &["device", "server", "provider"];

    fn read(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let text = |key: &str| get(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let by = match text("BRAGNAN_DICTATION").as_deref() {
            None | Some("device") => DictationBy::Device,
            Some("server") => DictationBy::Server,
            Some("provider") => DictationBy::Provider,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_DICTATION",
                    reason: format!("must be one of {}", Self::BY.join(", ")),
                });
            }
        };
        let provider = text("BRAGNAN_DICTATION_PROVIDER")
            .map(|v| v.parse())
            .transpose()
            .map_err(|_| ConfigError::Invalid {
                key: "BRAGNAN_DICTATION_PROVIDER",
                reason: "must be the identifier of a provider".into(),
            })?;
        Ok(Self {
            by,
            provider: provider.filter(|_| by == DictationBy::Provider),
            model: text("BRAGNAN_DICTATION_MODEL").filter(|_| by != DictationBy::Device),
        })
    }
}

impl Filing {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "auto" => Some(Self::Auto),
            "propose" => Some(Self::Propose),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Propose => "propose",
            Self::Off => "off",
        }
    }
}

/// What the assistant does with what it learns from a request (ADR-0095, ADR-0108), from the most
/// careful to the freest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Learning {
    /// It looks back at no request; what it is asked to keep waits for the person.
    Off,
    /// It looks back at the hard ones, and proposes.
    Propose,
    /// What it learned by itself is used at once. What it learned after reading outside content, and
    /// changes to a skill the person wrote, wait for them.
    Apply,
    /// All of it is used at once.
    All,
}

impl Learning {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "off" => Some(Self::Off),
            "propose" => Some(Self::Propose),
            "apply" => Some(Self::Apply),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Propose => "propose",
            Self::Apply => "apply",
            Self::All => "all",
        }
    }
}

/// What the instance says about it (`BRAGNAN_LEARNING`): the same for everyone, or as free with each
/// person as the assistant is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LearningRule {
    /// Applied at once where the assistant asks before acting, everything where it is free.
    #[default]
    ByMode,
    Always(Learning),
}

impl LearningRule {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "mode" => Some(Self::ByMode),
            other => Learning::parse(other).map(Self::Always),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ByMode => "mode",
            Self::Always(learning) => learning.as_str(),
        }
    }

    /// What it gives someone the assistant is free with, or not.
    pub fn with(self, free: bool) -> Learning {
        match self {
            Self::ByMode if free => Learning::All,
            Self::ByMode => Learning::Apply,
            Self::Always(learning) => learning,
        }
    }
}

impl From<Learning> for LearningRule {
    fn from(learning: Learning) -> Self {
        Self::Always(learning)
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Mode::Production => "production",
            Mode::Development => "development",
            Mode::Demo => "demo",
            Mode::Test => "test",
        };
        f.write_str(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Pretty,
    Json,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("missing required configuration variable {0}")]
    Missing(&'static str),
    #[error("invalid value for {key}: {reason}")]
    Invalid { key: &'static str, reason: String },
}

#[derive(Debug, Clone)]
pub struct Config {
    pub mode: Mode,
    pub public_url: String,
    pub bind_addr: SocketAddr,
    pub database_url: Secret<String>,
    pub db_max_connections: u32,
    pub master_key_file: PathBuf,
    pub storage_dir: PathBuf,
    /// Another catalog of memory search models (`BRAGNAN_TEST_EMBEDDING_CATALOG`, a JSON file), so
    /// that tests install tiny files from a local server. Refused outside test mode.
    pub test_embedding_catalog: Option<PathBuf>,
    pub log_format: LogFormat,
    /// Also write logs to daily files in this directory (`BRAGNAN_LOG_DIR`); unset: standard
    /// output only.
    pub log_dir: Option<PathBuf>,
    /// Daily log files kept in `log_dir` (`BRAGNAN_LOG_KEEP_DAYS`); older ones are deleted.
    pub log_keep_days: usize,
    /// Serve Prometheus metrics (`BRAGNAN_METRICS_ENABLED`), on their own listener.
    pub metrics_enabled: bool,
    /// Where metrics are served (`BRAGNAN_METRICS_ADDR`), never on the public listener.
    pub metrics_addr: SocketAddr,
    /// Days model usage is kept call by call before being rolled up into daily totals
    /// (`BRAGNAN_USAGE_DETAIL_DAYS`, at least 62 so monthly budgets always see detailed calls).
    pub usage_detail_days: u32,
    /// How many times a call to a model is made again after a passing failure
    /// (`BRAGNAN_MODEL_RETRIES`, 0 to 10; ADR-0085).
    pub model_retries: u32,
    /// Whether a request goes on with another provider's model once its own are exhausted
    /// (`BRAGNAN_MODEL_FAILOVER`, `on` or `off`; ADR-0085).
    pub model_failover: bool,
    /// The mode the installer was told (`BRAGNAN_INSTALL_MODE`, one of [`INSTALL_MODES`]): already
    /// chosen on the first visit, where it can still be changed (ADR-0097).
    pub install_mode: &'static str,
    /// The science kits the installer was told (`BRAGNAN_INSTALL_KITS`, comma separated; ADR-0100):
    /// asked for once, when the first account is made. The agent knows which exist.
    pub install_kits: Vec<String>,
    /// The installer was told to give memory search its model (`BRAGNAN_INSTALL_MEMORY_SEARCH`, `on` or
    /// `off`): downloaded once, when the first account is made (ADR-0062).
    pub install_memory_search: bool,
    /// The browser the installer was told (`BRAGNAN_INSTALL_BROWSER`, ADR-0153): the setting `browser_engine` starts
    /// from it when the first account is made, and is changed in Administration afterwards.
    pub install_browser: Option<String>,
    /// The browser of helpers it was told (`BRAGNAN_INSTALL_HELPERS_BROWSER`, ADR-0161), the same way for the setting
    /// `helpers_browser`.
    pub install_helpers_browser: Option<String>,
    /// How the installer was told to arrange the home screen (`BRAGNAN_INSTALL_LAYOUT`, ADR-0156): the setting
    /// `home_layout` starts from it when the first account is made, and is changed in Administration afterwards.
    pub install_layout: Option<&'static str>,
    /// The features the installer was told to turn on, or off with a dash (`BRAGNAN_INSTALL_FEATURES`, such as
    /// `browser,-wake_phrase`; ADR-0157): moved once, when the first account is made. One this version does not know
    /// is left out: an instance starts all the same.
    pub install_features: Vec<(String, bool)>,
    /// What the assistant does with what it learns (`BRAGNAN_LEARNING`: `mode`, `off`, `propose`, `apply` or `all`).
    pub learning: LearningRule,
    /// Whether requests are filed under topics by themselves, for who chose nothing.
    pub topics: Filing,
    /// The arrangement of the home screen (`BRAGNAN_HOME_LAYOUT`), for who chose nothing (ADR-0156).
    /// One of `layouts::LAYOUTS`, or one its administrators made (ADR-0259): `made:flow=thread,…`.
    pub home_layout: String,
    /// The colour of the interface (`BRAGNAN_ACCENT`), for who chose nothing (ADR-0258).
    pub accent: &'static str,
    /// The most the memory of one person spends by itself in a day, in hundredths of the currency of the instance
    /// (`BRAGNAN_MEMORY_DAILY`, ADR-0256); 0: no limit.
    pub memory_daily: u32,
    /// Hours a private conversation stays after its last message (ADR-0118).
    pub private_hours: u32,
    /// Whether private conversations have a card among the others (`BRAGNAN_PRIVATE_LISTED`, `on` or `off`):
    /// each person can still hide theirs.
    pub private_listed: bool,
    /// Whom people find by name when they invite (ADR-0302).
    pub people_found: PeopleFound,
    /// Whether people may have their devices listen for a phrase (`BRAGNAN_WAKE_PHRASE`, `on` or `off`).
    pub wake_phrase: bool,
    /// What writes down what people say, for who chose nothing (ADR-0287).
    pub dictation: Dictation,
    /// The features with a switch of their own that are on (`BRAGNAN_FEATURE_*`, `on` or `off`, ADR-0157).
    pub features: crate::features::On,
    /// Whether people may choose how much a request thinks (`BRAGNAN_THINKING_CHOICE`, `on` or `off`).
    pub thinking_choice: bool,
    /// The PeerTube servers whose videos play in an answer (`BRAGNAN_VIDEO_SITES`, comma-separated, ADR-0180).
    pub video_sites: Vec<String>,
    /// What one request may use (`BRAGNAN_REQUEST_*`), and a deep research (`BRAGNAN_RESEARCH_*`).
    pub requests: RequestLimits,
    /// Where to read the signed release manifest (`BRAGNAN_UPDATE_MANIFEST_URL`); `None`: update
    /// checks are off.
    pub updates: Option<UpdateConfig>,
    /// Which new versions install themselves, and when (`BRAGNAN_AUTO_UPDATES`,
    /// `BRAGNAN_AUTO_UPDATE_HOUR`, ADR-0121).
    pub auto_updates: AutoUpdates,
    /// Whether this installation is counted, and where (`BRAGNAN_INSTALL_COUNT`, ADR-0125).
    pub install_count: InstallCount,
    /// Which backups the manager keeps (`BRAGNAN_BACKUP_KEEP`, `…_DAYS`, `…_GB`); `None`: those the
    /// installer was given.
    pub backup_limits: Option<BackupLimits>,
    /// Trust `X-Forwarded-For` (only when the API sits behind a reverse proxy you control).
    pub trust_proxy_headers: bool,
    /// The proxies believed in that header, besides those on the private network: Cloudflare's
    /// (`BRAGNAN_TRUST_CLOUDFLARE`) and one's own (`BRAGNAN_TRUSTED_PROXIES`, comma-separated).
    pub trusted_proxies: TrustedProxies,
    /// Requests per minute that one client address may make to the API; 0 turns the limit off.
    pub api_rate_limit: u32,
    /// Wrong passwords accepted before a wait (`BRAGNAN_SIGN_IN_TRIES`).
    pub sign_in_tries: u32,
    /// How long they count, and the first wait (`BRAGNAN_SIGN_IN_WAIT_MINUTES`); each wait is twice as long as the one before.
    pub sign_in_wait: std::time::Duration,
    /// How long a code is good for other terminals of the server (`BRAGNAN_SERVER_TERMINAL_CODE_MINUTES`); zero for none.
    pub server_terminal_code: std::time::Duration,
    /// The check against robots of the sign-in (`BRAGNAN_ROBOT_CHECK`); `None`: nobody is asked.
    pub robot_check: Option<RobotCheck>,
    /// Lifetime of web sessions.
    pub session_ttl: time::Duration,
    /// How long a paired device (mobile, extension, CLI) may stay unused before it must sign in
    /// again; each token refresh renews it.
    pub device_ttl: time::Duration,
    /// Lifetime of one-time bootstrap tokens.
    pub bootstrap_ttl: time::Duration,
    /// Outgoing mail for notifications; email delivery is off when unset.
    pub smtp: Option<SmtpConfig>,
    /// Contact sent to Web Push services with every request (`mailto:` or `https:` URI, RFC 8292).
    /// Defaults to the public URL when it is a public HTTPS address, else to the project's page.
    pub push_contact: String,
    /// Files: upload limits, quotas, trash and malware scanning.
    pub files: FilesConfig,
    /// Sign-in with an OpenID Connect provider; off when `BRAGNAN_OIDC_ISSUER` is unset.
    pub oidc: Option<OidcConfig>,
    /// Sign-in with a SAML provider (ADR-0208); off without its metadata.
    pub saml: Option<SamlConfig>,
    /// Sign-in with the passwords of an LDAP directory (ADR-0208); off when `BRAGNAN_LDAP_URL` is unset.
    pub ldap: Option<LdapConfig>,
    /// A model provider handed to the instance by its host; off when
    /// `BRAGNAN_MANAGED_PROVIDER_URL` is unset.
    pub managed_provider: Option<ManagedProviderConfig>,
    /// Apps: where their data lives and which publishers are trusted.
    pub apps: AppsConfig,
    /// Origins (`scheme://host:port`) on private networks that live vault imports may read, such
    /// as a 1Password Connect server or `bw serve` (`BRAGNAN_VAULT_IMPORT_PRIVATE`, comma-separated).
    /// Other sources must be public HTTPS addresses.
    pub vault_import_private: Vec<String>,
    /// Mail servers (`host:port`) on private networks that email accounts may use, also without
    /// TLS (`BRAGNAN_MAIL_PRIVATE_HOSTS`, comma-separated). Other servers must be public and use TLS.
    pub mail_private_hosts: Vec<String>,
    /// SSH servers (`host:port`) on private networks that imports over SSH may read from
    /// (`BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS`, comma-separated). Other servers must be public.
    pub import_ssh_private_hosts: Vec<String>,
    /// Origins (`scheme://host:port`) on private networks that MCP servers people add may use,
    /// also over HTTP (`BRAGNAN_MCP_PRIVATE`, comma-separated). Other servers must be public HTTPS.
    pub mcp_private: Vec<String>,
    /// Origins on private networks whose API people may connect, also over HTTP
    /// (`BRAGNAN_API_PRIVATE`, comma-separated): Home Assistant on the same network, for example.
    pub api_private: Vec<String>,
    /// Origins (`scheme://host:port`) on private networks that calendar accounts (CalDAV servers,
    /// ICS links) may use, also over HTTP (`BRAGNAN_CALENDAR_PRIVATE`, comma-separated). Other
    /// addresses must be public HTTPS (ADR-0071).
    pub calendar_private: Vec<String>,
    /// The Google Calendar API (`BRAGNAN_CALENDAR_GOOGLE_API_URL`, default
    /// `https://www.googleapis.com`) and Microsoft Graph (`BRAGNAN_CALENDAR_GRAPH_API_URL`, default
    /// `https://graph.microsoft.com`): overridable for tests and proxies, HTTPS or loopback HTTP
    /// outside production.
    pub calendar_google_api: String,
    pub calendar_graph_api: String,
    /// The Google People API, for contacts (`BRAGNAN_CONTACTS_GOOGLE_API_URL`, default
    /// `https://people.googleapis.com`), under the same rule.
    pub contacts_google_api: String,
    /// Enable Banking, for bank accounts (`BRAGNAN_BANK_ENABLE_API_URL`, default `https://api.enablebanking.com`),
    /// under the same rule.
    pub bank_enable_api: String,
    /// The instance's Telegram bot; off when `BRAGNAN_TELEGRAM_BOT_TOKEN` is unset.
    pub telegram: Option<TelegramConfig>,
    /// WhatsApp through the Cloud API; off when `BRAGNAN_WHATSAPP_PHONE_NUMBER_ID` is unset.
    pub whatsapp: Option<WhatsAppConfig>,
    /// Chat apps of ADR-0102, each off until its token is set.
    pub discord: Option<DiscordConfig>,
    pub slack: Option<SlackConfig>,
    pub mattermost: Option<MattermostConfig>,
    pub rocket_chat: Option<RocketChatConfig>,
    pub zulip: Option<ZulipConfig>,
    pub matrix: Option<MatrixConfig>,
    /// Chat apps of ADR-0103, which call this instance's webhook; each off until it is set up.
    pub teams: Option<TeamsConfig>,
    pub google_chat: Option<GoogleChatConfig>,
    pub messenger: Option<MessengerConfig>,
    pub line: Option<LineConfig>,
    pub viber: Option<ViberConfig>,
    pub sms: Option<SmsConfig>,
    pub signal: Option<SignalConfig>,
    pub irc: Option<IrcConfig>,
    pub xmpp: Option<XmppConfig>,
    pub nextcloud_talk: Option<NextcloudTalkConfig>,
    pub zalo: Option<ZaloConfig>,
    pub feishu: Option<FeishuConfig>,
    pub wecom: Option<WecomConfig>,
    pub dingtalk: Option<DingtalkConfig>,
    pub ntfy: Option<NtfyConfig>,
    pub gotify: Option<GotifyConfig>,
    pub pushover: Option<PushoverConfig>,
    pub notify_webhooks: Option<WebhooksConfig>,
    /// OAuth apps the administrator registered at Google and Microsoft, so that people can sign
    /// in to their email there (C-005). Each is off until its client ID is set.
    pub oauth_google: Option<OAuthAppConfig>,
    pub oauth_microsoft: Option<OAuthAppConfig>,
    /// The OAuth app registered at Dropbox, for personal drives (ADR-0072).
    pub oauth_dropbox: Option<OAuthAppConfig>,
    /// Google Drive sign-ins ask for the whole drive (`BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS=full`,
    /// a restricted scope) instead of only the files Bragnan created or was given (`file`, the
    /// default).
    pub google_drive_full: bool,
    /// Where the drive services' APIs are (ADR-0072).
    pub drive_apis: DriveApis,
    /// The code sandbox controller (X-003, ADR-0025); code tools are off while
    /// `BRAGNAN_SANDBOX_URL` is unset.
    pub sandbox: Option<SandboxConfig>,
    /// The manager (ADR-0063): updates, backups and optional parts from the interface, where the
    /// installer put it (`BRAGNAN_MANAGER_URL`).
    pub manager: Option<ManagerConfig>,
    /// Relaynest, which gives people addresses on the instance's own domain (ADR-0074), when the
    /// installer added it (`BRAGNAN_RELAYNEST_URL`).
    pub relaynest: Option<RelaynestConfig>,
    /// Where DNS records are looked up to check a mail domain (`BRAGNAN_DNS_JSON_URL`, a DNS over
    /// HTTPS JSON endpoint; Cloudflare's by default). Lookups go through the egress guard.
    pub dns_json_url: String,
    /// The page of the hosting account where this instance's domains are managed, when a hosting
    /// service runs it (`BRAGNAN_CLOUD_DOMAINS_URL`, ADR-0075): Administration → Domains then
    /// links there instead of adding domains itself.
    pub cloud_domains_url: Option<String>,
    /// The way in the installer opened without a port (`BRAGNAN_WAY_IN`, written by `install.sh way-in`),
    /// for Administration → Domains to say it.
    pub way_in: Option<WayIn>,
    /// The page of the hosting account where the owner finds what they pay for, when a hosting service
    /// runs this instance (`BRAGNAN_CLOUD_ACCOUNT_URL`, ADR-0148): the menu of the owner then has a line
    /// that leads there, and signing in offers the hosting account first.
    pub cloud_account_url: Option<String>,
    /// Where the subscription of the owner is read (`BRAGNAN_CLOUD_SUBSCRIPTION_URL`, ADR-0148), when the
    /// hosting service tells it.
    pub cloud_subscription: Option<CloudSubscriptionConfig>,
    /// Backups are made by whoever hosts this instance (`BRAGNAN_BACKUPS_BY_HOST`): Health does
    /// not ask for any.
    pub backups_by_host: bool,
    /// The self-hosting platform this instance was deployed on, when it runs on one (ADR-0064).
    pub platform: Option<crate::platform::Installation>,
    /// The voice service, when configured (`BRAGNAN_VOICE_URL`).
    pub voice: Option<VoiceConfig>,
    /// The tunnels of the ways out, when configured (`BRAGNAN_TUNNELS_URL`).
    pub tunnels: Option<TunnelsConfig>,
    /// The models that run on this server, when that part is installed (`BRAGNAN_LOCAL_MODELS_URL`).
    pub local_models: Option<LocalModelsConfig>,
    /// Notifications to the mobile app through Expo's push service (MO-001, ADR-0033); off unless
    /// `BRAGNAN_MOBILE_PUSH=expo`.
    pub mobile_push: Option<MobilePushConfig>,
    /// Where the services of subscriptions people already pay for are (ADR-0070).
    pub subscriptions: SubscriptionsConfig,
    /// Search on the web and in scientific papers for the assistant (ADR-0099).
    pub research_sources: ResearchSourcesConfig,
    /// The services that train a small model on examples (ADR-0114, level 2); none unless set up.
    pub teaching: TeachingConfig,
    /// Where what each request did is sent, for a tracking tool (ADR-0207); nowhere unless set up.
    pub traces: Option<TracesConfig>,
    pub github: GithubConfig,
    /// Every card issuer at one stand-in, `{url}/{issuer}` (`BRAGNAN_CARD_ISSUERS_URL`, ADR-0079):
    /// tests and local trials only, refused in production.
    pub card_issuers_url: Option<String>,
}

/// GitHub (ADR-0078). Always the real one in production; tests may move it to a stand-in (HTTPS, or
/// HTTP on loopback).
#[derive(Debug, Clone)]
pub struct GithubConfig {
    /// The website: app registration, installation and sign-in (`BRAGNAN_GITHUB_URL`).
    pub url: String,
    /// The REST API (`BRAGNAN_GITHUB_API_URL`).
    pub api_url: String,
}

pub const GITHUB_URL: &str = "https://github.com";
pub const GITHUB_API_URL: &str = "https://api.github.com";

/// The services behind "use a subscription you already have" (ADR-0070). Always the real ones in
/// production; tests and local stand-ins may move them elsewhere (HTTPS, or HTTP on loopback).
#[derive(Debug, Clone)]
pub struct SubscriptionsConfig {
    /// OpenAI's sign-in, the issuer of its ID tokens (`BRAGNAN_CHATGPT_ISSUER`, default
    /// `https://auth.openai.com`).
    pub chatgpt_issuer: String,
    /// OpenAI's API, where a ChatGPT plan answers (`BRAGNAN_CHATGPT_API_URL`, default
    /// `https://api.openai.com/v1`).
    pub chatgpt_api_url: String,
    /// OpenRouter (`BRAGNAN_OPENROUTER_URL`, default `https://openrouter.ai`): its sign-in page is
    /// `/auth`, its API `/api/v1`.
    pub openrouter_url: String,
}

/// OpenAI's sign-in.
pub const CHATGPT_ISSUER: &str = "https://auth.openai.com";
/// OpenAI's API, also the `resource` a ChatGPT sign-in asks for.
pub const CHATGPT_API_URL: &str = "https://api.openai.com/v1";
pub const OPENROUTER_URL: &str = "https://openrouter.ai";

/// Expo's push service relays notifications to paired phones (through Apple and Google). They carry
/// no content: a generic line and identifiers, never the notification's title or text.
#[derive(Debug, Clone)]
pub struct MobilePushConfig {
    /// `BRAGNAN_MOBILE_PUSH_URL` (default Expo's send endpoint; HTTPS, or loopback outside
    /// production for tests).
    pub url: String,
    /// `BRAGNAN_EXPO_ACCESS_TOKEN` or `_FILE`, when the Expo project requires one for sending.
    pub access_token: Option<Secret<String>>,
}

/// A service that searches the web (ADR-0099).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchService {
    /// SearXNG, on this server (the `search` part) or elsewhere: no key, nothing to pay.
    Searxng,
    Brave,
    Tavily,
    Exa,
    Kagi,
    Firecrawl,
    Perplexity,
    /// The results of Google.
    Serper,
}

impl SearchService {
    pub const ALL: [Self; 8] = [
        Self::Searxng,
        Self::Brave,
        Self::Tavily,
        Self::Exa,
        Self::Kagi,
        Self::Firecrawl,
        Self::Perplexity,
        Self::Serper,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Searxng => "searxng",
            Self::Brave => "brave",
            Self::Tavily => "tavily",
            Self::Exa => "exa",
            Self::Kagi => "kagi",
            Self::Firecrawl => "firecrawl",
            Self::Perplexity => "perplexity",
            Self::Serper => "serper",
        }
    }

    /// Its name for people.
    pub fn title(self) -> &'static str {
        match self {
            Self::Searxng => "SearXNG",
            Self::Brave => "Brave",
            Self::Tavily => "Tavily",
            Self::Exa => "Exa",
            Self::Kagi => "Kagi",
            Self::Firecrawl => "Firecrawl",
            Self::Perplexity => "Perplexity",
            Self::Serper => "Serper",
        }
    }

    /// Its address, from its documentation (checked 2026-12-20, the last three 2026-12-22).
    pub fn endpoint(self) -> &'static str {
        match self {
            Self::Searxng => "",
            Self::Brave => "https://api.search.brave.com/res/v1/web/search",
            Self::Tavily => "https://api.tavily.com/search",
            Self::Exa => "https://api.exa.ai/search",
            Self::Kagi => "https://kagi.com/api/v1/search",
            Self::Firecrawl => "https://api.firecrawl.dev/v2/search",
            Self::Perplexity => "https://api.perplexity.ai/search",
            Self::Serper => "https://google.serper.dev/search",
        }
    }
}

/// Where small models are trained on examples (ADR-0114, level 2).
#[derive(Debug, Clone, Default)]
pub struct TeachingConfig {
    pub together: Option<TogetherConfig>,
    /// A LocalAI with a graphics card and its add-ons on: never the one of this server.
    pub localai: Option<TuningServerConfig>,
}

impl TeachingConfig {
    pub fn any(&self) -> bool {
        self.together.is_some() || self.localai.is_some()
    }
}

/// Together AI, on the account of whoever runs the instance.
#[derive(Debug, Clone)]
pub struct TogetherConfig {
    /// `https://api.together.ai`; only tests may move it (`BRAGNAN_TOGETHER_URL`).
    pub url: String,
    /// `BRAGNAN_TOGETHER_API_KEY` or `_FILE`.
    pub api_key: Secret<String>,
    /// `BRAGNAN_TOGETHER_MONTHLY_USD`: what everyone's trainings may cost together over thirty days.
    pub monthly_usd: u32,
}

#[derive(Debug, Clone)]
pub struct TuningServerConfig {
    /// `BRAGNAN_TUNING_LOCALAI_URL`.
    pub url: String,
    /// `BRAGNAN_TUNING_LOCALAI_KEY` or `_FILE`, when that server asks for one.
    pub api_key: Option<Secret<String>>,
}

/// A tool that follows what the requests do (ADR-0207).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TracesService {
    Langfuse,
    /// Anything that takes OpenTelemetry traces over HTTP.
    Otlp,
}

#[derive(Debug, Clone)]
pub struct TracesConfig {
    pub service: TracesService,
    /// The whole address, made from `BRAGNAN_TRACES_URL`.
    pub endpoint: String,
    /// What opens it, and what else the tool asks for.
    pub headers: Vec<(String, Secret<String>)>,
}

/// Where the assistant searches (ADR-0099).
#[derive(Debug, Clone, Default)]
pub struct ResearchSourcesConfig {
    /// `BRAGNAN_WEB_SEARCH`: off unless set, and only when what it needs is there.
    pub web: Option<WebSearchConfig>,
    /// `BRAGNAN_PAPERS=off` turns the search in scientific papers off; on by default, as it needs
    /// no key.
    pub papers: bool,
    /// `BRAGNAN_PAPERS_CONTACT`: the address the scientific sources ask callers to give, to reach
    /// them before blocking them (the "polite pool" of Crossref and OpenAlex).
    pub papers_contact: Option<String>,
    /// `BRAGNAN_OPENALEX_API_KEY` or `_FILE`: without it, OpenAlex allows about a hundred searches a
    /// day for each address of the server.
    pub openalex_key: Option<Secret<String>>,
    /// `BRAGNAN_SEMANTIC_SCHOLAR_API_KEY` or `_FILE`: without it, Semantic Scholar often refuses.
    pub semantic_scholar_key: Option<Secret<String>>,
    /// Every scientific source at one stand-in, `{url}/{source}` (`BRAGNAN_PAPERS_URL`): tests only,
    /// refused in production.
    pub papers_url: Option<String>,
    /// `BRAGNAN_PLACES_URL`: a Photon server of the administrator's own, on their network or not, where places are
    /// looked for (ADR-0280). The public one otherwise.
    pub places_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WebSearchConfig {
    pub service: SearchService,
    /// Where it answers: for SearXNG, `BRAGNAN_SEARXNG_URL`, or else the search part of this server
    /// (`BRAGNAN_SEARCH_URL`, written by the installer); a private address is allowed, an
    /// administrator set it. The service's own address otherwise, which only tests move
    /// (`BRAGNAN_WEB_SEARCH_URL`).
    pub url: String,
    /// `BRAGNAN_WEB_SEARCH_API_KEY` or `_FILE`, for the services that need one.
    pub api_key: Option<Secret<String>>,
    /// What the search part of this server signs in with when a search goes out by a way out (ADR-0137):
    /// `BRAGNAN_SEARXNG_SECRET`, written by the installer. `None` for a SearXNG somewhere else, which goes out by
    /// itself.
    pub away: Option<Secret<String>>,
    /// Where the search part of this server reaches Bragnan for such a search: `BRAGNAN_SEARCH_RELAY_ADDR`. Every
    /// address of a container, and one address of the machine without containers (ADR-0262).
    pub away_at: std::net::Ipv4Addr,
}

/// Expo's endpoint for sending push notifications.
pub const EXPO_PUSH_URL: &str = "https://exp.host/--/api/v2/push/send";

/// The manager (ADR-0063), a service beside the server; plain HTTP is accepted on the internal
/// network.
#[derive(Debug, Clone)]
pub struct ManagerConfig {
    /// `BRAGNAN_MANAGER_URL`, for example `http://manager:8097`.
    pub url: String,
    /// Shared with the manager (`BRAGNAN_MANAGER_TOKEN` or `_FILE`, at least 32 characters).
    pub token: Secret<String>,
}

/// Relaynest (ADR-0074), a service beside the server on the internal network, driven through its
/// API with the token the installer gave it.
#[derive(Debug, Clone)]
pub struct RelaynestConfig {
    /// `BRAGNAN_RELAYNEST_URL`, for example `http://relaynest-api:3333`.
    pub url: String,
    /// Relaynest's API token (`BRAGNAN_RELAYNEST_TOKEN` or `_FILE`).
    pub token: Secret<String>,
}

/// The subscription of a hosted instance, read at the service that hosts it (ADR-0148).
#[derive(Debug, Clone)]
pub struct CloudSubscriptionConfig {
    /// `BRAGNAN_CLOUD_SUBSCRIPTION_URL`: answers `contracts/cloud/v1/subscription.schema.json`.
    pub url: String,
    /// The key of this instance, which only reads (`BRAGNAN_CLOUD_SUBSCRIPTION_KEY` or `_FILE`).
    pub key: Secret<String>,
}

/// Cloudflare's DNS over HTTPS endpoint, which answers in JSON.
pub const DNS_JSON_URL: &str = "https://cloudflare-dns.com/dns-query";

/// Where the worker asks for code runs. The controller is a separate service, usually on the
/// internal network; plain HTTP is accepted for that reason.
#[derive(Debug, Clone)]
pub struct SandboxConfig {
    /// Base URL of the controller (`BRAGNAN_SANDBOX_URL`, for example `http://sandbox:8095`).
    pub url: String,
    /// Shared with the controller (`BRAGNAN_SANDBOX_TOKEN` or `_FILE`, at least 32 characters).
    pub token: Secret<String>,
    /// Other machines that run programs and browsers (`BRAGNAN_SANDBOX_MACHINES` or `_FILE`, ADR-0209). Without a
    /// controller of its own, the instance uses the first one for everything.
    pub machines: Vec<crate::sandbox_machines::Machine>,
    /// The controller is the first of `machines`: `url` and `token` are its own.
    pub elsewhere: bool,
    /// Offer runs with internet access (`BRAGNAN_SANDBOX_INTERNET`, default off); the controller
    /// must allow some destinations (`BRAGNAN_SANDBOX_EGRESS_ALLOW`).
    pub internet: bool,
    /// Offer the browser tools (`BRAGNAN_SANDBOX_BROWSER`, default off, ADR-0028): the controller
    /// needs `BRAGNAN_SANDBOX_BROWSER_IMAGE`, and pages are reached through its egress proxy, so
    /// `BRAGNAN_SANDBOX_INTERNET` must be on too.
    pub browser: bool,
    /// Which browser (`BRAGNAN_SANDBOX_BROWSER_ENGINE`, ADR-0153): one of [`crate::browser_engines::CHOICES`].
    pub browser_engine: String,
    /// Which one the helpers of a request have (`BRAGNAN_SANDBOX_HELPERS_BROWSER`, ADR-0161): one of
    /// [`crate::browser_engines::FOR_HELPERS`].
    pub helpers_browser: String,
    /// Where somebody's own browser is, for the choice `own` (`BRAGNAN_SANDBOX_OWN_BROWSER` or `_FILE`, ADR-0154).
    pub own_browser: Option<Secret<String>>,
    /// Leave out the marks of a program that drives a browser, for those that can
    /// (`BRAGNAN_SANDBOX_BROWSER_CAMOUFLAGE`, default off, ADR-0155).
    pub browser_camouflage: bool,
    /// Offer the app writing tools (`BRAGNAN_SANDBOX_APP_BUILDS`, default off, ADR-0032): the
    /// controller needs `BRAGNAN_SANDBOX_BUILD_IMAGE` to compile and test apps.
    pub app_builds: bool,
    /// Offer the workshop (`BRAGNAN_SANDBOX_WORKSHOP`, default off, ADR-0090): the controller needs
    /// `BRAGNAN_SANDBOX_WORKSHOP_IMAGE` and gVisor.
    pub workshop: bool,
    /// The limits set for the controller ([`crate::sandbox_limits`], ADR-0133): the worker brings them to it.
    /// Those left out follow the server.
    pub limits: crate::sandbox_limits::Values,
}

/// The voice service (VO-001, ADR-0031): speech to text and text to speech on the instance's own
/// machine (whisper.cpp and Piper), usually on the internal network; plain HTTP is accepted for
/// that reason.
#[derive(Debug, Clone)]
pub struct VoiceConfig {
    /// Base URL of the service (`BRAGNAN_VOICE_URL`, for example `http://voice:8096`).
    pub url: String,
    /// Shared with the service (`BRAGNAN_VOICE_TOKEN` or `_FILE`, at least 32 characters).
    pub token: Secret<String>,
}

/// The service that keeps the tunnels of the ways out open (ADR-0137), on the internal network.
#[derive(Debug, Clone)]
pub struct TunnelsConfig {
    /// Base URL of the service (`BRAGNAN_TUNNELS_URL`, for example `http://tunnels:8098`).
    pub url: String,
    /// Shared with the service (`BRAGNAN_TUNNELS_TOKEN` or `_FILE`, at least 32 characters).
    pub token: Secret<String>,
}

/// The service that runs models on this server (LocalAI, ADR-0087), on the internal network.
#[derive(Debug, Clone)]
pub struct LocalModelsConfig {
    /// Base URL of the service (`BRAGNAN_LOCAL_MODELS_URL`, for example `http://models:8080`).
    pub url: String,
    /// Shared with the service (`BRAGNAN_LOCAL_MODELS_TOKEN` or `_FILE`, at least 32 characters).
    pub token: Secret<String>,
    /// The most memory its container may use (`BRAGNAN_LOCAL_MODELS_MEMORY`), as Compose sets it:
    /// the service itself only sees the memory of the machine.
    pub memory_mb: Option<u64>,
}

/// An OAuth app registered at a provider (C-005, ADR-0024): confidential web client, authorization
/// code flow with PKCE. Redirect URI to register: `BRAGNAN_PUBLIC_URL/api/v1/oauth/callback`.
#[derive(Debug, Clone)]
pub struct OAuthAppConfig {
    /// `BRAGNAN_OAUTH_<PROVIDER>_CLIENT_ID`.
    pub client_id: String,
    /// `BRAGNAN_OAUTH_<PROVIDER>_CLIENT_SECRET` or `_FILE`.
    pub client_secret: Secret<String>,
    /// The provider's endpoints; the defaults are the provider's own, overridable for tests and
    /// proxies (`BRAGNAN_OAUTH_<PROVIDER>_AUTH_URL`, `_TOKEN_URL`, `_REVOKE_URL`). HTTPS, or HTTP on
    /// loopback outside production.
    pub auth_url: String,
    pub token_url: String,
    pub revoke_url: Option<String>,
}

/// The addresses of the drive services' APIs (ADR-0072). The defaults are the services' own;
/// `BRAGNAN_DRIVES_<SERVICE>_URL` overrides one for tests and proxies (HTTPS, or HTTP on loopback
/// outside production).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveApis {
    /// `https://www.googleapis.com` (`/drive/v3`, `/upload/drive/v3`).
    pub google: String,
    /// `https://graph.microsoft.com/v1.0`.
    pub microsoft: String,
    /// `https://api.dropboxapi.com`.
    pub dropbox: String,
    /// `https://content.dropboxapi.com` (downloads and uploads).
    pub dropbox_content: String,
}

impl Default for DriveApis {
    fn default() -> Self {
        Self {
            google: "https://www.googleapis.com".into(),
            microsoft: "https://graph.microsoft.com/v1.0".into(),
            dropbox: "https://api.dropboxapi.com".into(),
            dropbox_content: "https://content.dropboxapi.com".into(),
        }
    }
}

/// The instance's Telegram bot (C-002, ADR-0022).
#[derive(Debug, Clone)]
pub struct TelegramConfig {
    /// From BotFather (`BRAGNAN_TELEGRAM_BOT_TOKEN` or `_FILE`).
    pub token: Secret<String>,
    /// When set, Telegram calls `BRAGNAN_PUBLIC_URL/api/v1/channels/telegram/webhook` with this
    /// secret; otherwise the worker asks Telegram for updates (long polling), which also works
    /// behind NAT.
    pub webhook_secret: Option<Secret<String>>,
    /// People may open topics in their private chat with the bot, each a conversation of its own
    /// (`BRAGNAN_TELEGRAM_TOPICS`); absent: as it was set with BotFather.
    pub topics: Option<bool>,
    /// Bot API base URL (`BRAGNAN_TELEGRAM_API_URL`, default `https://api.telegram.org`).
    pub api_url: String,
}

/// WhatsApp Business through Meta's Cloud API (C-002, ADR-0022). Messages arrive by webhook only.
#[derive(Debug, Clone)]
pub struct WhatsAppConfig {
    pub phone_number_id: String,
    /// A system user access token (`BRAGNAN_WHATSAPP_ACCESS_TOKEN` or `_FILE`).
    pub access_token: Secret<String>,
    /// Signs webhook calls (`X-Hub-Signature-256`; `BRAGNAN_WHATSAPP_APP_SECRET` or `_FILE`).
    pub app_secret: Secret<String>,
    /// Answers Meta's webhook verification (`BRAGNAN_WHATSAPP_VERIFY_TOKEN`).
    pub verify_token: Secret<String>,
    /// The business number shown to people, digits only (`BRAGNAN_WHATSAPP_NUMBER`).
    pub number: Option<String>,
    /// Approved message template for notifications outside the 24-hour window, `name:language`
    /// with one body parameter (`BRAGNAN_WHATSAPP_TEMPLATE`).
    pub template: Option<(String, String)>,
    /// Graph API base URL (`BRAGNAN_WHATSAPP_API_URL`, default `https://graph.facebook.com/v23.0`).
    pub api_url: String,
}

/// A Discord bot (ADR-0102): what people write to it arrives over Discord's Gateway.
#[derive(Debug, Clone)]
pub struct DiscordConfig {
    /// The bot's token, from the Developer Portal (`BRAGNAN_DISCORD_BOT_TOKEN` or `_FILE`).
    pub token: Secret<String>,
    /// API base URL (`BRAGNAN_DISCORD_API_URL`, default `https://discord.com/api/v10`).
    pub api_url: String,
}

/// A Slack app in Socket Mode (ADR-0102): events arrive over a connection the worker opens.
#[derive(Debug, Clone)]
pub struct SlackConfig {
    /// `xoxb-…` (`BRAGNAN_SLACK_BOT_TOKEN` or `_FILE`).
    pub bot_token: Secret<String>,
    /// `xapp-…`, with `connections:write` (`BRAGNAN_SLACK_APP_TOKEN` or `_FILE`).
    pub app_token: Secret<String>,
    /// Web API base URL (`BRAGNAN_SLACK_API_URL`, default `https://slack.com/api`).
    pub api_url: String,
}

/// A Mattermost bot account (ADR-0102).
#[derive(Debug, Clone)]
pub struct MattermostConfig {
    /// The server (`BRAGNAN_MATTERMOST_URL`).
    pub server_url: String,
    /// The bot's access token (`BRAGNAN_MATTERMOST_BOT_TOKEN` or `_FILE`).
    pub token: Secret<String>,
}

/// A Rocket.Chat user with the bot role (ADR-0102).
#[derive(Debug, Clone)]
pub struct RocketChatConfig {
    /// The server (`BRAGNAN_ROCKETCHAT_URL`).
    pub server_url: String,
    /// The bot user's id (`BRAGNAN_ROCKETCHAT_USER_ID`).
    pub user_id: String,
    /// Its personal access token (`BRAGNAN_ROCKETCHAT_TOKEN` or `_FILE`).
    pub token: Secret<String>,
}

/// A Zulip bot (ADR-0102).
#[derive(Debug, Clone)]
pub struct ZulipConfig {
    /// The organization's address (`BRAGNAN_ZULIP_URL`).
    pub server_url: String,
    /// The bot's email address (`BRAGNAN_ZULIP_BOT_EMAIL`).
    pub email: String,
    /// Its API key (`BRAGNAN_ZULIP_API_KEY` or `_FILE`).
    pub api_key: Secret<String>,
}

/// A Matrix account for the assistant (ADR-0102): unencrypted direct messages only.
#[derive(Debug, Clone)]
pub struct MatrixConfig {
    /// The homeserver's client API (`BRAGNAN_MATRIX_HOMESERVER_URL`).
    pub homeserver_url: String,
    /// The account's access token (`BRAGNAN_MATRIX_ACCESS_TOKEN` or `_FILE`).
    pub access_token: Secret<String>,
}

/// A Microsoft Teams bot (ADR-0103), registered in the organization's own Microsoft Entra
/// tenant. Teams calls the webhook with a token signed by the Bot Framework.
#[derive(Debug, Clone)]
pub struct TeamsConfig {
    /// The bot's Microsoft app id (`BRAGNAN_TEAMS_APP_ID`).
    pub app_id: String,
    /// The app's client secret (`BRAGNAN_TEAMS_APP_PASSWORD` or `_FILE`).
    pub app_password: Secret<String>,
    /// The organization's tenant id (`BRAGNAN_TEAMS_TENANT_ID`); messages from other
    /// organizations are refused.
    pub tenant_id: String,
    /// Where tokens are asked for (`BRAGNAN_TEAMS_LOGIN_URL`, tests only; default
    /// `https://login.microsoftonline.com`).
    pub login_url: String,
    /// The Bot Framework's OpenID configuration, which names its signing keys
    /// (`BRAGNAN_TEAMS_OPENID_URL`, tests only).
    pub openid_url: String,
}

/// A Google Chat app (ADR-0103), with an HTTP endpoint whose authentication audience is its URL.
#[derive(Debug, Clone)]
pub struct GoogleChatConfig {
    /// The JSON key of the app's service account (`BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT` or
    /// `_FILE`).
    pub service_account: Secret<String>,
    /// The account's address, read from the key.
    pub client_email: String,
    /// Chat API base URL (`BRAGNAN_GOOGLE_CHAT_API_URL`, tests only; default
    /// `https://chat.googleapis.com`).
    pub api_url: String,
    /// Where the service account asks for tokens (`BRAGNAN_GOOGLE_CHAT_TOKEN_URL`, tests only).
    pub token_url: String,
    /// Google's signing keys (`BRAGNAN_GOOGLE_CHAT_CERTS_URL`, tests only).
    pub certs_url: String,
}

/// A Facebook Page that people message on Messenger (ADR-0103), through a Meta app.
#[derive(Debug, Clone)]
pub struct MessengerConfig {
    /// `BRAGNAN_MESSENGER_PAGE_ID`.
    pub page_id: String,
    /// A Page access token (`BRAGNAN_MESSENGER_PAGE_TOKEN` or `_FILE`).
    pub page_token: Secret<String>,
    /// Signs webhook calls (`BRAGNAN_MESSENGER_APP_SECRET` or `_FILE`).
    pub app_secret: Secret<String>,
    /// Answers Meta's webhook verification (`BRAGNAN_MESSENGER_VERIFY_TOKEN` or `_FILE`).
    pub verify_token: Secret<String>,
    /// Graph API base URL (`BRAGNAN_MESSENGER_API_URL`, default `https://graph.facebook.com/v23.0`).
    pub api_url: String,
}

/// A LINE Official Account with the Messaging API (ADR-0103).
#[derive(Debug, Clone)]
pub struct LineConfig {
    /// Signs webhook calls (`BRAGNAN_LINE_CHANNEL_SECRET` or `_FILE`).
    pub channel_secret: Secret<String>,
    /// A long-lived channel access token (`BRAGNAN_LINE_CHANNEL_TOKEN` or `_FILE`).
    pub channel_token: Secret<String>,
    /// API base URL (`BRAGNAN_LINE_API_URL`, default `https://api.line.me`).
    pub api_url: String,
}

/// A Viber bot (ADR-0103).
#[derive(Debug, Clone)]
pub struct ViberConfig {
    /// The bot's token, which also signs webhook calls (`BRAGNAN_VIBER_TOKEN` or `_FILE`).
    pub token: Secret<String>,
    /// API base URL (`BRAGNAN_VIBER_API_URL`, default `https://chatapi.viber.com/pa`).
    pub api_url: String,
}

/// Text messages through Twilio (ADR-0103).
#[derive(Debug, Clone)]
pub struct SmsConfig {
    /// `AC…` (`BRAGNAN_TWILIO_ACCOUNT_SID`).
    pub account_sid: String,
    /// Signs webhook calls and authenticates requests (`BRAGNAN_TWILIO_AUTH_TOKEN` or `_FILE`).
    pub auth_token: Secret<String>,
    /// The number messages come from, `+` and digits, or a Messaging Service (`MG…`)
    /// (`BRAGNAN_TWILIO_FROM`).
    pub from: String,
    /// API base URL (`BRAGNAN_TWILIO_API_URL`, default `https://api.twilio.com`).
    pub api_url: String,
}

/// Signal through a signal-cli daemon beside the server (ADR-0104). The daemon has no
/// authentication: it stays on the internal network.
#[derive(Debug, Clone)]
pub struct SignalConfig {
    /// The daemon's address, `http://signal:8080` (`BRAGNAN_SIGNAL_URL`).
    pub url: String,
    /// The number of the account it speaks as, `+` and digits (`BRAGNAN_SIGNAL_ACCOUNT`).
    pub account: String,
}

/// An IRC network (ADR-0104): the bot signs in to its services account (SASL); people are known by
/// theirs.
#[derive(Debug, Clone)]
pub struct IrcConfig {
    /// The server's name (`BRAGNAN_IRC_SERVER`, such as `irc.libera.chat`).
    pub server: String,
    /// `BRAGNAN_IRC_PORT`, 6697 by default.
    pub port: u16,
    /// TLS, always but with a local test server (`BRAGNAN_IRC_TLS=false`, outside production).
    pub tls: bool,
    /// The bot's nickname (`BRAGNAN_IRC_NICK`).
    pub nick: String,
    /// Its services account, the nickname when unset (`BRAGNAN_IRC_ACCOUNT`).
    pub account: String,
    /// `BRAGNAN_IRC_PASSWORD` or `_FILE`.
    pub password: Secret<String>,
    /// Who runs the bot, in its real name: networks ask for a way to reach a person
    /// (`BRAGNAN_IRC_CONTACT`).
    pub contact: String,
}

/// An XMPP account for the assistant (ADR-0104).
#[derive(Debug, Clone)]
pub struct XmppConfig {
    /// `name@domain` (`BRAGNAN_XMPP_JID`).
    pub jid: String,
    /// `BRAGNAN_XMPP_PASSWORD` or `_FILE`.
    pub password: Secret<String>,
    /// The server to connect to, `host` or `host:port`, when it is not the JID's domain on port
    /// 5222 (`BRAGNAN_XMPP_SERVER`).
    pub server: Option<String>,
    /// TLS from the first byte (port 5223 usually) rather than STARTTLS (`BRAGNAN_XMPP_DIRECT_TLS`).
    pub direct_tls: bool,
    /// TLS, always but with a local test server (`BRAGNAN_XMPP_TLS=false`, outside production).
    pub tls: bool,
}

/// A bot of Nextcloud Talk (ADR-0105).
#[derive(Debug, Clone)]
pub struct NextcloudTalkConfig {
    /// The Nextcloud server, `https://cloud.example.org` (`BRAGNAN_NEXTCLOUD_TALK_URL`).
    pub url: String,
    /// The secret given to `occ talk:bot:install`, 40 to 128 characters, which signs every call
    /// both ways (`BRAGNAN_NEXTCLOUD_TALK_SECRET` or `_FILE`).
    pub secret: Secret<String>,
}

/// A bot of the Zalo Bot Platform (ADR-0105).
#[derive(Debug, Clone)]
pub struct ZaloConfig {
    /// The bot's token from Zalo Bot Creator (`BRAGNAN_ZALO_BOT_TOKEN` or `_FILE`).
    pub token: Secret<String>,
    /// API base URL (`BRAGNAN_ZALO_API_URL`, default `https://bot-api.zaloplatforms.com`).
    pub api_url: String,
}

/// Feishu, or Lark outside mainland China: the same platform on two sites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeishuSite {
    Feishu,
    Lark,
}

/// An app of Feishu or Lark with its bot (ADR-0105).
#[derive(Debug, Clone)]
pub struct FeishuConfig {
    /// `feishu` or `lark` (`BRAGNAN_FEISHU_SITE`, default `feishu`).
    pub site: FeishuSite,
    /// `BRAGNAN_FEISHU_APP_ID`.
    pub app_id: String,
    /// `BRAGNAN_FEISHU_APP_SECRET` or `_FILE`.
    pub app_secret: Secret<String>,
    /// Encrypts and signs what the platform sends (`BRAGNAN_FEISHU_ENCRYPT_KEY` or `_FILE`).
    pub encrypt_key: Secret<String>,
    /// Inside each encrypted call (`BRAGNAN_FEISHU_VERIFICATION_TOKEN` or `_FILE`).
    pub verification_token: Secret<String>,
    /// API base URL, the site's own (`BRAGNAN_FEISHU_API_URL` moves it, for tests only).
    pub api_url: String,
    /// Where the app gets its token: Feishu's OAuth endpoint, `accounts.feishu.cn/oauth/v3/token`;
    /// Lark's `tenant_access_token/internal`, the one its documentation gives.
    pub token_url: String,
}

/// An intelligent robot of WeCom, on its long connection (ADR-0105).
#[derive(Debug, Clone)]
pub struct WecomConfig {
    /// The robot's BotID (`BRAGNAN_WECOM_BOT_ID`).
    pub bot_id: String,
    /// The long connection's Secret (`BRAGNAN_WECOM_BOT_SECRET` or `_FILE`).
    pub secret: Secret<String>,
    /// `wss://openws.work.weixin.qq.com` (`BRAGNAN_WECOM_URL` moves it, for tests only).
    pub url: String,
}

/// A robot of a DingTalk app of the organization, in Stream mode (ADR-0105).
#[derive(Debug, Clone)]
pub struct DingtalkConfig {
    /// The app's Client ID, its AppKey (`BRAGNAN_DINGTALK_CLIENT_ID`).
    pub client_id: String,
    /// `BRAGNAN_DINGTALK_CLIENT_SECRET` or `_FILE`.
    pub client_secret: Secret<String>,
    /// The robot's code, the Client ID when unset (`BRAGNAN_DINGTALK_ROBOT_CODE`).
    pub robot_code: String,
    /// API base URL (`BRAGNAN_DINGTALK_API_URL`, for tests only; default
    /// `https://api.dingtalk.com`).
    pub api_url: String,
}

/// An ntfy server people receive their notifications from (ADR-0106).
#[derive(Debug, Clone)]
pub struct NtfyConfig {
    /// `https://ntfy.sh` or the instance's own (`BRAGNAN_NTFY_URL`).
    pub url: String,
    /// An access token of an account on that server, `tk_…`, which may write to people's topics
    /// (`BRAGNAN_NTFY_TOKEN` or `_FILE`). Without one, Bragnan publishes as anyone may.
    pub token: Option<Secret<String>>,
}

/// A Gotify server people receive their notifications from (ADR-0106).
#[derive(Debug, Clone)]
pub struct GotifyConfig {
    /// `BRAGNAN_GOTIFY_URL`.
    pub url: String,
}

/// An application of Pushover that sends people's notifications (ADR-0106).
#[derive(Debug, Clone)]
pub struct PushoverConfig {
    /// The application's API token, 30 letters and digits (`BRAGNAN_PUSHOVER_APP_TOKEN` or
    /// `_FILE`).
    pub token: Secret<String>,
    /// API base URL (`BRAGNAN_PUSHOVER_API_URL`, for tests only; default
    /// `https://api.pushover.net`).
    pub api_url: String,
}

/// People may have their notifications sent to an address of theirs, signed as Standard
/// Webhooks says (ADR-0106; `BRAGNAN_NOTIFY_WEBHOOKS`).
#[derive(Debug, Clone)]
pub struct WebhooksConfig {
    /// Addresses on private networks are allowed too, a home automation server for example
    /// (`BRAGNAN_NOTIFY_WEBHOOKS_PRIVATE`). Otherwise only public HTTPS addresses.
    pub private: bool,
}

/// Apps (§14, ADR-0018).
#[derive(Debug, Clone)]
pub struct AppsConfig {
    /// Each user's app databases (`BRAGNAN_APPS_DIR`, default `<storage dir>/apps`).
    pub data_dir: PathBuf,
    /// Publisher keys whose signed packages are marked trusted (`BRAGNAN_APP_PUBLISHER_KEYS`,
    /// comma-separated base64 Ed25519 public keys).
    pub publisher_keys: Vec<String>,
    /// Let administrators add packages that are unsigned or signed by an unknown key
    /// (`BRAGNAN_APPS_ALLOW_UNSIGNED`, default off; for developing apps).
    pub allow_unsigned: bool,
    /// App registries administrators can browse and add packages from (`BRAGNAN_APP_REGISTRIES`:
    /// comma-separated `<base URL>|<Ed25519 public key in base64>`). None by default: no
    /// registry is assumed to exist.
    pub registries: Vec<RegistrySource>,
    /// This instance serves its own registry (submissions, review, a signed index) when
    /// `BRAGNAN_REGISTRY_KEY` or `BRAGNAN_REGISTRY_KEY_FILE` holds a signing key.
    pub registry: Option<RegistryServe>,
    /// The app catalog people browse, install from and publish to (ADR-0065): its API base URL
    /// and the Ed25519 key that signs what it lists. `BRAGNAN_APP_REGISTRY_URL` and
    /// `BRAGNAN_APP_REGISTRY_PUBLIC_KEY` choose another one (`off` turns it off); without them,
    /// the one this binary was built with, if any.
    pub catalog: Option<RegistrySource>,
}

/// The catalog the published images are built with (ADR-0065): set by the image build from the
/// project's configuration, never written in the code, so that a fork points at its own.
const BUILT_IN_CATALOG: (Option<&str>, Option<&str>) = (
    option_env!("BRAGNAN_DEFAULT_APP_REGISTRY_URL"),
    option_env!("BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY"),
);

/// A registry an instance reads (ADR-0020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrySource {
    /// Base URL ending with `/`: the index is `<url>index.json`, its signature `<url>index.json.sig`.
    pub url: String,
    /// The registry's Ed25519 public key (base64, 32 bytes).
    pub public_key: String,
}

/// The registry this instance serves (ADR-0020).
#[derive(Debug, Clone)]
pub struct RegistryServe {
    /// Shown in the index and to people browsing it (`BRAGNAN_REGISTRY_NAME`).
    pub name: String,
    /// Ed25519 private key, PKCS#8 in base64, as written by `bragnan app keygen`.
    pub signing_key: Secret<String>,
}

#[derive(Debug, Clone)]
pub struct OidcConfig {
    /// Issuer URL exactly as the provider announces it (`BRAGNAN_OIDC_ISSUER`).
    pub issuer: String,
    pub client_id: String,
    /// Confidential clients only (`BRAGNAN_OIDC_CLIENT_SECRET` or `_FILE`); PKCE is always used.
    pub client_secret: Option<Secret<String>>,
    /// Shown on the sign-in button: "Continue with {name}" (`BRAGNAN_OIDC_NAME`).
    pub name: String,
    /// Scopes requested (`BRAGNAN_OIDC_SCOPES`, default `openid email profile`).
    pub scopes: String,
    /// Link a first sign-in to the account with the same email when the provider says the address
    /// is verified (`BRAGNAN_OIDC_LINK_BY_EMAIL`, default off: people link from My Bragnan → Security).
    pub link_by_email: bool,
    /// The provider's subject of the person this instance is for (`BRAGNAN_OIDC_OWNER_SUBJECT`):
    /// while nobody is set up, their first sign-in creates the first administrator, so no setup
    /// link is needed. It has no effect once the instance is set up.
    pub owner_subject: Option<String>,
    /// A first sign-in by someone the instance does not know creates their account, when the
    /// provider says their address is verified (`BRAGNAN_OIDC_CREATE_ACCOUNTS`, default off). The
    /// provider then decides who gets an account: only for one that limits who may sign in here.
    pub create_accounts: bool,
    /// The claim that holds the groups of a person (`BRAGNAN_OIDC_GROUPS_CLAIM`, default `groups`), for the
    /// roles that groups give (ADR-0208).
    pub groups_claim: String,
}

/// What describes a SAML provider: who it is, where it signs people in, and the keys it signs with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SamlMetadata {
    /// Read again from there, so that new keys are followed (`BRAGNAN_SAML_METADATA_URL`).
    Url(String),
    /// The file itself, for a provider that gives no address (`BRAGNAN_SAML_METADATA` or `_FILE`).
    Xml(String),
}

#[derive(Debug, Clone)]
pub struct SamlConfig {
    pub metadata: SamlMetadata,
    /// Shown on the sign-in button (`BRAGNAN_SAML_NAME`).
    pub name: String,
    /// `BRAGNAN_SAML_LINK_BY_EMAIL`, as [`OidcConfig::link_by_email`].
    pub link_by_email: bool,
    /// `BRAGNAN_SAML_CREATE_ACCOUNTS`, as [`OidcConfig::create_accounts`].
    pub create_accounts: bool,
}

/// Who tells people from robots at the sign-in (ADR-0278).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RobotService {
    /// A calculation in the browser, which nobody outside hears of.
    Own,
    Turnstile,
    Hcaptcha,
    Recaptcha,
    FriendlyCaptcha,
}

impl RobotService {
    pub const ALL: [RobotService; 5] = [
        RobotService::Own,
        RobotService::Turnstile,
        RobotService::Hcaptcha,
        RobotService::Recaptcha,
        RobotService::FriendlyCaptcha,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RobotService::Own => "own",
            RobotService::Turnstile => "turnstile",
            RobotService::Hcaptcha => "hcaptcha",
            RobotService::Recaptcha => "recaptcha",
            RobotService::FriendlyCaptcha => "friendly_captcha",
        }
    }

    /// Where the server asks what an answer is worth. Nothing is asked for one's own.
    pub fn verify_url(self) -> &'static str {
        match self {
            RobotService::Own | RobotService::Turnstile => {
                "https://challenges.cloudflare.com/turnstile/v0/siteverify"
            }
            RobotService::Hcaptcha => "https://api.hcaptcha.com/siteverify",
            RobotService::Recaptcha => "https://www.google.com/recaptcha/api/siteverify",
            RobotService::FriendlyCaptcha => "https://global.frcapi.com/api/v2/captcha/siteverify",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RobotCheck {
    pub service: RobotService,
    /// The public key of the page (`BRAGNAN_ROBOT_CHECK_SITE_KEY`).
    pub site_key: String,
    /// `BRAGNAN_ROBOT_CHECK_SECRET` or `_FILE`.
    pub secret: Option<Secret<String>>,
    /// Asked for only once a few passwords were wrong (`BRAGNAN_ROBOT_CHECK_WHEN`).
    pub only_after_failures: bool,
    /// Set only by tests.
    pub verify_url: String,
}

#[derive(Debug, Clone)]
pub struct LdapConfig {
    pub host: String,
    pub port: u16,
    pub security: LdapSecurity,
    /// The account that looks people up (`BRAGNAN_LDAP_BIND_DN`, `BRAGNAN_LDAP_BIND_PASSWORD` or `_FILE`); without
    /// one, the directory is asked without a name.
    pub bind: Option<(String, Secret<String>)>,
    /// Where people are (`BRAGNAN_LDAP_BASE_DN`).
    pub base_dn: String,
    /// Finds somebody from what they typed, `{login}` (`BRAGNAN_LDAP_FILTER`).
    pub filter: String,
    /// The authority that signed the certificate of the directory, when it is a private one: PEM
    /// (`BRAGNAN_LDAP_CA_CERTIFICATE` or `_FILE`).
    pub ca_certificate: Option<String>,
    /// What people call it (`BRAGNAN_LDAP_NAME`).
    pub name: String,
    pub link_by_email: bool,
    pub create_accounts: bool,
}

/// How passwords travel to the directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LdapSecurity {
    /// `ldaps://`: encrypted from the start.
    Tls,
    /// `ldap://`: encrypted before anything is said.
    StartTls,
    /// In the clear, only to a private address (`BRAGNAN_LDAP_ENCRYPTION=none`).
    None,
}

/// People are found by their address or their user name, with the attributes of the usual directories.
pub const LDAP_FILTER: &str =
    "(|(mail={login})(uid={login})(sAMAccountName={login})(userPrincipalName={login}))";

/// A model provider the host of the instance supplies, so people need no key of their own
/// (ADR-0050). It speaks the OpenAI-compatible protocol.
#[derive(Debug, Clone)]
pub struct ManagedProviderConfig {
    /// Base URL of the API (`BRAGNAN_MANAGED_PROVIDER_URL`).
    pub base_url: String,
    /// The key the instance presents (`BRAGNAN_MANAGED_PROVIDER_KEY` or `_KEY_FILE`).
    pub api_key: Secret<String>,
    /// Shown in My Bragnan → Models (`BRAGNAN_MANAGED_PROVIDER_NAME`, default "Included models").
    pub name: String,
    /// The model used until someone picks another (`BRAGNAN_MANAGED_PROVIDER_MODEL`).
    pub model: Option<String>,
    /// The models for the cost and quality profiles (`BRAGNAN_MANAGED_PROVIDER_MODEL_*`).
    pub profiles: ManagedProfileModels,
}

/// Which of the host's models each profile uses (ADR-0010), for people who chose none of their
/// own. A profile left unset uses the provider's default model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManagedProfileModels {
    /// `BRAGNAN_MANAGED_PROVIDER_MODEL_ECONOMICAL`.
    pub economical: Option<String>,
    /// `BRAGNAN_MANAGED_PROVIDER_MODEL_BALANCED`.
    pub balanced: Option<String>,
    /// `BRAGNAN_MANAGED_PROVIDER_MODEL_PERFORMANCE`.
    pub performance: Option<String>,
    /// The light model for simple requests (ADR-0012, `BRAGNAN_MANAGED_PROVIDER_MODEL_LIGHT`).
    pub light: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FilesConfig {
    /// Largest single upload (`BRAGNAN_MAX_UPLOAD_MB`, default 512).
    pub max_upload_bytes: u64,
    /// Default storage per person (`BRAGNAN_STORAGE_QUOTA_MB`, default 10240; 0 = unlimited).
    /// An administrator can set another quota for one person.
    pub default_quota_bytes: Option<u64>,
    /// Days a deleted file stays in the trash (`BRAGNAN_TRASH_DAYS`, default 30).
    pub trash_days: u32,
    /// ClamAV daemon (`BRAGNAN_CLAMAV_ADDR`, `host:port`). Unset: files are marked "not scanned".
    pub clamav_addr: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpSecurity {
    /// Plain connection upgraded with STARTTLS (required, never optional).
    StartTls,
    /// TLS from the first byte (SMTPS).
    Tls,
    /// No encryption: only for a relay on the same host or private network.
    None,
}

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub security: SmtpSecurity,
    pub username: Option<String>,
    pub password: Option<Secret<String>>,
    /// `Name <address>` or a bare address.
    pub from: String,
}

impl Config {
    /// Loads configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Loads configuration from an arbitrary lookup function (used by tests).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        Self::from_lookup_in(get, crate::isolation::current())
    }

    /// [`Config::from_lookup`] as if this process ran in `isolation` (ADR-0037).
    pub fn from_lookup_in(
        get: impl Fn(&str) -> Option<String>,
        isolation: crate::isolation::Isolation,
    ) -> Result<Self, ConfigError> {
        let mode = get("BRAGNAN_MODE")
            .map(|v| v.parse())
            .transpose()?
            .unwrap_or(Mode::Production);

        let public_url = get("BRAGNAN_PUBLIC_URL").ok_or(ConfigError::Missing("BRAGNAN_PUBLIC_URL"))?;
        let public_url = public_url.trim_end_matches('/').to_owned();
        if !(public_url.starts_with("http://") || public_url.starts_with("https://")) {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_PUBLIC_URL",
                reason: "must start with http:// or https://".into(),
            });
        }
        if mode == Mode::Production && public_url.starts_with("http://") && !is_loopback_url(&public_url) {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_PUBLIC_URL",
                reason: "production instances reachable beyond localhost must use https://".into(),
            });
        }

        let bind_addr = get("BRAGNAN_BIND_ADDR")
            .unwrap_or_else(|| "127.0.0.1:8080".into())
            .parse()
            .map_err(|e| ConfigError::Invalid {
                key: "BRAGNAN_BIND_ADDR",
                reason: format!("{e}"),
            })?;

        let database_url = get("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?;

        let db_max_connections = parse_or(&get, "BRAGNAN_DB_MAX_CONNECTIONS", 10u32)?;
        let master_key_file = get("BRAGNAN_MASTER_KEY_FILE")
            .unwrap_or_else(|| "./data/secrets/master.key".into())
            .into();
        let storage_dir: PathBuf = get("BRAGNAN_STORAGE_DIR")
            .unwrap_or_else(|| "./data/objects".into())
            .into();
        let test_embedding_catalog = get("BRAGNAN_TEST_EMBEDDING_CATALOG")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);
        if test_embedding_catalog.is_some() && mode != Mode::Test {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_TEST_EMBEDDING_CATALOG",
                reason: "only test instances read another catalog".into(),
            });
        }
        let log_format = match get("BRAGNAN_LOG_FORMAT").as_deref() {
            Some("json") => LogFormat::Json,
            Some("pretty") | None => LogFormat::Pretty,
            Some(other) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_LOG_FORMAT",
                    reason: format!("'{other}' (expected pretty or json)"),
                });
            }
        };
        let log_dir = get("BRAGNAN_LOG_DIR")
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);
        let log_keep_days: usize = parse_or(&get, "BRAGNAN_LOG_KEEP_DAYS", 14)?;
        if log_keep_days == 0 {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_LOG_KEEP_DAYS",
                reason: "must be at least 1".into(),
            });
        }
        let metrics_enabled = parse_or(&get, "BRAGNAN_METRICS_ENABLED", false)?;
        let metrics_addr: SocketAddr = parse_or(
            &get,
            "BRAGNAN_METRICS_ADDR",
            SocketAddr::from(([127, 0, 0, 1], 9464)),
        )?;
        let model_retries: u32 = parse_or(&get, "BRAGNAN_MODEL_RETRIES", 5)?;
        if model_retries > 10 {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_MODEL_RETRIES",
                reason: "must be between 0 and 10".into(),
            });
        }
        let model_failover = match get("BRAGNAN_MODEL_FAILOVER").as_deref().map(str::trim) {
            None | Some("" | "on") => true,
            Some("off") => false,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_MODEL_FAILOVER",
                    reason: "must be on or off".into(),
                });
            }
        };
        let install_mode = match get("BRAGNAN_INSTALL_MODE").as_deref().map(str::trim) {
            None | Some("") => INSTALL_MODES[0],
            Some(value) => {
                INSTALL_MODES
                    .into_iter()
                    .find(|m| *m == value)
                    .ok_or_else(|| ConfigError::Invalid {
                        key: "BRAGNAN_INSTALL_MODE",
                        reason: format!("must be one of {}", INSTALL_MODES.join(", ")),
                    })?
            }
        };
        let mut install_kits = Vec::new();
        for kit in get("BRAGNAN_INSTALL_KITS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
        {
            if kit.is_empty() {
                continue;
            }
            if kit.len() > 30 || !kit.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_INSTALL_KITS",
                    reason: "must be names of kits separated by commas, such as data,maths".into(),
                });
            }
            if !install_kits.iter().any(|k| k == kit) {
                install_kits.push(kit.to_owned());
            }
        }
        let install_memory_search = match get("BRAGNAN_INSTALL_MEMORY_SEARCH").as_deref().map(str::trim) {
            None | Some("" | "off") => false,
            Some("on") => true,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_INSTALL_MEMORY_SEARCH",
                    reason: "must be on or off".into(),
                });
            }
        };
        let install_browser = get("BRAGNAN_INSTALL_BROWSER")
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        if let Some(b) = &install_browser
            && !crate::browser_engines::CHOICES.contains(&b.as_str())
        {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_INSTALL_BROWSER",
                reason: format!("must be one of {}", crate::browser_engines::CHOICES.join(", ")),
            });
        }
        let install_helpers_browser = get("BRAGNAN_INSTALL_HELPERS_BROWSER")
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        if let Some(b) = &install_helpers_browser
            && !crate::browser_engines::FOR_HELPERS.contains(&b.as_str())
        {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_INSTALL_HELPERS_BROWSER",
                reason: format!(
                    "must be one of {}",
                    crate::browser_engines::FOR_HELPERS.join(", ")
                ),
            });
        }
        let install_layout = match get("BRAGNAN_INSTALL_LAYOUT").as_deref().map(str::trim) {
            None | Some("") => None,
            Some(id) => Some(crate::layouts::find(id).ok_or_else(|| ConfigError::Invalid {
                key: "BRAGNAN_INSTALL_LAYOUT",
                reason: format!("must be one of {}", crate::layouts::LAYOUTS.join(", ")),
            })?),
        };
        let mut install_features = Vec::new();
        for name in get("BRAGNAN_INSTALL_FEATURES")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            let (id, on) = match name.strip_prefix('-') {
                Some(id) => (id, false),
                None => (name, true),
            };
            if id.is_empty() || id.len() > 40 || !id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_INSTALL_FEATURES",
                    reason: "must be names of features separated by commas, such as browser,-wake_phrase"
                        .into(),
                });
            }
            install_features.push((id.to_owned(), on));
        }
        let learning = match get("BRAGNAN_LEARNING").as_deref().map(str::trim) {
            None | Some("") => LearningRule::ByMode,
            Some(value) => LearningRule::parse(value).ok_or_else(|| ConfigError::Invalid {
                key: "BRAGNAN_LEARNING",
                reason: "must be mode, off, propose, apply or all".into(),
            })?,
        };
        let topics = match get("BRAGNAN_TOPICS").as_deref().map(str::trim) {
            None | Some("") => Filing::default(),
            Some(value) => Filing::parse(value).ok_or_else(|| ConfigError::Invalid {
                key: "BRAGNAN_TOPICS",
                reason: "must be auto, propose or off".into(),
            })?,
        };
        let home_layout = match get("BRAGNAN_HOME_LAYOUT").as_deref().map(str::trim) {
            None | Some("") => crate::layouts::FIRST.to_owned(),
            Some(value) => crate::layouts::of_instance(value).ok_or_else(|| ConfigError::Invalid {
                key: "BRAGNAN_HOME_LAYOUT",
                reason: format!("must be one of {}", crate::layouts::LAYOUTS.join(", ")),
            })?,
        };
        let accent = match get("BRAGNAN_ACCENT").as_deref().map(str::trim) {
            None | Some("") => crate::accents::FIRST,
            Some(value) => crate::accents::find(value).ok_or_else(|| ConfigError::Invalid {
                key: "BRAGNAN_ACCENT",
                reason: format!("must be one of {}", crate::accents::ACCENTS.join(", ")),
            })?,
        };
        let memory_daily: u32 = parse_or(&get, "BRAGNAN_MEMORY_DAILY", 20)?;
        let private_hours: u32 = parse_or(&get, "BRAGNAN_PRIVATE_HOURS", 24)?;
        if !PRIVATE_HOURS.contains(&private_hours) {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_PRIVATE_HOURS",
                reason: "must be 1, 24, 168 or 720".into(),
            });
        }
        let private_listed = match get("BRAGNAN_PRIVATE_LISTED").as_deref().map(str::trim) {
            None | Some("" | "on") => true,
            Some("off") => false,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_PRIVATE_LISTED",
                    reason: "must be on or off".into(),
                });
            }
        };
        let dictation = Dictation::read(&get)?;
        let people_found = PeopleFound::read(&get)?;
        let wake_phrase = match get("BRAGNAN_WAKE_PHRASE").as_deref().map(str::trim) {
            None | Some("" | "on") => true,
            Some("off") => false,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_WAKE_PHRASE",
                    reason: "must be on or off".into(),
                });
            }
        };
        let mut features = crate::features::On::read(&get).map_err(|variable| ConfigError::Invalid {
            key: "BRAGNAN_FEATURE_*",
            reason: format!("{variable} must be on or off"),
        })?;
        let thinking_choice = match get("BRAGNAN_THINKING_CHOICE").as_deref().map(str::trim) {
            None | Some("" | "on") => true,
            Some("off") => false,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_THINKING_CHOICE",
                    reason: "must be on or off".into(),
                });
            }
        };
        let mut video_sites: Vec<String> = Vec::new();
        for site in get("BRAGNAN_VIDEO_SITES")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let site = crate::hostname::normalize(site).map_err(|_| ConfigError::Invalid {
                key: "BRAGNAN_VIDEO_SITES",
                reason: "must be names of servers, such as video.example.org".into(),
            })?;
            if !video_sites.contains(&site) {
                video_sites.push(site);
            }
        }
        let usage_detail_days: u32 = parse_or(&get, "BRAGNAN_USAGE_DETAIL_DAYS", 90)?;
        if usage_detail_days < 62 {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_USAGE_DETAIL_DAYS",
                reason: "must be at least 62 (monthly budgets read detailed usage)".into(),
            });
        }
        // A demo stays offline.
        let updates = if mode == Mode::Demo && get("BRAGNAN_UPDATE_MANIFEST_URL").is_none() {
            None
        } else {
            updates(&get)?
        };
        let auto_updates = auto_updates_from(&get)?;
        let install_count = install_count_from(&get, mode, BUILT_IN_COUNT)?;
        let backup_limits = backup_limits_from(&get)?;
        let trust_proxy_headers = parse_or(&get, "BRAGNAN_TRUST_PROXY_HEADERS", false)?;
        let trusted_proxies = TrustedProxies {
            cloudflare: parse_or(&get, "BRAGNAN_TRUST_CLOUDFLARE", true)?,
            networks: networks_from(&get, "BRAGNAN_TRUSTED_PROXIES")?,
        };
        let api_rate_limit: u32 = parse_or(&get, "BRAGNAN_API_RATE_LIMIT", 1200)?;
        let sign_in_tries = number_within(&get, "BRAGNAN_SIGN_IN_TRIES", 10, 3, 100)?;
        let sign_in_minutes = number_within(&get, "BRAGNAN_SIGN_IN_WAIT_MINUTES", 5, 1, 1440)?;
        let terminal_minutes = number_within(&get, "BRAGNAN_SERVER_TERMINAL_CODE_MINUTES", 60, 0, 480)?;
        let robot_check = robot_check_from(&get, mode)?;
        let session_hours: i64 = parse_or(&get, "BRAGNAN_SESSION_TTL_HOURS", 24 * 14)?;
        let device_days: i64 = parse_or(&get, "BRAGNAN_DEVICE_TTL_DAYS", 90)?;
        let bootstrap_minutes: i64 = parse_or(&get, "BRAGNAN_BOOTSTRAP_TTL_MINUTES", 60)?;

        let smtp = smtp_from(&get)?;
        let push_contact = match get("BRAGNAN_PUSH_CONTACT").filter(|v| !v.trim().is_empty()) {
            Some(v) if v.starts_with("mailto:") || v.starts_with("https://") => v.trim().to_owned(),
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_PUSH_CONTACT",
                    reason: "must be a mailto: or https:// URI".into(),
                });
            }
            None => default_push_contact(&public_url),
        };

        let max_upload_mb: u64 = parse_or(&get, "BRAGNAN_MAX_UPLOAD_MB", 512)?;
        let quota_mb: u64 = parse_or(&get, "BRAGNAN_STORAGE_QUOTA_MB", 10_240)?;
        let trash_days: u32 = parse_or(&get, "BRAGNAN_TRASH_DAYS", 30)?;
        if max_upload_mb == 0 || max_upload_mb > 100 * 1024 {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_MAX_UPLOAD_MB",
                reason: "must be between 1 and 102400".into(),
            });
        }
        if !(1..=3650).contains(&trash_days) {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_TRASH_DAYS",
                reason: "must be between 1 and 3650".into(),
            });
        }
        let platform = crate::platform::detect(&get);
        if platform.is_none()
            && let Some(name) = get("BRAGNAN_PLATFORM").filter(|v| !v.trim().is_empty())
        {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_PLATFORM",
                reason: format!("must be coolify, dokploy or openship, not {name}"),
            });
        }
        // On a platform, the optional services that are on are used without another setting.
        let platform_service = |s: Service| platform.as_ref().is_some_and(|p| p.has(s));
        let files = FilesConfig {
            max_upload_bytes: max_upload_mb * 1024 * 1024,
            default_quota_bytes: (quota_mb > 0).then_some(quota_mb * 1024 * 1024),
            trash_days,
            clamav_addr: get("BRAGNAN_CLAMAV_ADDR")
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .or_else(|| platform_service(Service::Antivirus).then(|| CLAMAV_ADDR.to_owned())),
        };

        let oidc = oidc_from(&get, mode)?;
        let saml = saml_from(&get, mode)?;
        let ldap = ldap_from(&get)?;
        let managed_provider = managed_provider_from(&get, mode)?;
        let apps = apps_from(&get, &storage_dir, mode)?;
        let vault_import_private = origins_from(&get, "BRAGNAN_VAULT_IMPORT_PRIVATE")?;
        let mail_private_hosts = host_ports_from(&get, "BRAGNAN_MAIL_PRIVATE_HOSTS")?;
        let import_ssh_private_hosts = host_ports_from(&get, "BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS")?;
        let mcp_private = origins_from(&get, "BRAGNAN_MCP_PRIVATE")?;
        let api_private = origins_from(&get, "BRAGNAN_API_PRIVATE")?;
        let calendar_private = origins_from(&get, "BRAGNAN_CALENDAR_PRIVATE")?;
        let calendar_google_api = api_url_from(
            &get,
            "BRAGNAN_CALENDAR_GOOGLE_API_URL",
            "https://www.googleapis.com",
            mode,
        )?;
        let calendar_graph_api = api_url_from(
            &get,
            "BRAGNAN_CALENDAR_GRAPH_API_URL",
            "https://graph.microsoft.com",
            mode,
        )?;
        let contacts_google_api = api_url_from(
            &get,
            "BRAGNAN_CONTACTS_GOOGLE_API_URL",
            "https://people.googleapis.com",
            mode,
        )?;
        let bank_enable_api = api_url_from(
            &get,
            "BRAGNAN_BANK_ENABLE_API_URL",
            "https://api.enablebanking.com",
            mode,
        )?;
        let telegram = telegram_from(&get, mode)?;
        let whatsapp = whatsapp_from(&get, mode)?;
        let discord = discord_from(&get, mode)?;
        let slack = slack_from(&get, mode)?;
        let mattermost = mattermost_from(&get, mode)?;
        let rocket_chat = rocket_chat_from(&get, mode)?;
        let zulip = zulip_from(&get, mode)?;
        let matrix = matrix_from(&get, mode)?;
        let teams = teams_from(&get, mode)?;
        let google_chat = google_chat_from(&get, mode)?;
        let messenger = messenger_from(&get, mode)?;
        let line = line_from(&get, mode)?;
        let viber = viber_from(&get, mode)?;
        let sms = sms_from(&get, mode)?;
        let signal = signal_from(&get)?;
        let irc = irc_from(&get, mode)?;
        let xmpp = xmpp_from(&get, mode)?;
        let nextcloud_talk = nextcloud_talk_from(&get, mode)?;
        let zalo = zalo_from(&get, mode)?;
        let feishu = feishu_from(&get, mode)?;
        let wecom = wecom_from(&get, mode)?;
        let dingtalk = dingtalk_from(&get, mode)?;
        let ntfy = ntfy_from(&get, mode)?;
        let gotify = server_url_from(&get, "BRAGNAN_GOTIFY_URL", mode)?.map(|url| GotifyConfig { url });
        let pushover = pushover_from(&get, mode)?;
        let notify_webhooks = parse_or(&get, "BRAGNAN_NOTIFY_WEBHOOKS", false)?
            .then(|| parse_or(&get, "BRAGNAN_NOTIFY_WEBHOOKS_PRIVATE", false))
            .transpose()?
            .map(|private| WebhooksConfig { private });
        let sandbox = sandbox_from(&|key: &str| match get(key).filter(|v| !v.trim().is_empty()) {
            None if key == "BRAGNAN_SANDBOX_URL" && platform_service(Service::Sandbox) => {
                Some(SANDBOX_URL.to_owned())
            }
            value => value,
        })?;
        let manager = manager_from(&get)?;
        let relaynest = relaynest_from(&get)?;
        let dns_json_url = api_url_from(&get, "BRAGNAN_DNS_JSON_URL", DNS_JSON_URL, mode)?;
        let cloud_domains_url = match get("BRAGNAN_CLOUD_DOMAINS_URL").filter(|v| !v.trim().is_empty()) {
            Some(_) => Some(api_url_from(&get, "BRAGNAN_CLOUD_DOMAINS_URL", "", mode)?),
            None => None,
        };
        let way_in = match get("BRAGNAN_WAY_IN").filter(|v| !v.trim().is_empty()) {
            Some(v) => Some(WayIn::parse(&v).ok_or_else(|| ConfigError::Invalid {
                key: "BRAGNAN_WAY_IN",
                reason: "expected tailscale, tailscale-public or cloudflare".into(),
            })?),
            None => None,
        };
        let cloud_account_url = match get("BRAGNAN_CLOUD_ACCOUNT_URL").filter(|v| !v.trim().is_empty()) {
            Some(_) => Some(api_url_from(&get, "BRAGNAN_CLOUD_ACCOUNT_URL", "", mode)?),
            None => None,
        };
        let cloud_subscription = cloud_subscription_from(&get, mode, cloud_account_url.is_some())?;
        let backups_by_host = parse_or(&get, "BRAGNAN_BACKUPS_BY_HOST", false)?;
        if sandbox.is_some() && !crate::isolation::real_models_allowed(mode, isolation) {
            return Err(ConfigError::Invalid {
                key: if sandbox.as_ref().is_some_and(|s| s.elsewhere) {
                    "BRAGNAN_SANDBOX_MACHINES"
                } else {
                    "BRAGNAN_SANDBOX_URL"
                },
                reason: crate::isolation::REAL_MODELS_NEED_THE_VM.into(),
            });
        }
        let voice = voice_from(&|key: &str| match get(key).filter(|v| !v.trim().is_empty()) {
            None if key == "BRAGNAN_VOICE_URL" && platform_service(Service::Voice) => {
                Some(VOICE_URL.to_owned())
            }
            value => value,
        })?;
        let tunnels = tunnels_from(&|key: &str| match get(key).filter(|v| !v.trim().is_empty()) {
            None if key == "BRAGNAN_TUNNELS_URL" && platform_service(Service::Tunnels) => {
                Some(TUNNELS_URL.to_owned())
            }
            value => value,
        })?;
        let local_models = local_models_from(&|key: &str| match get(key).filter(|v| !v.trim().is_empty()) {
            None if key == "BRAGNAN_LOCAL_MODELS_URL" && platform_service(Service::Models) => {
                Some(LOCAL_MODELS_URL.to_owned())
            }
            value => value,
        })?;
        // What an instance is set up with is there, whatever its switch says: nobody is kept out of an account they
        // sign in to with their company, and what the installer brought is not hidden (ADR-0238).
        if oidc.is_some() || saml.is_some() || ldap.is_some() {
            features.add("single_sign_on");
        }
        let chosen = |id: &str| {
            get(&format!(
                "{}{}",
                crate::features::VARIABLE,
                id.to_ascii_uppercase()
            ))
            .is_some_and(|v| !v.trim().is_empty())
        };
        for (id, there) in [
            ("local_models", local_models.is_some()),
            ("science_kits", !install_kits.is_empty()),
        ] {
            if there && !chosen(id) {
                features.add(id);
            }
        }
        if local_models.is_some() && !crate::isolation::real_models_allowed(mode, isolation) {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_LOCAL_MODELS_URL",
                reason: crate::isolation::REAL_MODELS_NEED_THE_VM.into(),
            });
        }
        let mobile_push = mobile_push_from(&get, mode)?;
        let research_sources = research_sources_from(&get, mode)?;
        let traces = traces_from(&get)?;
        let teaching = teaching_from(&get, mode)?;
        let card_issuers_url = match get("BRAGNAN_CARD_ISSUERS_URL").filter(|v| !v.trim().is_empty()) {
            Some(_) => Some(subscription_url_from(&get, "BRAGNAN_CARD_ISSUERS_URL", "", mode)?),
            None => None,
        };
        let subscriptions = SubscriptionsConfig {
            chatgpt_issuer: subscription_url_from(&get, "BRAGNAN_CHATGPT_ISSUER", CHATGPT_ISSUER, mode)?,
            chatgpt_api_url: subscription_url_from(&get, "BRAGNAN_CHATGPT_API_URL", CHATGPT_API_URL, mode)?,
            openrouter_url: subscription_url_from(&get, "BRAGNAN_OPENROUTER_URL", OPENROUTER_URL, mode)?,
        };
        let github = GithubConfig {
            url: subscription_url_from(&get, "BRAGNAN_GITHUB_URL", GITHUB_URL, mode)?,
            api_url: subscription_url_from(&get, "BRAGNAN_GITHUB_API_URL", GITHUB_API_URL, mode)?,
        };
        let oauth_google = oauth_app_from(
            &get,
            mode,
            OAuthKeys {
                client_id: "BRAGNAN_OAUTH_GOOGLE_CLIENT_ID",
                secret: "BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET",
                secret_file: "BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET_FILE",
                auth: "BRAGNAN_OAUTH_GOOGLE_AUTH_URL",
                token: "BRAGNAN_OAUTH_GOOGLE_TOKEN_URL",
                revoke: "BRAGNAN_OAUTH_GOOGLE_REVOKE_URL",
            },
            (
                "https://accounts.google.com/o/oauth2/v2/auth".into(),
                "https://oauth2.googleapis.com/token".into(),
                Some("https://oauth2.googleapis.com/revoke".into()),
            ),
        )?;
        // Microsoft: `common` lets work, school and personal accounts sign in.
        let ms_tenant = get("BRAGNAN_OAUTH_MICROSOFT_TENANT")
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "common".into());
        if !ms_tenant
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_OAUTH_MICROSOFT_TENANT",
                reason: "a tenant ID, a domain, common, organizations or consumers".into(),
            });
        }
        let ms_base = format!("https://login.microsoftonline.com/{ms_tenant}/oauth2/v2.0");
        let oauth_microsoft = oauth_app_from(
            &get,
            mode,
            OAuthKeys {
                client_id: "BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID",
                secret: "BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET",
                secret_file: "BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET_FILE",
                auth: "BRAGNAN_OAUTH_MICROSOFT_AUTH_URL",
                token: "BRAGNAN_OAUTH_MICROSOFT_TOKEN_URL",
                revoke: "BRAGNAN_OAUTH_MICROSOFT_REVOKE_URL",
            },
            // Microsoft has no revocation endpoint: people revoke in their account settings.
            (format!("{ms_base}/authorize"), format!("{ms_base}/token"), None),
        )?;
        let oauth_dropbox = oauth_app_from(
            &get,
            mode,
            OAuthKeys {
                client_id: "BRAGNAN_OAUTH_DROPBOX_CLIENT_ID",
                secret: "BRAGNAN_OAUTH_DROPBOX_CLIENT_SECRET",
                secret_file: "BRAGNAN_OAUTH_DROPBOX_CLIENT_SECRET_FILE",
                auth: "BRAGNAN_OAUTH_DROPBOX_AUTH_URL",
                token: "BRAGNAN_OAUTH_DROPBOX_TOKEN_URL",
                revoke: "BRAGNAN_OAUTH_DROPBOX_REVOKE_URL",
            },
            // Dropbox revokes with the token itself (`/2/auth/token/revoke`), not RFC 7009: the
            // drives code does it when a drive is removed.
            (
                "https://www.dropbox.com/oauth2/authorize".into(),
                "https://api.dropboxapi.com/oauth2/token".into(),
                None,
            ),
        )?;
        let google_drive_full = match get("BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS")
            .map(|v| v.trim().to_ascii_lowercase())
            .filter(|v| !v.is_empty())
            .as_deref()
        {
            None | Some("file") => false,
            Some("full") => true,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS",
                    reason: "file or full".into(),
                });
            }
        };
        let apis = DriveApis::default();
        let drive_apis = DriveApis {
            google: api_url_from(&get, "BRAGNAN_DRIVES_GOOGLE_URL", &apis.google, mode)?,
            microsoft: api_url_from(&get, "BRAGNAN_DRIVES_MICROSOFT_URL", &apis.microsoft, mode)?,
            dropbox: api_url_from(&get, "BRAGNAN_DRIVES_DROPBOX_URL", &apis.dropbox, mode)?,
            dropbox_content: api_url_from(
                &get,
                "BRAGNAN_DRIVES_DROPBOX_CONTENT_URL",
                &apis.dropbox_content,
                mode,
            )?,
        };

        Ok(Config {
            mode,
            public_url,
            bind_addr,
            database_url: Secret::new(database_url),
            db_max_connections,
            master_key_file,
            storage_dir,
            test_embedding_catalog,
            log_format,
            log_dir,
            log_keep_days,
            metrics_enabled,
            metrics_addr,
            usage_detail_days,
            model_retries,
            model_failover,
            install_mode,
            install_kits,
            install_memory_search,
            install_browser,
            install_helpers_browser,
            install_layout,
            install_features,
            learning,
            topics,
            home_layout,
            accent,
            memory_daily,
            private_hours,
            private_listed,
            people_found,
            wake_phrase,
            dictation,
            features,
            thinking_choice,
            video_sites,
            requests: RequestLimits {
                thinking_choice,
                ..RequestLimits::from_env(&get)?
            },
            updates,
            auto_updates,
            install_count,
            backup_limits,
            trust_proxy_headers,
            trusted_proxies,
            api_rate_limit,
            sign_in_tries,
            sign_in_wait: std::time::Duration::from_secs(u64::from(sign_in_minutes) * 60),
            server_terminal_code: std::time::Duration::from_secs(u64::from(terminal_minutes) * 60),
            robot_check,
            session_ttl: time::Duration::hours(session_hours),
            device_ttl: time::Duration::days(device_days),
            bootstrap_ttl: time::Duration::minutes(bootstrap_minutes),
            smtp,
            push_contact,
            files,
            oidc,
            saml,
            ldap,
            managed_provider,
            apps,
            vault_import_private,
            mail_private_hosts,
            import_ssh_private_hosts,
            mcp_private,
            api_private,
            calendar_private,
            calendar_google_api,
            calendar_graph_api,
            contacts_google_api,
            bank_enable_api,
            oauth_google,
            oauth_microsoft,
            oauth_dropbox,
            google_drive_full,
            drive_apis,
            telegram,
            whatsapp,
            discord,
            slack,
            mattermost,
            rocket_chat,
            zulip,
            matrix,
            teams,
            google_chat,
            messenger,
            line,
            viber,
            sms,
            signal,
            irc,
            xmpp,
            nextcloud_talk,
            zalo,
            feishu,
            wecom,
            dingtalk,
            ntfy,
            gotify,
            pushover,
            notify_webhooks,
            sandbox,
            manager,
            relaynest,
            dns_json_url,
            cloud_domains_url,
            way_in,
            cloud_account_url,
            cloud_subscription,
            backups_by_host,
            platform,
            voice,
            tunnels,
            local_models,
            mobile_push,
            subscriptions,
            research_sources,
            teaching,
            traces,
            github,
            card_issuers_url,
        })
    }

    /// Whether cookies must carry the `Secure` attribute.
    pub fn secure_cookies(&self) -> bool {
        self.public_url.starts_with("https://")
    }
}

/// Which new versions an instance installs by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoMode {
    None,
    /// Corrections: 1.2.3 to 1.2.4.
    Patch,
    /// New features too: 1.2.3 to 1.3.0.
    Minor,
    All,
}

impl AutoMode {
    pub const NAMES: &[&str] = &["none", "patch", "minor", "all"];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Patch => "patch",
            Self::Minor => "minor",
            Self::All => "all",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        [Self::None, Self::Patch, Self::Minor, Self::All]
            .into_iter()
            .find(|m| m.as_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoUpdates {
    pub mode: AutoMode,
    /// The hour of the day, 0 to 23, on the clock of the first administrator.
    pub hour: u8,
}

/// Which backups stay; 0 is no limit. The last one always stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupLimits {
    pub count: u32,
    pub days: u32,
    pub gb: u32,
}

fn auto_updates_from(get: &impl Fn(&str) -> Option<String>) -> Result<AutoUpdates, ConfigError> {
    let mode = match get("BRAGNAN_AUTO_UPDATES").filter(|v| !v.trim().is_empty()) {
        Some(v) => AutoMode::parse(v.trim()).ok_or_else(|| ConfigError::Invalid {
            key: "BRAGNAN_AUTO_UPDATES",
            reason: format!("'{}' (expected none, patch, minor or all)", v.trim()),
        })?,
        // The hosting service updates the instances it runs.
        None if get("BRAGNAN_CLOUD_DOMAINS_URL").is_some_and(|v| !v.trim().is_empty()) => AutoMode::None,
        None => AutoMode::Patch,
    };
    let hour: u8 = parse_or(get, "BRAGNAN_AUTO_UPDATE_HOUR", 3)?;
    if hour > 23 {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_AUTO_UPDATE_HOUR",
            reason: "expected an hour from 0 to 23".into(),
        });
    }
    Ok(AutoUpdates { mode, hour })
}

/// The count of installations (ADR-0125).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallCount {
    /// What an administrator, or whoever installed it, answered; `None`: nobody did, nothing is sent.
    pub on: Option<bool>,
    /// Where it is sent; `None` where an installation is never counted: a build of one's own, anything
    /// but production, and an instance that a hosting service runs.
    pub url: Option<String>,
}

/// Set when the published images are built, as the release list is.
const BUILT_IN_COUNT: Option<&str> = option_env!("BRAGNAN_DEFAULT_INSTALL_COUNT_URL");

fn install_count_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
    built_in: Option<&str>,
) -> Result<InstallCount, ConfigError> {
    let set = |k: &str| get(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let on = match set("BRAGNAN_INSTALL_COUNT").as_deref() {
        None => None,
        Some("on") => Some(true),
        Some("off") => Some(false),
        Some(v) => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_INSTALL_COUNT",
                reason: format!("'{v}' (expected on or off)"),
            });
        }
    };
    let counted = mode == Mode::Production && set("BRAGNAN_CLOUD_DOMAINS_URL").is_none();
    let url = built_in
        .map(str::trim)
        .filter(|u| counted && u.starts_with("https://"))
        .map(str::to_owned);
    Ok(InstallCount { on, url })
}

fn backup_limits_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<BackupLimits>, ConfigError> {
    const KEYS: [&str; 3] = [
        "BRAGNAN_BACKUP_KEEP",
        "BRAGNAN_BACKUP_KEEP_DAYS",
        "BRAGNAN_BACKUP_KEEP_GB",
    ];
    if KEYS.iter().all(|k| get(k).is_none_or(|v| v.trim().is_empty())) {
        return Ok(None);
    }
    let count: u32 = parse_or(get, KEYS[0], 7)?;
    if count == 0 {
        return Err(ConfigError::Invalid {
            key: KEYS[0],
            reason: "at least one backup is kept".into(),
        });
    }
    Ok(Some(BackupLimits {
        count,
        days: parse_or(get, KEYS[1], 0)?,
        gb: parse_or(get, KEYS[2], 0)?,
    }))
}

/// Update checks (H-003).
#[derive(Debug, Clone)]
pub struct UpdateConfig {
    /// The release manifest (JSON). Its Ed25519 signature is read from the same URL plus `.sig`.
    pub manifest_url: String,
    /// The release signing key (`BRAGNAN_UPDATE_PUBLIC_KEY`, 32 bytes in base64).
    pub public_key: [u8; 32],
    /// `stable` (default) or `beta` (also offers pre-releases).
    pub channel: String,
}

/// Where the releases of the project that built this binary are listed, and the key that signs the
/// list: set when the published images are built, so that update checks work without a setting.
const BUILT_IN_UPDATES: (Option<&str>, Option<&str>) = (
    option_env!("BRAGNAN_DEFAULT_UPDATE_MANIFEST_URL"),
    option_env!("BRAGNAN_DEFAULT_UPDATE_PUBLIC_KEY"),
);

/// The release list to follow: the settings' one, else the one this binary was built with.
pub fn updates(get: impl Fn(&str) -> Option<String>) -> Result<Option<UpdateConfig>, ConfigError> {
    updates_from(&get, BUILT_IN_UPDATES)
}

fn updates_from(
    get: &impl Fn(&str) -> Option<String>,
    built_in: (Option<&str>, Option<&str>),
) -> Result<Option<UpdateConfig>, ConfigError> {
    use base64::Engine as _;
    let set = |v: &String| !v.trim().is_empty();
    let chosen = get("BRAGNAN_UPDATE_MANIFEST_URL").filter(set);
    let (url, key) = match chosen {
        Some(u) if u.trim() == "off" => return Ok(None),
        // Another list is never checked with the built-in key: whoever publishes it has their own.
        Some(u) => (u, get("BRAGNAN_UPDATE_PUBLIC_KEY").filter(set)),
        None => match built_in {
            (Some(u), Some(k)) if !u.trim().is_empty() && !k.trim().is_empty() => {
                (u.to_owned(), Some(k.to_owned()))
            }
            _ => return Ok(None),
        },
    };
    let url = url.trim().to_owned();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_UPDATE_MANIFEST_URL",
            reason: "must be an http(s) URL".into(),
        });
    }
    let key = key.ok_or(ConfigError::Invalid {
        key: "BRAGNAN_UPDATE_PUBLIC_KEY",
        reason: "required with BRAGNAN_UPDATE_MANIFEST_URL: updates are only trusted when signed".into(),
    })?;
    let public_key: [u8; 32] = base64::engine::general_purpose::STANDARD
        .decode(key.trim())
        .ok()
        .and_then(|k| k.try_into().ok())
        .ok_or(ConfigError::Invalid {
            key: "BRAGNAN_UPDATE_PUBLIC_KEY",
            reason: "expected a 32-byte Ed25519 public key in base64".into(),
        })?;
    let channel = get("BRAGNAN_UPDATE_CHANNEL")
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "stable".into());
    if !matches!(channel.as_str(), "stable" | "beta") {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_UPDATE_CHANNEL",
            reason: format!("'{channel}' (expected stable or beta)"),
        });
    }
    Ok(Some(UpdateConfig {
        manifest_url: url,
        public_key,
        channel,
    }))
}

fn apps_from(
    get: &impl Fn(&str) -> Option<String>,
    storage_dir: &std::path::Path,
    mode: Mode,
) -> Result<AppsConfig, ConfigError> {
    use base64::Engine as _;
    let data_dir = get("BRAGNAN_APPS_DIR")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| storage_dir.join("apps"));
    let mut publisher_keys = Vec::new();
    for k in get("BRAGNAN_APP_PUBLISHER_KEYS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        let ok = base64::engine::general_purpose::STANDARD
            .decode(k)
            .is_ok_and(|b| b.len() == 32);
        if !ok {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_APP_PUBLISHER_KEYS",
                reason: "expected 32-byte Ed25519 public keys in base64, separated by commas".into(),
            });
        }
        publisher_keys.push(k.to_owned());
    }
    let mut registries: Vec<RegistrySource> = Vec::new();
    for entry in get("BRAGNAN_APP_REGISTRIES")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|e| !e.is_empty())
    {
        let invalid = |reason: &str| ConfigError::Invalid {
            key: "BRAGNAN_APP_REGISTRIES",
            reason: reason.into(),
        };
        let (url, key) = entry
            .split_once('|')
            .ok_or_else(|| invalid("expected <base URL>|<public key> entries, separated by commas"))?;
        let (url, key) = (url.trim(), key.trim());
        let https = url.starts_with("https://");
        let local = url.starts_with("http://") && is_loopback_url(url);
        if !(https || (local && mode != Mode::Production)) || url.contains(['?', '#']) {
            return Err(invalid("a registry URL must be an https:// base URL"));
        }
        let key_ok = base64::engine::general_purpose::STANDARD
            .decode(key)
            .is_ok_and(|b| b.len() == 32);
        if !key_ok {
            return Err(invalid(
                "a registry key must be a 32-byte Ed25519 public key in base64",
            ));
        }
        let url = if url.ends_with('/') {
            url.to_owned()
        } else {
            format!("{url}/")
        };
        if registries.iter().any(|r| r.url == url) {
            return Err(invalid("a registry is listed twice"));
        }
        registries.push(RegistrySource {
            url,
            public_key: key.to_owned(),
        });
    }
    let registry = secret_from(get, "BRAGNAN_REGISTRY_KEY", "BRAGNAN_REGISTRY_KEY_FILE")?
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
        .map(|k| {
            let ok = base64::engine::general_purpose::STANDARD
                .decode(&k)
                .is_ok_and(|b| (40..=128).contains(&b.len()));
            if !ok {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_REGISTRY_KEY",
                    reason: "expected a private key written by `bragnan app keygen`".into(),
                });
            }
            Ok(RegistryServe {
                name: get("BRAGNAN_REGISTRY_NAME")
                    .map(|v| v.trim().chars().take(80).collect::<String>())
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| "Community apps".to_owned()),
                signing_key: Secret::new(k),
            })
        })
        .transpose()?;
    Ok(AppsConfig {
        data_dir,
        publisher_keys,
        allow_unsigned: parse_or(get, "BRAGNAN_APPS_ALLOW_UNSIGNED", false)?,
        registries,
        registry,
        catalog: catalog_from(get, mode, BUILT_IN_CATALOG)?,
    })
}

/// The app catalog: the settings' one, else the built-in one. Another catalog is never checked
/// with the built-in key: whoever runs it has their own.
fn catalog_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
    built_in: (Option<&str>, Option<&str>),
) -> Result<Option<RegistrySource>, ConfigError> {
    use base64::Engine as _;
    let set = |v: &String| !v.trim().is_empty();
    let (url, key) = match get("BRAGNAN_APP_REGISTRY_URL").filter(set) {
        Some(u) if u.trim() == "off" => return Ok(None),
        Some(u) => (u, get("BRAGNAN_APP_REGISTRY_PUBLIC_KEY").filter(set)),
        None => match built_in {
            (Some(u), Some(k)) if !u.trim().is_empty() && !k.trim().is_empty() => {
                (u.to_owned(), Some(k.to_owned()))
            }
            _ => return Ok(None),
        },
    };
    let invalid = |key: &'static str, reason: &str| ConfigError::Invalid {
        key,
        reason: reason.into(),
    };
    let url = url.trim();
    let https = url.starts_with("https://");
    let local = url.starts_with("http://") && is_loopback_url(url);
    if !(https || (local && mode != Mode::Production)) || url.contains(['?', '#']) {
        return Err(invalid(
            "BRAGNAN_APP_REGISTRY_URL",
            "must be an https:// base URL (plain http only on loopback outside production)",
        ));
    }
    let key = key.ok_or_else(|| {
        invalid(
            "BRAGNAN_APP_REGISTRY_PUBLIC_KEY",
            "required with BRAGNAN_APP_REGISTRY_URL: what the catalog lists is only trusted when signed",
        )
    })?;
    let key = key.trim();
    if !base64::engine::general_purpose::STANDARD
        .decode(key)
        .is_ok_and(|b| b.len() == 32)
    {
        return Err(invalid(
            "BRAGNAN_APP_REGISTRY_PUBLIC_KEY",
            "expected a 32-byte Ed25519 public key in base64",
        ));
    }
    Ok(Some(RegistrySource {
        url: if url.ends_with('/') {
            url.to_owned()
        } else {
            format!("{url}/")
        },
        public_key: key.to_owned(),
    }))
}

/// The contact push services get when none is set: the public URL when the Internet knows it.
/// Otherwise (`localhost`, an address or a name of the local network, plain HTTP) the project's
/// page, because some push services refuse every message with such a contact.
fn default_push_contact(public_url: &str) -> String {
    const PRIVATE: &[&str] = &[
        "localhost",
        "local",
        "internal",
        "lan",
        "home",
        "arpa",
        "intranet",
        "test",
        "invalid",
    ];
    let public = url::Url::parse(public_url).is_ok_and(|u| {
        u.scheme() == "https"
            && matches!(u.host(), Some(url::Host::Domain(d))
                if d.rsplit_once('.').is_some_and(|(_, last)| !PRIVATE.contains(&last)))
    });
    if public {
        public_url.to_owned()
    } else {
        env!("CARGO_PKG_REPOSITORY").to_owned()
    }
}

fn smtp_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<SmtpConfig>, ConfigError> {
    let Some(host) = get("BRAGNAN_SMTP_HOST").filter(|h| !h.trim().is_empty()) else {
        return Ok(None);
    };
    let security = match get("BRAGNAN_SMTP_SECURITY").as_deref().map(str::trim) {
        None | Some("") | Some("starttls") => SmtpSecurity::StartTls,
        Some("tls") => SmtpSecurity::Tls,
        Some("none") => SmtpSecurity::None,
        Some(other) => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_SMTP_SECURITY",
                reason: format!("'{other}' (expected starttls, tls or none)"),
            });
        }
    };
    let default_port = match security {
        SmtpSecurity::StartTls => 587u16,
        SmtpSecurity::Tls => 465,
        SmtpSecurity::None => 25,
    };
    let port = parse_or(get, "BRAGNAN_SMTP_PORT", default_port)?;
    let from = get("BRAGNAN_SMTP_FROM")
        .filter(|v| v.contains('@'))
        .ok_or(ConfigError::Missing("BRAGNAN_SMTP_FROM"))?;
    let username = get("BRAGNAN_SMTP_USERNAME").filter(|v| !v.trim().is_empty());
    // Prefer a file (container secret) over the environment.
    let password = match get("BRAGNAN_SMTP_PASSWORD_FILE").filter(|v| !v.trim().is_empty()) {
        Some(path) => Some(
            std::fs::read_to_string(path.trim())
                .map(|p| p.trim_end_matches(['\r', '\n']).to_owned())
                .map_err(|e| ConfigError::Invalid {
                    key: "BRAGNAN_SMTP_PASSWORD_FILE",
                    reason: e.kind().to_string(),
                })?,
        ),
        None => get("BRAGNAN_SMTP_PASSWORD").filter(|v| !v.is_empty()),
    };
    if password.is_some() && username.is_none() {
        return Err(ConfigError::Missing("BRAGNAN_SMTP_USERNAME"));
    }
    Ok(Some(SmtpConfig {
        host: host.trim().to_owned(),
        port,
        security,
        username,
        password: password.map(Secret::new),
        from: from.trim().to_owned(),
    }))
}

fn secret_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    file_key: &'static str,
) -> Result<Option<String>, ConfigError> {
    // Prefer a file (container secret) over the environment.
    match get(file_key).filter(|v| !v.trim().is_empty()) {
        Some(path) => std::fs::read_to_string(path.trim())
            .map(|p| Some(p.trim_end_matches(['\r', '\n']).to_owned()))
            .map_err(|e| ConfigError::Invalid {
                key: file_key,
                reason: e.kind().to_string(),
            }),
        None => Ok(get(key).filter(|v| !v.is_empty())),
    }
}

/// An API base URL: HTTPS, or plain HTTP on loopback outside production (tests). No trailing slash.
fn api_url_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    default: &str,
    mode: Mode,
) -> Result<String, ConfigError> {
    let url = get(key)
        .map(|v| v.trim().trim_end_matches('/').to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned());
    let ok = url.starts_with("https://") || (mode != Mode::Production && is_loopback_url(&url));
    if !ok || url::Url::parse(&url).is_err() {
        return Err(ConfigError::Invalid {
            key,
            reason: "must be an https:// URL".into(),
        });
    }
    Ok(url)
}

/// The subscription read at the hosting service: an address, and the key that service gave this instance.
fn cloud_subscription_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
    account: bool,
) -> Result<Option<CloudSubscriptionConfig>, ConfigError> {
    const URL: &str = "BRAGNAN_CLOUD_SUBSCRIPTION_URL";
    if get(URL).is_none_or(|v| v.trim().is_empty()) {
        return Ok(None);
    }
    let url = api_url_from(get, URL, "", mode)?;
    if !account {
        return Err(ConfigError::Invalid {
            key: URL,
            reason: "needs BRAGNAN_CLOUD_ACCOUNT_URL, the page the subscription is managed on".into(),
        });
    }
    let key = secret_from(
        get,
        "BRAGNAN_CLOUD_SUBSCRIPTION_KEY",
        "BRAGNAN_CLOUD_SUBSCRIPTION_KEY_FILE",
    )?;
    let Some(key) = key.filter(|k| k.len() >= 32 && k.bytes().all(|b| b.is_ascii_graphic())) else {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_CLOUD_SUBSCRIPTION_KEY_FILE",
            reason: "must hold the key the hosting service gave (at least 32 characters)".into(),
        });
    };
    Ok(Some(CloudSubscriptionConfig {
        url,
        key: Secret::new(key),
    }))
}

/// A subscription service's address: the real one in production, movable elsewhere for tests.
fn subscription_url_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    default: &str,
    mode: Mode,
) -> Result<String, ConfigError> {
    if mode == Mode::Production && get(key).is_some_and(|v| !v.trim().is_empty()) {
        return Err(ConfigError::Invalid {
            key,
            reason: "only tests may move this service; leave it unset".into(),
        });
    }
    api_url_from(get, key, default, mode)
}

/// The base URL of a service beside the server (`http://name:port`).
fn is_base_url(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.path() == "/"
            && u.query().is_none()
    })
}

fn manager_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<ManagerConfig>, ConfigError> {
    let Some(url) = get("BRAGNAN_MANAGER_URL")
        .map(|v| v.trim().trim_end_matches('/').to_owned())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    if !is_base_url(&url) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_MANAGER_URL",
            reason: "must be the manager's base URL, such as http://manager:8097".into(),
        });
    }
    let token = secret_from(get, "BRAGNAN_MANAGER_TOKEN", "BRAGNAN_MANAGER_TOKEN_FILE")?
        .ok_or(ConfigError::Missing("BRAGNAN_MANAGER_TOKEN"))?;
    if token.trim().len() < 32 {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_MANAGER_TOKEN",
            reason: "must be at least 32 characters".into(),
        });
    }
    Ok(Some(ManagerConfig {
        url,
        token: Secret::new(token.trim().to_owned()),
    }))
}

fn relaynest_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<RelaynestConfig>, ConfigError> {
    let Some(url) = get("BRAGNAN_RELAYNEST_URL")
        .map(|v| v.trim().trim_end_matches('/').to_owned())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    if !is_base_url(&url) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_RELAYNEST_URL",
            reason: "must be Relaynest's base URL, such as http://relaynest-api:3333".into(),
        });
    }
    let token = secret_from(get, "BRAGNAN_RELAYNEST_TOKEN", "BRAGNAN_RELAYNEST_TOKEN_FILE")?
        .ok_or(ConfigError::Missing("BRAGNAN_RELAYNEST_TOKEN"))?;
    // Relaynest's tokens: rn_, 10 letters or digits, _, 40 letters or digits.
    let token = token.trim();
    let parts: Vec<&str> = token.split('_').collect();
    let well_formed = parts.len() == 3
        && parts[0] == "rn"
        && parts[1].len() == 10
        && parts[2].len() == 40
        && parts[1..]
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_alphanumeric()));
    if !well_formed {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_RELAYNEST_TOKEN",
            reason: "must be a Relaynest API token (rn_…)".into(),
        });
    }
    Ok(Some(RelaynestConfig {
        url,
        token: Secret::new(token.to_owned()),
    }))
}

fn sandbox_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<SandboxConfig>, ConfigError> {
    let service = InternalService {
        url: "BRAGNAN_SANDBOX_URL",
        url_is: "must be the controller's base URL, such as http://sandbox:8095",
        token: "BRAGNAN_SANDBOX_TOKEN",
        token_file: "BRAGNAN_SANDBOX_TOKEN_FILE",
    };
    let machines = secret_from(get, "BRAGNAN_SANDBOX_MACHINES", "BRAGNAN_SANDBOX_MACHINES_FILE")?;
    let machines =
        crate::sandbox_machines::all(machines.as_deref().unwrap_or_default()).ok_or_else(|| {
            ConfigError::Invalid {
            key: "BRAGNAN_SANDBOX_MACHINES",
            reason:
                "must be the codes of different machines, eight at most (docs/operations/sandbox-machines.md)"
                    .into(),
        }
        })?;
    let (url, token, elsewhere) = match (service.read(get)?, machines.first()) {
        (Some((url, token)), _) => (url, token, false),
        (None, Some(first)) => (first.url.clone(), first.token.clone(), true),
        (None, None) => return Ok(None),
    };
    let internet = parse_or(get, "BRAGNAN_SANDBOX_INTERNET", false)?;
    let browser = parse_or(get, "BRAGNAN_SANDBOX_BROWSER", false)?;
    if browser && !internet {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_SANDBOX_BROWSER",
            reason: "needs BRAGNAN_SANDBOX_INTERNET=true: the browser reaches pages through the sandbox's egress proxy".into(),
        });
    }
    let browser_engine = get("BRAGNAN_SANDBOX_BROWSER_ENGINE")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| crate::browser_engines::AUTO.to_owned());
    if !crate::browser_engines::CHOICES.contains(&browser_engine.as_str()) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_SANDBOX_BROWSER_ENGINE",
            reason: format!("must be one of {}", crate::browser_engines::CHOICES.join(", ")),
        });
    }
    let helpers_browser = get("BRAGNAN_SANDBOX_HELPERS_BROWSER")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| crate::browser_engines::HELPERS.to_owned());
    if !crate::browser_engines::FOR_HELPERS.contains(&helpers_browser.as_str()) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_SANDBOX_HELPERS_BROWSER",
            reason: format!(
                "must be one of {}",
                crate::browser_engines::FOR_HELPERS.join(", ")
            ),
        });
    }
    let own_browser = secret_from(
        get,
        "BRAGNAN_SANDBOX_OWN_BROWSER",
        "BRAGNAN_SANDBOX_OWN_BROWSER_FILE",
    )?
    .map(|v| v.trim().to_owned())
    .filter(|v| !v.is_empty());
    if own_browser
        .as_deref()
        .is_some_and(|a| crate::browser_engines::Address::parse(a).is_none())
    {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_SANDBOX_OWN_BROWSER",
            reason: "must be the address of a browser that lets itself be driven, such as wss://…".into(),
        });
    }
    let browser_camouflage = parse_or(get, "BRAGNAN_SANDBOX_BROWSER_CAMOUFLAGE", false)?;
    let app_builds = parse_or(get, "BRAGNAN_SANDBOX_APP_BUILDS", false)?;
    let workshop = parse_or(get, "BRAGNAN_SANDBOX_WORKSHOP", false)?;
    let limits = crate::sandbox_limits::read(get).map_err(|key| ConfigError::Invalid {
        key,
        reason: "is out of range (docs/operations/sandbox.md#limits)".into(),
    })?;
    Ok(Some(SandboxConfig {
        url,
        token,
        machines,
        elsewhere,
        internet,
        browser,
        browser_engine,
        helpers_browser,
        own_browser: own_browser.map(Secret::new),
        browser_camouflage,
        app_builds,
        workshop,
        limits,
    }))
}

fn mobile_push_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<MobilePushConfig>, ConfigError> {
    match get("BRAGNAN_MOBILE_PUSH").as_deref().map(str::trim) {
        None | Some("") | Some("off") => return Ok(None),
        Some("expo") => {}
        Some(_) => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_MOBILE_PUSH",
                reason: "must be off or expo".into(),
            });
        }
    }
    Ok(Some(MobilePushConfig {
        url: api_url_from(get, "BRAGNAN_MOBILE_PUSH_URL", EXPO_PUSH_URL, mode)?,
        access_token: secret_from(get, "BRAGNAN_EXPO_ACCESS_TOKEN", "BRAGNAN_EXPO_ACCESS_TOKEN_FILE")?
            .map(|t| Secret::new(t.trim().to_owned()))
            .filter(|t| !t.expose().is_empty()),
    }))
}

fn teaching_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<TeachingConfig, ConfigError> {
    let key = |var, file| -> Result<Option<Secret<String>>, ConfigError> {
        Ok(secret_from(get, var, file)?
            .map(|t| Secret::new(t.trim().to_owned()))
            .filter(|t| !t.expose().is_empty()))
    };
    let monthly_usd = match get("BRAGNAN_TOGETHER_MONTHLY_USD").filter(|v| !v.trim().is_empty()) {
        None => 50,
        Some(v) => v
            .trim()
            .parse()
            .ok()
            .filter(|n| (1..=100_000).contains(n))
            .ok_or_else(|| ConfigError::Invalid {
                key: "BRAGNAN_TOGETHER_MONTHLY_USD",
                reason: "must be a whole number of US dollars, from 1 to 100000".into(),
            })?,
    };
    let together = match key("BRAGNAN_TOGETHER_API_KEY", "BRAGNAN_TOGETHER_API_KEY_FILE")? {
        None => None,
        Some(api_key) => Some(TogetherConfig {
            url: subscription_url_from(get, "BRAGNAN_TOGETHER_URL", "https://api.together.ai", mode)?,
            api_key,
            monthly_usd,
        }),
    };
    let localai = match get("BRAGNAN_TUNING_LOCALAI_URL")
        .map(|v| v.trim().trim_end_matches('/').to_owned())
        .filter(|v| !v.is_empty())
    {
        None => None,
        Some(url) if is_base_url(&url) => Some(TuningServerConfig {
            url,
            api_key: key("BRAGNAN_TUNING_LOCALAI_KEY", "BRAGNAN_TUNING_LOCALAI_KEY_FILE")?,
        }),
        Some(_) => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_TUNING_LOCALAI_URL",
                reason: "must be an http:// or https:// address, such as http://gpu.home:8080".into(),
            });
        }
    };
    Ok(TeachingConfig { together, localai })
}

/// Off unless a service is named with all it needs.
fn traces_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<TracesConfig>, ConfigError> {
    let given = |k: &str| get(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let invalid = |key, reason: &str| ConfigError::Invalid {
        key,
        reason: reason.into(),
    };
    let service = match given("BRAGNAN_TRACES").as_deref() {
        None | Some("off") => return Ok(None),
        Some("langfuse") => TracesService::Langfuse,
        Some("otlp") => TracesService::Otlp,
        Some(_) => return Err(invalid("BRAGNAN_TRACES", "must be off, langfuse or otlp")),
    };
    let Some(url) = given("BRAGNAN_TRACES_URL") else {
        return Ok(None);
    };
    let url = url.trim_end_matches('/');
    let right = url::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
    });
    if !right {
        return Err(invalid(
            "BRAGNAN_TRACES_URL",
            "must be an http:// or https:// address, such as http://collector:4318",
        ));
    }
    let path = match service {
        TracesService::Langfuse => "/api/public/otel/v1/traces",
        TracesService::Otlp => "/v1/traces",
    };
    // Some tools give the whole address, others only its start.
    let endpoint = if url.ends_with(path) {
        url.to_owned()
    } else {
        format!("{url}{path}")
    };
    let sealed = |key: &'static str, file: &'static str| -> Result<Option<String>, ConfigError> {
        let value = secret_from(get, key, file)?
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty());
        match value {
            Some(v) if !v.bytes().all(|b| (b' '..=b'~').contains(&b)) => {
                Err(invalid(key, "must be plain letters, digits and signs"))
            }
            v => Ok(v),
        }
    };
    let headers = match service {
        TracesService::Langfuse => {
            let key = sealed("BRAGNAN_TRACES_LANGFUSE_KEY", "BRAGNAN_TRACES_LANGFUSE_KEY_FILE")?;
            let (Some(key), Some(project)) = (key, given("BRAGNAN_TRACES_LANGFUSE_PROJECT")) else {
                return Ok(None);
            };
            if !project
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Err(invalid(
                    "BRAGNAN_TRACES_LANGFUSE_PROJECT",
                    "must be the ID of a project: letters, digits and dashes",
                ));
            }
            vec![
                ("authorization".into(), Secret::new(format!("Bearer {key}"))),
                ("langfuse-project-id".into(), Secret::new(project)),
                // Without it, what is sent can take ten minutes to be shown.
                ("x-langfuse-ingestion-version".into(), Secret::new("4".into())),
            ]
        }
        TracesService::Otlp => {
            let name = given("BRAGNAN_TRACES_HEADER").unwrap_or_else(|| "authorization".into());
            if name.len() > 100
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Err(invalid(
                    "BRAGNAN_TRACES_HEADER",
                    "must be the name of a header, such as Authorization",
                ));
            }
            sealed("BRAGNAN_TRACES_HEADER_VALUE", "BRAGNAN_TRACES_HEADER_VALUE_FILE")?
                .map(|v| (name.to_ascii_lowercase(), Secret::new(v)))
                .into_iter()
                .collect()
        }
    };
    Ok(Some(TracesConfig {
        service,
        endpoint,
        headers,
    }))
}

fn research_sources_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<ResearchSourcesConfig, ConfigError> {
    let service = match get("BRAGNAN_WEB_SEARCH").as_deref().map(str::trim) {
        // The search installed on this server is used until another one, or none, is chosen.
        None | Some("") => get("BRAGNAN_SEARCH_URL")
            .filter(|v| !v.trim().is_empty())
            .map(|_| SearchService::Searxng),
        Some("off") => None,
        Some(name) => match SearchService::ALL.into_iter().find(|s| s.name() == name) {
            Some(service) => Some(service),
            None => {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_WEB_SEARCH",
                    reason: format!(
                        "must be off, or one of {}",
                        SearchService::ALL.map(SearchService::name).join(", ")
                    ),
                });
            }
        },
    };
    let api_key = secret_from(
        get,
        "BRAGNAN_WEB_SEARCH_API_KEY",
        "BRAGNAN_WEB_SEARCH_API_KEY_FILE",
    )?
    .map(|t| Secret::new(t.trim().to_owned()))
    .filter(|t| !t.expose().is_empty());
    let web = match service {
        None => None,
        Some(SearchService::Searxng) => {
            // An address the administrator gave, or else the search part of this server.
            let given = |k| {
                get(k)
                    .map(|v| v.trim().trim_end_matches('/').to_owned())
                    .filter(|v| !v.is_empty())
            };
            let ours = given("BRAGNAN_SEARCH_URL");
            let away = |url: &str| {
                given("BRAGNAN_SEARXNG_SECRET")
                    .filter(|_| ours.as_deref() == Some(url))
                    .map(Secret::new)
            };
            let away_at = match given("BRAGNAN_SEARCH_RELAY_ADDR").map(|a| a.parse()) {
                None => std::net::Ipv4Addr::UNSPECIFIED,
                Some(Ok(at)) => at,
                Some(Err(_)) => {
                    return Err(ConfigError::Invalid {
                        key: "BRAGNAN_SEARCH_RELAY_ADDR",
                        reason: "must be an IPv4 address".into(),
                    });
                }
            };
            match given("BRAGNAN_SEARXNG_URL").or_else(|| ours.clone()) {
                // Without an address, nothing to search with: the setting says so.
                None => None,
                Some(url) if is_base_url(&url) => Some(WebSearchConfig {
                    service: SearchService::Searxng,
                    away: away(&url),
                    away_at,
                    url,
                    api_key: None,
                }),
                Some(_) => {
                    return Err(ConfigError::Invalid {
                        key: "BRAGNAN_SEARXNG_URL",
                        reason: "must be an http:// or https:// address, such as http://search:8080".into(),
                    });
                }
            }
        }
        // A service with a key, and nothing without it.
        Some(service) => match api_key {
            None => None,
            Some(api_key) => Some(WebSearchConfig {
                service,
                url: match get("BRAGNAN_WEB_SEARCH_URL").filter(|v| !v.trim().is_empty()) {
                    Some(_) => subscription_url_from(get, "BRAGNAN_WEB_SEARCH_URL", "", mode)?,
                    None => service.endpoint().to_owned(),
                },
                api_key: Some(api_key),
                away: None,
                away_at: std::net::Ipv4Addr::UNSPECIFIED,
            }),
        },
    };
    let papers = match get("BRAGNAN_PAPERS").as_deref().map(str::trim) {
        None | Some("") | Some("on") => true,
        Some("off") => false,
        Some(_) => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_PAPERS",
                reason: "must be on or off".into(),
            });
        }
    };
    let papers_contact = get("BRAGNAN_PAPERS_CONTACT")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    if papers_contact
        .as_deref()
        .is_some_and(|c| !c.contains('@') || c.len() > 200 || c.chars().any(char::is_whitespace))
    {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_PAPERS_CONTACT",
            reason: "must be an email address".into(),
        });
    }
    let papers_url = match get("BRAGNAN_PAPERS_URL").filter(|v| !v.trim().is_empty()) {
        Some(_) => Some(subscription_url_from(get, "BRAGNAN_PAPERS_URL", "", mode)?),
        None => None,
    };
    let places_url = get("BRAGNAN_PLACES_URL")
        .map(|v| v.trim().trim_end_matches('/').to_owned())
        .filter(|v| !v.is_empty());
    if places_url.as_deref().is_some_and(|u| !is_base_url(u)) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_PLACES_URL",
            reason: "must be the address of a Photon server, like http://photon:2322".into(),
        });
    }
    let key = |var, file| -> Result<Option<Secret<String>>, ConfigError> {
        Ok(secret_from(get, var, file)?
            .map(|t| Secret::new(t.trim().to_owned()))
            .filter(|t| !t.expose().is_empty()))
    };
    Ok(ResearchSourcesConfig {
        web,
        papers,
        papers_contact,
        openalex_key: key("BRAGNAN_OPENALEX_API_KEY", "BRAGNAN_OPENALEX_API_KEY_FILE")?,
        semantic_scholar_key: key(
            "BRAGNAN_SEMANTIC_SCHOLAR_API_KEY",
            "BRAGNAN_SEMANTIC_SCHOLAR_API_KEY_FILE",
        )?,
        papers_url,
        places_url,
    })
}

/// A service on the internal network, at its base URL with a shared token: the variables of both.
struct InternalService {
    url: &'static str,
    /// What the URL must be, for whoever got it wrong.
    url_is: &'static str,
    token: &'static str,
    token_file: &'static str,
}

impl InternalService {
    /// `None` while its URL is empty.
    fn read(
        &self,
        get: &impl Fn(&str) -> Option<String>,
    ) -> Result<Option<(String, Secret<String>)>, ConfigError> {
        let Some(url) = get(self.url)
            .map(|v| v.trim().trim_end_matches('/').to_owned())
            .filter(|v| !v.is_empty())
        else {
            return Ok(None);
        };
        if !is_base_url(&url) {
            return Err(ConfigError::Invalid {
                key: self.url,
                reason: self.url_is.into(),
            });
        }
        let token = secret_from(get, self.token, self.token_file)?.ok_or(ConfigError::Missing(self.token))?;
        if token.trim().len() < 32 {
            return Err(ConfigError::Invalid {
                key: self.token,
                reason: "must be at least 32 characters".into(),
            });
        }
        Ok(Some((url, Secret::new(token.trim().to_owned()))))
    }
}

fn voice_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<VoiceConfig>, ConfigError> {
    let service = InternalService {
        url: "BRAGNAN_VOICE_URL",
        url_is: "must be the voice service's base URL, such as http://voice:8096",
        token: "BRAGNAN_VOICE_TOKEN",
        token_file: "BRAGNAN_VOICE_TOKEN_FILE",
    };
    Ok(service.read(get)?.map(|(url, token)| VoiceConfig { url, token }))
}

fn tunnels_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<TunnelsConfig>, ConfigError> {
    let service = InternalService {
        url: "BRAGNAN_TUNNELS_URL",
        url_is: "must be the base URL of the tunnels service, such as http://tunnels:8098",
        token: "BRAGNAN_TUNNELS_TOKEN",
        token_file: "BRAGNAN_TUNNELS_TOKEN_FILE",
    };
    Ok(service
        .read(get)?
        .map(|(url, token)| TunnelsConfig { url, token }))
}

fn local_models_from(
    get: &impl Fn(&str) -> Option<String>,
) -> Result<Option<LocalModelsConfig>, ConfigError> {
    let service = InternalService {
        url: "BRAGNAN_LOCAL_MODELS_URL",
        url_is: "must be the base URL of the local models service, such as http://models:8080",
        token: "BRAGNAN_LOCAL_MODELS_TOKEN",
        token_file: "BRAGNAN_LOCAL_MODELS_TOKEN_FILE",
    };
    let Some((url, token)) = service.read(get)? else {
        return Ok(None);
    };
    let memory_mb = match get("BRAGNAN_LOCAL_MODELS_MEMORY").filter(|v| !v.trim().is_empty()) {
        Some(v) => megabytes(&v).ok_or(ConfigError::Invalid {
            key: "BRAGNAN_LOCAL_MODELS_MEMORY",
            reason: "must be an amount of memory, such as 12g or 12288m".into(),
        })?,
        None => None,
    };
    Ok(Some(LocalModelsConfig {
        url,
        token,
        memory_mb,
    }))
}

/// An amount of memory as Docker Compose takes it (`12g`, `12288m`), in megabytes; `0` is no limit.
fn megabytes(text: &str) -> Option<Option<u64>> {
    let t = text.trim().to_ascii_lowercase();
    let t = t.strip_suffix('b').unwrap_or(&t);
    let (digits, bytes) = match t.chars().last()? {
        'g' => (&t[..t.len() - 1], 1024 * 1024 * 1024),
        'm' => (&t[..t.len() - 1], 1024 * 1024),
        'k' => (&t[..t.len() - 1], 1024),
        _ => (t, 1),
    };
    let n: u64 = digits.parse().ok()?;
    let mb = n.checked_mul(bytes)? / (1024 * 1024);
    Some((mb > 0).then_some(mb))
}

fn telegram_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<TelegramConfig>, ConfigError> {
    let Some(token) = secret_from(
        get,
        "BRAGNAN_TELEGRAM_BOT_TOKEN",
        "BRAGNAN_TELEGRAM_BOT_TOKEN_FILE",
    )?
    else {
        return Ok(None);
    };
    // BotFather tokens are `<bot id>:<secret>`; the token is put in request paths, so nothing else.
    let valid = token.split_once(':').is_some_and(|(id, rest)| {
        !id.is_empty()
            && id.chars().all(|c| c.is_ascii_digit())
            && !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    });
    if !valid {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_TELEGRAM_BOT_TOKEN",
            reason: "not a bot token from BotFather".into(),
        });
    }
    let webhook_secret = secret_from(
        get,
        "BRAGNAN_TELEGRAM_WEBHOOK_SECRET",
        "BRAGNAN_TELEGRAM_WEBHOOK_SECRET_FILE",
    )?;
    let bad_secret = |w: &str| {
        !(16..=256).contains(&w.len())
            || !w
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    if webhook_secret.as_deref().is_some_and(bad_secret) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_TELEGRAM_WEBHOOK_SECRET",
            reason: "16 to 256 letters, digits, _ or -".into(),
        });
    }
    Ok(Some(TelegramConfig {
        token: Secret::new(token),
        webhook_secret: webhook_secret.map(Secret::new),
        topics: match get("BRAGNAN_TELEGRAM_TOPICS") {
            Some(v) if !v.trim().is_empty() => Some(parse_or(get, "BRAGNAN_TELEGRAM_TOPICS", false)?),
            _ => None,
        },
        api_url: api_url_from(get, "BRAGNAN_TELEGRAM_API_URL", "https://api.telegram.org", mode)?,
    }))
}

/// A token sent in a header: printable ASCII without spaces.
fn token_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    file_key: &'static str,
) -> Result<Option<Secret<String>>, ConfigError> {
    let Some(token) = secret_from(get, key, file_key)? else {
        return Ok(None);
    };
    let token = token.trim().to_owned();
    if token.is_empty() {
        return Ok(None);
    }
    if token.len() > 1024 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(ConfigError::Invalid {
            key,
            reason: "not a token".into(),
        });
    }
    Ok(Some(Secret::new(token)))
}

/// A token without which a configured chat app cannot work.
fn token_needed(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    file_key: &'static str,
) -> Result<Secret<String>, ConfigError> {
    token_from(get, key, file_key)?.ok_or(ConfigError::Missing(key))
}

/// The address of a server the administrator runs: HTTPS, or loopback outside production.
fn server_url_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    mode: Mode,
) -> Result<Option<String>, ConfigError> {
    if get(key).is_none_or(|v| v.trim().is_empty()) {
        return Ok(None);
    }
    api_url_from(get, key, "", mode).map(Some)
}

fn plain_from(get: &impl Fn(&str) -> Option<String>, key: &'static str) -> Option<String> {
    get(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn discord_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<DiscordConfig>, ConfigError> {
    let Some(token) = token_from(get, "BRAGNAN_DISCORD_BOT_TOKEN", "BRAGNAN_DISCORD_BOT_TOKEN_FILE")? else {
        return Ok(None);
    };
    Ok(Some(DiscordConfig {
        token,
        api_url: api_url_from(
            get,
            "BRAGNAN_DISCORD_API_URL",
            "https://discord.com/api/v10",
            mode,
        )?,
    }))
}

fn slack_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<SlackConfig>, ConfigError> {
    let Some(bot_token) = token_from(get, "BRAGNAN_SLACK_BOT_TOKEN", "BRAGNAN_SLACK_BOT_TOKEN_FILE")? else {
        return Ok(None);
    };
    let app_token = token_needed(get, "BRAGNAN_SLACK_APP_TOKEN", "BRAGNAN_SLACK_APP_TOKEN_FILE")?;
    if !bot_token.expose().starts_with("xoxb-") {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_SLACK_BOT_TOKEN",
            reason: "a bot token starts with xoxb-".into(),
        });
    }
    if !app_token.expose().starts_with("xapp-") {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_SLACK_APP_TOKEN",
            reason: "an app-level token starts with xapp-".into(),
        });
    }
    Ok(Some(SlackConfig {
        bot_token,
        app_token,
        api_url: api_url_from(get, "BRAGNAN_SLACK_API_URL", "https://slack.com/api", mode)?,
    }))
}

fn mattermost_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<MattermostConfig>, ConfigError> {
    let Some(server_url) = server_url_from(get, "BRAGNAN_MATTERMOST_URL", mode)? else {
        return Ok(None);
    };
    Ok(Some(MattermostConfig {
        server_url,
        token: token_needed(
            get,
            "BRAGNAN_MATTERMOST_BOT_TOKEN",
            "BRAGNAN_MATTERMOST_BOT_TOKEN_FILE",
        )?,
    }))
}

fn rocket_chat_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<RocketChatConfig>, ConfigError> {
    let Some(server_url) = server_url_from(get, "BRAGNAN_ROCKETCHAT_URL", mode)? else {
        return Ok(None);
    };
    let user_id = plain_from(get, "BRAGNAN_ROCKETCHAT_USER_ID")
        .ok_or(ConfigError::Missing("BRAGNAN_ROCKETCHAT_USER_ID"))?;
    if user_id.len() > 64 || !user_id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_ROCKETCHAT_USER_ID",
            reason: "letters and digits".into(),
        });
    }
    Ok(Some(RocketChatConfig {
        server_url,
        user_id,
        token: token_needed(get, "BRAGNAN_ROCKETCHAT_TOKEN", "BRAGNAN_ROCKETCHAT_TOKEN_FILE")?,
    }))
}

fn zulip_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<ZulipConfig>, ConfigError> {
    let Some(server_url) = server_url_from(get, "BRAGNAN_ZULIP_URL", mode)? else {
        return Ok(None);
    };
    let email =
        plain_from(get, "BRAGNAN_ZULIP_BOT_EMAIL").ok_or(ConfigError::Missing("BRAGNAN_ZULIP_BOT_EMAIL"))?;
    if email.len() > 254 || !email.contains('@') || email.contains([':', ' ']) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_ZULIP_BOT_EMAIL",
            reason: "the bot's email address".into(),
        });
    }
    Ok(Some(ZulipConfig {
        server_url,
        email,
        api_key: token_needed(get, "BRAGNAN_ZULIP_API_KEY", "BRAGNAN_ZULIP_API_KEY_FILE")?,
    }))
}

fn matrix_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<MatrixConfig>, ConfigError> {
    let Some(homeserver_url) = server_url_from(get, "BRAGNAN_MATRIX_HOMESERVER_URL", mode)? else {
        return Ok(None);
    };
    Ok(Some(MatrixConfig {
        homeserver_url,
        access_token: token_needed(
            get,
            "BRAGNAN_MATRIX_ACCESS_TOKEN",
            "BRAGNAN_MATRIX_ACCESS_TOKEN_FILE",
        )?,
    }))
}

/// A GUID, as Microsoft writes ids.
fn guid_from(get: &impl Fn(&str) -> Option<String>, key: &'static str) -> Result<String, ConfigError> {
    let v = plain_from(get, key)
        .ok_or(ConfigError::Missing(key))?
        .to_ascii_lowercase();
    let groups: Vec<&str> = v.split('-').collect();
    let ok = groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12])
        && groups.iter().all(|g| g.chars().all(|c| c.is_ascii_hexdigit()));
    if !ok {
        return Err(ConfigError::Invalid {
            key,
            reason: "an id like 00000000-0000-0000-0000-000000000000".into(),
        });
    }
    Ok(v)
}

fn teams_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<TeamsConfig>, ConfigError> {
    if plain_from(get, "BRAGNAN_TEAMS_APP_ID").is_none() {
        return Ok(None);
    }
    Ok(Some(TeamsConfig {
        app_id: guid_from(get, "BRAGNAN_TEAMS_APP_ID")?,
        app_password: token_needed(
            get,
            "BRAGNAN_TEAMS_APP_PASSWORD",
            "BRAGNAN_TEAMS_APP_PASSWORD_FILE",
        )?,
        tenant_id: guid_from(get, "BRAGNAN_TEAMS_TENANT_ID")?,
        login_url: subscription_url_from(
            get,
            "BRAGNAN_TEAMS_LOGIN_URL",
            "https://login.microsoftonline.com",
            mode,
        )?,
        openid_url: subscription_url_from(
            get,
            "BRAGNAN_TEAMS_OPENID_URL",
            "https://login.botframework.com/v1/.well-known/openidconfiguration",
            mode,
        )?,
    }))
}

fn google_chat_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<GoogleChatConfig>, ConfigError> {
    const KEY: &str = "BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT";
    let Some(json) = secret_from(get, KEY, "BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT_FILE")? else {
        return Ok(None);
    };
    if json.trim().is_empty() {
        return Ok(None);
    }
    let invalid = |reason: &str| ConfigError::Invalid {
        key: KEY,
        reason: reason.into(),
    };
    let key: serde_json::Value =
        serde_json::from_str(&json).map_err(|_| invalid("the JSON key of a service account"))?;
    let email = key["client_email"].as_str().unwrap_or_default();
    let ok = key["type"].as_str() == Some("service_account")
        && key["private_key"]
            .as_str()
            .is_some_and(|k| k.contains("BEGIN PRIVATE KEY"))
        && email.contains('@')
        && email.len() <= 254
        && !email.contains([' ', ':']);
    if !ok {
        return Err(invalid("the JSON key of a service account"));
    }
    Ok(Some(GoogleChatConfig {
        client_email: email.to_owned(),
        service_account: Secret::new(json),
        api_url: subscription_url_from(
            get,
            "BRAGNAN_GOOGLE_CHAT_API_URL",
            "https://chat.googleapis.com",
            mode,
        )?,
        token_url: subscription_url_from(
            get,
            "BRAGNAN_GOOGLE_CHAT_TOKEN_URL",
            "https://oauth2.googleapis.com/token",
            mode,
        )?,
        certs_url: subscription_url_from(
            get,
            "BRAGNAN_GOOGLE_CHAT_CERTS_URL",
            "https://www.googleapis.com/oauth2/v3/certs",
            mode,
        )?,
    }))
}

fn messenger_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<MessengerConfig>, ConfigError> {
    let Some(page_id) = plain_from(get, "BRAGNAN_MESSENGER_PAGE_ID") else {
        return Ok(None);
    };
    if page_id.len() > 30 || !page_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_MESSENGER_PAGE_ID",
            reason: "digits only".into(),
        });
    }
    Ok(Some(MessengerConfig {
        page_id,
        page_token: token_needed(
            get,
            "BRAGNAN_MESSENGER_PAGE_TOKEN",
            "BRAGNAN_MESSENGER_PAGE_TOKEN_FILE",
        )?,
        app_secret: token_needed(
            get,
            "BRAGNAN_MESSENGER_APP_SECRET",
            "BRAGNAN_MESSENGER_APP_SECRET_FILE",
        )?,
        verify_token: token_needed(
            get,
            "BRAGNAN_MESSENGER_VERIFY_TOKEN",
            "BRAGNAN_MESSENGER_VERIFY_TOKEN_FILE",
        )?,
        api_url: api_url_from(
            get,
            "BRAGNAN_MESSENGER_API_URL",
            "https://graph.facebook.com/v23.0",
            mode,
        )?,
    }))
}

fn line_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<LineConfig>, ConfigError> {
    let Some(channel_token) = token_from(
        get,
        "BRAGNAN_LINE_CHANNEL_TOKEN",
        "BRAGNAN_LINE_CHANNEL_TOKEN_FILE",
    )?
    else {
        return Ok(None);
    };
    Ok(Some(LineConfig {
        channel_token,
        channel_secret: token_needed(
            get,
            "BRAGNAN_LINE_CHANNEL_SECRET",
            "BRAGNAN_LINE_CHANNEL_SECRET_FILE",
        )?,
        api_url: api_url_from(get, "BRAGNAN_LINE_API_URL", "https://api.line.me", mode)?,
    }))
}

fn viber_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<ViberConfig>, ConfigError> {
    let Some(token) = token_from(get, "BRAGNAN_VIBER_TOKEN", "BRAGNAN_VIBER_TOKEN_FILE")? else {
        return Ok(None);
    };
    Ok(Some(ViberConfig {
        token,
        api_url: api_url_from(get, "BRAGNAN_VIBER_API_URL", "https://chatapi.viber.com/pa", mode)?,
    }))
}

fn sms_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<SmsConfig>, ConfigError> {
    let Some(account_sid) = plain_from(get, "BRAGNAN_TWILIO_ACCOUNT_SID") else {
        return Ok(None);
    };
    let sid = |v: &str, prefix: &str| {
        v.len() == 34 && v.starts_with(prefix) && v[2..].chars().all(|c| c.is_ascii_hexdigit())
    };
    if !sid(&account_sid, "AC") {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_TWILIO_ACCOUNT_SID",
            reason: "AC followed by 32 hexadecimal digits".into(),
        });
    }
    let from = plain_from(get, "BRAGNAN_TWILIO_FROM").ok_or(ConfigError::Missing("BRAGNAN_TWILIO_FROM"))?;
    let number = from.len() <= 16
        && from.len() >= 8
        && from.starts_with('+')
        && from[1..].chars().all(|c| c.is_ascii_digit());
    if !number && !sid(&from, "MG") {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_TWILIO_FROM",
            reason: "a number with its country code (+15550001111) or a Messaging Service (MG…)".into(),
        });
    }
    Ok(Some(SmsConfig {
        account_sid,
        auth_token: token_needed(get, "BRAGNAN_TWILIO_AUTH_TOKEN", "BRAGNAN_TWILIO_AUTH_TOKEN_FILE")?,
        from,
        api_url: api_url_from(get, "BRAGNAN_TWILIO_API_URL", "https://api.twilio.com", mode)?,
    }))
}

/// A number with its country code: `+` and 7 to 15 digits.
fn is_e164(v: &str) -> bool {
    v.strip_prefix('+')
        .is_some_and(|d| (7..=15).contains(&d.len()) && d.chars().all(|c| c.is_ascii_digit()))
}

fn signal_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<SignalConfig>, ConfigError> {
    let Some(url) = plain_from(get, "BRAGNAN_SIGNAL_URL").map(|u| u.trim_end_matches('/').to_owned()) else {
        return Ok(None);
    };
    if !is_base_url(&url) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_SIGNAL_URL",
            reason: "must be an http:// or https:// address, such as http://signal:8080".into(),
        });
    }
    let account =
        plain_from(get, "BRAGNAN_SIGNAL_ACCOUNT").ok_or(ConfigError::Missing("BRAGNAN_SIGNAL_ACCOUNT"))?;
    if !is_e164(&account) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_SIGNAL_ACCOUNT",
            reason: "a number with its country code, such as +15550001111".into(),
        });
    }
    Ok(Some(SignalConfig { url, account }))
}

/// A host name or address, without a port or anything else.
fn is_host(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 253
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

/// TLS, unless a test server outside production says otherwise.
fn tls_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    mode: Mode,
) -> Result<bool, ConfigError> {
    let tls = parse_or(get, key, true)?;
    if !tls && mode == Mode::Production {
        return Err(ConfigError::Invalid {
            key,
            reason: "only tests may turn TLS off".into(),
        });
    }
    Ok(tls)
}

fn irc_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<IrcConfig>, ConfigError> {
    let Some(server) = plain_from(get, "BRAGNAN_IRC_SERVER") else {
        return Ok(None);
    };
    if !is_host(&server) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_IRC_SERVER",
            reason: "the server's name, such as irc.libera.chat".into(),
        });
    }
    // RFC 2812's nickname characters; networks allow up to 30 or so.
    let name = |v: &str| {
        (1..=30).contains(&v.len())
            && !v.starts_with(|c: char| c.is_ascii_digit() || c == '-')
            && v.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-[]\\`_^{|}".contains(c))
    };
    let nick = plain_from(get, "BRAGNAN_IRC_NICK").ok_or(ConfigError::Missing("BRAGNAN_IRC_NICK"))?;
    if !name(&nick) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_IRC_NICK",
            reason: "letters, digits and - [ ] \\ ` _ ^ { | }, not starting with a digit".into(),
        });
    }
    let account = plain_from(get, "BRAGNAN_IRC_ACCOUNT").unwrap_or_else(|| nick.clone());
    if !name(&account) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_IRC_ACCOUNT",
            reason: "the services account's name".into(),
        });
    }
    let contact =
        plain_from(get, "BRAGNAN_IRC_CONTACT").ok_or(ConfigError::Missing("BRAGNAN_IRC_CONTACT"))?;
    if contact.chars().count() > 80 || contact.chars().any(char::is_control) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_IRC_CONTACT",
            reason: "at most 80 characters on one line".into(),
        });
    }
    Ok(Some(IrcConfig {
        server,
        port: parse_or(get, "BRAGNAN_IRC_PORT", 6697u16)?,
        tls: tls_from(get, "BRAGNAN_IRC_TLS", mode)?,
        nick,
        account,
        password: token_needed(get, "BRAGNAN_IRC_PASSWORD", "BRAGNAN_IRC_PASSWORD_FILE")?,
        contact,
    }))
}

fn xmpp_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<XmppConfig>, ConfigError> {
    let Some(jid) = plain_from(get, "BRAGNAN_XMPP_JID") else {
        return Ok(None);
    };
    let bare = jid.split_once('@').is_some_and(|(local, domain)| {
        (1..=1023).contains(&local.len())
            && !local.contains(['"', '&', '\'', '/', ':', '<', '>', '@', ' '])
            && is_host(domain)
            && !domain.contains(':')
    });
    if !bare || jid.contains('/') {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_XMPP_JID",
            reason: "the account's address, name@domain".into(),
        });
    }
    let server = plain_from(get, "BRAGNAN_XMPP_SERVER");
    if let Some(s) = &server {
        let (host, port) = match s.rsplit_once(':') {
            Some((h, p)) if !h.ends_with(':') && !p.contains(']') => (h, Some(p)),
            _ => (s.as_str(), None),
        };
        if !is_host(host) || port.is_some_and(|p| p.parse::<u16>().is_err()) {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_XMPP_SERVER",
                reason: "a host name, with a port if needed (xmpp.example.org:5222)".into(),
            });
        }
    }
    Ok(Some(XmppConfig {
        jid,
        password: token_needed(get, "BRAGNAN_XMPP_PASSWORD", "BRAGNAN_XMPP_PASSWORD_FILE")?,
        server,
        direct_tls: parse_or(get, "BRAGNAN_XMPP_DIRECT_TLS", false)?,
        tls: tls_from(get, "BRAGNAN_XMPP_TLS", mode)?,
    }))
}

fn nextcloud_talk_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<NextcloudTalkConfig>, ConfigError> {
    let Some(url) = server_url_from(get, "BRAGNAN_NEXTCLOUD_TALK_URL", mode)? else {
        return Ok(None);
    };
    let secret = token_needed(
        get,
        "BRAGNAN_NEXTCLOUD_TALK_SECRET",
        "BRAGNAN_NEXTCLOUD_TALK_SECRET_FILE",
    )?;
    // Talk takes a secret of 40 to 128 characters.
    if !(40..=128).contains(&secret.expose().len()) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_NEXTCLOUD_TALK_SECRET",
            reason: "40 to 128 characters".into(),
        });
    }
    Ok(Some(NextcloudTalkConfig { url, secret }))
}

fn zalo_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<ZaloConfig>, ConfigError> {
    let Some(token) = token_from(get, "BRAGNAN_ZALO_BOT_TOKEN", "BRAGNAN_ZALO_BOT_TOKEN_FILE")? else {
        return Ok(None);
    };
    // The token is part of every address of the API: `<bot id>:<key>`.
    let shape = token.expose().split_once(':').is_some_and(|(id, key)| {
        !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_digit())
            && !key.is_empty()
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    });
    if !shape {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_ZALO_BOT_TOKEN",
            reason: "the token Zalo Bot Creator gives, digits:key".into(),
        });
    }
    Ok(Some(ZaloConfig {
        token,
        api_url: api_url_from(
            get,
            "BRAGNAN_ZALO_API_URL",
            "https://bot-api.zaloplatforms.com",
            mode,
        )?,
    }))
}

fn ntfy_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<NtfyConfig>, ConfigError> {
    let Some(url) = server_url_from(get, "BRAGNAN_NTFY_URL", mode)? else {
        return Ok(None);
    };
    let token = token_from(get, "BRAGNAN_NTFY_TOKEN", "BRAGNAN_NTFY_TOKEN_FILE")?;
    // An access token is `tk_` and 29 letters and digits.
    if let Some(t) = &token {
        let t = t.expose();
        if !(t.len() == 32 && t.starts_with("tk_") && t[3..].bytes().all(|b| b.is_ascii_alphanumeric())) {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_NTFY_TOKEN",
                reason: "an access token of ntfy, tk_ and 29 letters and digits".into(),
            });
        }
    }
    Ok(Some(NtfyConfig { url, token }))
}

fn pushover_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<PushoverConfig>, ConfigError> {
    let Some(token) = token_from(
        get,
        "BRAGNAN_PUSHOVER_APP_TOKEN",
        "BRAGNAN_PUSHOVER_APP_TOKEN_FILE",
    )?
    else {
        return Ok(None);
    };
    let t = token.expose();
    if !(t.len() == 30 && t.bytes().all(|b| b.is_ascii_alphanumeric())) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_PUSHOVER_APP_TOKEN",
            reason: "the application's API token, 30 letters and digits".into(),
        });
    }
    Ok(Some(PushoverConfig {
        token,
        api_url: api_url_from(get, "BRAGNAN_PUSHOVER_API_URL", "https://api.pushover.net", mode)?,
    }))
}

/// An identifier a service gives (an app ID, a client ID): letters, digits, `_`, `-` and `.`.
fn identifier_from(get: &impl Fn(&str) -> Option<String>, key: &'static str) -> Result<String, ConfigError> {
    let v = plain_from(get, key).ok_or(ConfigError::Missing(key))?;
    if v.len() > 128
        || !v
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
    {
        return Err(ConfigError::Invalid {
            key,
            reason: "letters, digits, '_', '-' and '.'".into(),
        });
    }
    Ok(v)
}

fn feishu_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<FeishuConfig>, ConfigError> {
    if plain_from(get, "BRAGNAN_FEISHU_APP_ID").is_none() {
        return Ok(None);
    }
    let site = match plain_from(get, "BRAGNAN_FEISHU_SITE").as_deref() {
        None | Some("feishu") => FeishuSite::Feishu,
        Some("lark") => FeishuSite::Lark,
        Some(_) => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_FEISHU_SITE",
                reason: "feishu or lark".into(),
            });
        }
    };
    let default = match site {
        FeishuSite::Feishu => "https://open.feishu.cn",
        FeishuSite::Lark => "https://open.larksuite.com",
    };
    let api_url = subscription_url_from(get, "BRAGNAN_FEISHU_API_URL", default, mode)?;
    let moved = api_url != default;
    let token_url = match site {
        FeishuSite::Feishu if moved => format!("{api_url}/oauth/v3/token"),
        FeishuSite::Feishu => "https://accounts.feishu.cn/oauth/v3/token".to_owned(),
        FeishuSite::Lark => format!("{api_url}/open-apis/auth/v3/tenant_access_token/internal"),
    };
    Ok(Some(FeishuConfig {
        site,
        app_id: identifier_from(get, "BRAGNAN_FEISHU_APP_ID")?,
        app_secret: token_needed(get, "BRAGNAN_FEISHU_APP_SECRET", "BRAGNAN_FEISHU_APP_SECRET_FILE")?,
        encrypt_key: token_needed(
            get,
            "BRAGNAN_FEISHU_ENCRYPT_KEY",
            "BRAGNAN_FEISHU_ENCRYPT_KEY_FILE",
        )?,
        verification_token: token_needed(
            get,
            "BRAGNAN_FEISHU_VERIFICATION_TOKEN",
            "BRAGNAN_FEISHU_VERIFICATION_TOKEN_FILE",
        )?,
        api_url,
        token_url,
    }))
}

fn wecom_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<WecomConfig>, ConfigError> {
    if plain_from(get, "BRAGNAN_WECOM_BOT_ID").is_none() {
        return Ok(None);
    }
    let url = match plain_from(get, "BRAGNAN_WECOM_URL") {
        None => "wss://openws.work.weixin.qq.com".to_owned(),
        Some(_) if mode == Mode::Production => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_WECOM_URL",
                reason: "only tests may move this service; leave it unset".into(),
            });
        }
        Some(u) if u.starts_with("ws://") && is_loopback_url(&u.replacen("ws://", "http://", 1)) => u,
        Some(_) => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_WECOM_URL",
                reason: "a ws:// address on this computer".into(),
            });
        }
    };
    Ok(Some(WecomConfig {
        bot_id: identifier_from(get, "BRAGNAN_WECOM_BOT_ID")?,
        secret: token_needed(get, "BRAGNAN_WECOM_BOT_SECRET", "BRAGNAN_WECOM_BOT_SECRET_FILE")?,
        url,
    }))
}

fn dingtalk_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<DingtalkConfig>, ConfigError> {
    if plain_from(get, "BRAGNAN_DINGTALK_CLIENT_ID").is_none() {
        return Ok(None);
    }
    let client_id = identifier_from(get, "BRAGNAN_DINGTALK_CLIENT_ID")?;
    let robot_code = match plain_from(get, "BRAGNAN_DINGTALK_ROBOT_CODE") {
        Some(_) => identifier_from(get, "BRAGNAN_DINGTALK_ROBOT_CODE")?,
        None => client_id.clone(),
    };
    Ok(Some(DingtalkConfig {
        client_id,
        client_secret: token_needed(
            get,
            "BRAGNAN_DINGTALK_CLIENT_SECRET",
            "BRAGNAN_DINGTALK_CLIENT_SECRET_FILE",
        )?,
        robot_code,
        api_url: subscription_url_from(get, "BRAGNAN_DINGTALK_API_URL", "https://api.dingtalk.com", mode)?,
    }))
}

fn whatsapp_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<WhatsAppConfig>, ConfigError> {
    let Some(phone_number_id) = get("BRAGNAN_WHATSAPP_PHONE_NUMBER_ID")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    if !phone_number_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_WHATSAPP_PHONE_NUMBER_ID",
            reason: "digits only".into(),
        });
    }
    let required = |key: &'static str, file: &'static str| -> Result<Secret<String>, ConfigError> {
        secret_from(get, key, file)?
            .map(Secret::new)
            .ok_or(ConfigError::Missing(key))
    };
    let access_token = required(
        "BRAGNAN_WHATSAPP_ACCESS_TOKEN",
        "BRAGNAN_WHATSAPP_ACCESS_TOKEN_FILE",
    )?;
    let app_secret = required("BRAGNAN_WHATSAPP_APP_SECRET", "BRAGNAN_WHATSAPP_APP_SECRET_FILE")?;
    let verify_token = required(
        "BRAGNAN_WHATSAPP_VERIFY_TOKEN",
        "BRAGNAN_WHATSAPP_VERIFY_TOKEN_FILE",
    )?;
    let number = get("BRAGNAN_WHATSAPP_NUMBER")
        .map(|v| v.chars().filter(char::is_ascii_digit).collect::<String>())
        .filter(|v| !v.is_empty());
    let template = match get("BRAGNAN_WHATSAPP_TEMPLATE")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    {
        None => None,
        Some(v) => {
            let (name, lang) = v.split_once(':').ok_or(ConfigError::Invalid {
                key: "BRAGNAN_WHATSAPP_TEMPLATE",
                reason: "expected name:language".into(),
            })?;
            let ok = |s: &str, extra: char| {
                !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == extra)
            };
            if !ok(name, '_') || !ok(&lang.to_ascii_lowercase(), '_') {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_WHATSAPP_TEMPLATE",
                    reason: "expected name:language".into(),
                });
            }
            Some((name.to_owned(), lang.to_owned()))
        }
    };
    Ok(Some(WhatsAppConfig {
        phone_number_id,
        access_token,
        app_secret,
        verify_token,
        number,
        template,
        api_url: api_url_from(
            get,
            "BRAGNAN_WHATSAPP_API_URL",
            "https://graph.facebook.com/v23.0",
            mode,
        )?,
    }))
}

struct OAuthKeys {
    client_id: &'static str,
    secret: &'static str,
    secret_file: &'static str,
    auth: &'static str,
    token: &'static str,
    revoke: &'static str,
}

fn oauth_app_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
    keys: OAuthKeys,
    defaults: (String, String, Option<String>),
) -> Result<Option<OAuthAppConfig>, ConfigError> {
    let Some(client_id) = get(keys.client_id)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    let client_secret =
        secret_from(get, keys.secret, keys.secret_file)?.ok_or(ConfigError::Missing(keys.secret))?;
    let revoke_url = match get(keys.revoke).filter(|v| !v.trim().is_empty()) {
        Some(_) => Some(api_url_from(get, keys.revoke, "", mode)?),
        None => defaults.2,
    };
    Ok(Some(OAuthAppConfig {
        client_id,
        client_secret: Secret::new(client_secret),
        auth_url: api_url_from(get, keys.auth, &defaults.0, mode)?,
        token_url: api_url_from(get, keys.token, &defaults.1, mode)?,
        revoke_url,
    }))
}

fn oidc_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<OidcConfig>, ConfigError> {
    let Some(issuer) = get("BRAGNAN_OIDC_ISSUER").filter(|v| !v.trim().is_empty()) else {
        return Ok(None);
    };
    let issuer = issuer.trim().to_owned();
    let https = issuer.starts_with("https://");
    let local = issuer.starts_with("http://") && is_loopback_url(&issuer);
    if !(https || (local && mode != Mode::Production)) {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_OIDC_ISSUER",
            reason: "must be an https:// URL".into(),
        });
    }
    let client_id = get("BRAGNAN_OIDC_CLIENT_ID")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .ok_or(ConfigError::Missing("BRAGNAN_OIDC_CLIENT_ID"))?;
    let client_secret = secret_from(
        get,
        "BRAGNAN_OIDC_CLIENT_SECRET",
        "BRAGNAN_OIDC_CLIENT_SECRET_FILE",
    )?;
    let scopes = get("BRAGNAN_OIDC_SCOPES")
        .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "openid email profile".into());
    if !scopes.split(' ').any(|s| s == "openid") {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_OIDC_SCOPES",
            reason: "must include openid".into(),
        });
    }
    // Compared byte for byte with the token's `sub`, so it is not trimmed beyond the line end.
    let owner_subject = get("BRAGNAN_OIDC_OWNER_SUBJECT")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    if owner_subject
        .as_deref()
        .is_some_and(|v| v.chars().count() > 255 || v.chars().any(char::is_control))
    {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_OIDC_OWNER_SUBJECT",
            reason: "must be at most 255 characters, without control characters".into(),
        });
    }
    Ok(Some(OidcConfig {
        issuer,
        client_id,
        client_secret: client_secret.map(Secret::new),
        name: get("BRAGNAN_OIDC_NAME")
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "single sign-on".into()),
        scopes,
        link_by_email: parse_or(get, "BRAGNAN_OIDC_LINK_BY_EMAIL", false)?,
        owner_subject,
        create_accounts: parse_or(get, "BRAGNAN_OIDC_CREATE_ACCOUNTS", false)?,
        groups_claim: plain_from(get, "BRAGNAN_OIDC_GROUPS_CLAIM").unwrap_or_else(|| "groups".into()),
    }))
}

fn saml_from(get: &impl Fn(&str) -> Option<String>, mode: Mode) -> Result<Option<SamlConfig>, ConfigError> {
    let xml = secret_from(get, "BRAGNAN_SAML_METADATA", "BRAGNAN_SAML_METADATA_FILE")?
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let metadata = match (plain_from(get, "BRAGNAN_SAML_METADATA_URL"), xml) {
        (None, None) => return Ok(None),
        (Some(url), _) => {
            let local = url.starts_with("http://") && is_loopback_url(&url);
            // Who can change this file signs in as anybody: never in the clear.
            if !(url.starts_with("https://") || (local && mode != Mode::Production)) {
                return Err(ConfigError::Invalid {
                    key: "BRAGNAN_SAML_METADATA_URL",
                    reason: "must be an https:// URL".into(),
                });
            }
            SamlMetadata::Url(url)
        }
        (None, Some(xml)) if xml.starts_with('<') => SamlMetadata::Xml(xml),
        (None, Some(_)) => {
            return Err(ConfigError::Invalid {
                key: "BRAGNAN_SAML_METADATA",
                reason: "must be the XML file of the provider".into(),
            });
        }
    };
    Ok(Some(SamlConfig {
        metadata,
        name: plain_from(get, "BRAGNAN_SAML_NAME").unwrap_or_else(|| "single sign-on".into()),
        link_by_email: parse_or(get, "BRAGNAN_SAML_LINK_BY_EMAIL", false)?,
        create_accounts: parse_or(get, "BRAGNAN_SAML_CREATE_ACCOUNTS", false)?,
    }))
}

fn number_within(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    default: u32,
    least: u32,
    most: u32,
) -> Result<u32, ConfigError> {
    let n: u32 = parse_or(get, key, default)?;
    if (least..=most).contains(&n) {
        Ok(n)
    } else {
        Err(ConfigError::Invalid {
            key,
            reason: format!("must be between {least} and {most}"),
        })
    }
}

fn robot_check_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<RobotCheck>, ConfigError> {
    let invalid = |key, reason: &str| ConfigError::Invalid {
        key,
        reason: reason.into(),
    };
    let service = match plain_from(get, "BRAGNAN_ROBOT_CHECK").as_deref() {
        None | Some("off") => return Ok(None),
        Some(name) => RobotService::ALL
            .into_iter()
            .find(|s| s.as_str() == name)
            .ok_or_else(|| {
                invalid(
                    "BRAGNAN_ROBOT_CHECK",
                    "must be off, own, turnstile, hcaptcha, recaptcha or friendly_captcha",
                )
            })?,
    };
    let only_after_failures = match plain_from(get, "BRAGNAN_ROBOT_CHECK_WHEN").as_deref() {
        None | Some("after_failures") => true,
        Some("always") => false,
        Some(_) => {
            return Err(invalid(
                "BRAGNAN_ROBOT_CHECK_WHEN",
                "must be after_failures or always",
            ));
        }
    };
    let site_key = plain_from(get, "BRAGNAN_ROBOT_CHECK_SITE_KEY");
    let secret = secret_from(
        get,
        "BRAGNAN_ROBOT_CHECK_SECRET",
        "BRAGNAN_ROBOT_CHECK_SECRET_FILE",
    )?
    .map(|s| s.trim().to_owned())
    .filter(|s| !s.is_empty());
    if service != RobotService::Own {
        if site_key.is_none() {
            return Err(ConfigError::Missing("BRAGNAN_ROBOT_CHECK_SITE_KEY"));
        }
        if secret.is_none() {
            return Err(ConfigError::Missing("BRAGNAN_ROBOT_CHECK_SECRET"));
        }
    }
    Ok(Some(RobotCheck {
        service,
        site_key: site_key.unwrap_or_default(),
        secret: secret.map(Secret::new),
        only_after_failures,
        verify_url: api_url_from(get, "BRAGNAN_ROBOT_CHECK_VERIFY_URL", service.verify_url(), mode)?,
    }))
}

fn ldap_from(get: &impl Fn(&str) -> Option<String>) -> Result<Option<LdapConfig>, ConfigError> {
    let invalid = |key, reason: &str| ConfigError::Invalid {
        key,
        reason: reason.into(),
    };
    let Some(address) = plain_from(get, "BRAGNAN_LDAP_URL") else {
        return Ok(None);
    };
    let wrong = || {
        invalid(
            "BRAGNAN_LDAP_URL",
            "must be an ldaps:// or ldap:// address, such as ldaps://directory.example.org",
        )
    };
    let url = url::Url::parse(&address).map_err(|_| wrong())?;
    let host = url
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(wrong)?
        .to_owned();
    let only_a_host = matches!(url.path(), "" | "/")
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    if !only_a_host {
        return Err(wrong());
    }
    let clear = match plain_from(get, "BRAGNAN_LDAP_ENCRYPTION").as_deref() {
        None | Some("tls") => false,
        Some("none") => true,
        Some(_) => return Err(invalid("BRAGNAN_LDAP_ENCRYPTION", "must be tls or none")),
    };
    let (security, usual) = match (url.scheme(), clear) {
        ("ldaps", _) => (LdapSecurity::Tls, 636),
        ("ldap", false) => (LdapSecurity::StartTls, 389),
        ("ldap", true) => (LdapSecurity::None, 389),
        _ => return Err(wrong()),
    };
    let base_dn =
        plain_from(get, "BRAGNAN_LDAP_BASE_DN").ok_or(ConfigError::Missing("BRAGNAN_LDAP_BASE_DN"))?;
    let filter = plain_from(get, "BRAGNAN_LDAP_FILTER").unwrap_or_else(|| LDAP_FILTER.into());
    if !(filter.starts_with('(') && filter.ends_with(')') && filter.contains("{login}")) {
        return Err(invalid(
            "BRAGNAN_LDAP_FILTER",
            "must be an LDAP filter in parentheses, with {login} where the name typed goes",
        ));
    }
    let password = secret_from(
        get,
        "BRAGNAN_LDAP_BIND_PASSWORD",
        "BRAGNAN_LDAP_BIND_PASSWORD_FILE",
    )?;
    let bind = match (plain_from(get, "BRAGNAN_LDAP_BIND_DN"), password) {
        (Some(dn), Some(password)) => Some((dn, Secret::new(password))),
        // A directory answers "yes" to a name without a password: it would seem to work, and prove nothing.
        (Some(_), None) => return Err(ConfigError::Missing("BRAGNAN_LDAP_BIND_PASSWORD")),
        (None, _) => None,
    };
    Ok(Some(LdapConfig {
        host,
        port: url.port().unwrap_or(usual),
        security,
        bind,
        base_dn,
        filter,
        ca_certificate: secret_from(
            get,
            "BRAGNAN_LDAP_CA_CERTIFICATE",
            "BRAGNAN_LDAP_CA_CERTIFICATE_FILE",
        )?
        .filter(|v| !v.trim().is_empty()),
        name: plain_from(get, "BRAGNAN_LDAP_NAME").unwrap_or_else(|| "LDAP".into()),
        link_by_email: parse_or(get, "BRAGNAN_LDAP_LINK_BY_EMAIL", false)?,
        create_accounts: parse_or(get, "BRAGNAN_LDAP_CREATE_ACCOUNTS", false)?,
    }))
}

fn managed_provider_from(
    get: &impl Fn(&str) -> Option<String>,
    mode: Mode,
) -> Result<Option<ManagedProviderConfig>, ConfigError> {
    const URL: &str = "BRAGNAN_MANAGED_PROVIDER_URL";
    let Some(base_url) = get(URL).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let https = base_url.starts_with("https://");
    let local = base_url.starts_with("http://") && is_loopback_url(&base_url);
    let parsed = url::Url::parse(&base_url).ok();
    let plain = parsed
        .as_ref()
        .is_some_and(|u| u.query().is_none() && u.fragment().is_none() && u.username().is_empty());
    if !(https || (local && mode != Mode::Production)) || !plain {
        return Err(ConfigError::Invalid {
            key: URL,
            reason: "must be an https:// URL without a query or credentials".into(),
        });
    }
    let api_key = secret_from(
        get,
        "BRAGNAN_MANAGED_PROVIDER_KEY",
        "BRAGNAN_MANAGED_PROVIDER_KEY_FILE",
    )?
    .map(|k| k.trim().to_owned())
    .ok_or(ConfigError::Missing("BRAGNAN_MANAGED_PROVIDER_KEY"))?;
    if api_key.len() < 8
        || api_key.len() > 512
        || api_key.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_MANAGED_PROVIDER_KEY",
            reason: "must be 8 to 512 characters without spaces".into(),
        });
    }
    let name = get("BRAGNAN_MANAGED_PROVIDER_NAME")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "Included models".into());
    if name.chars().count() > 80 {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_MANAGED_PROVIDER_NAME",
            reason: "must be at most 80 characters".into(),
        });
    }
    let model = get("BRAGNAN_MANAGED_PROVIDER_MODEL")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    if model
        .as_deref()
        .is_some_and(|m| m.len() > 200 || m.chars().any(char::is_control))
    {
        return Err(ConfigError::Invalid {
            key: "BRAGNAN_MANAGED_PROVIDER_MODEL",
            reason: "must be at most 200 characters".into(),
        });
    }
    let model_for = |key: &'static str| -> Result<Option<String>, ConfigError> {
        let model = get(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        if model
            .as_deref()
            .is_some_and(|m| m.len() > 200 || m.chars().any(char::is_control))
        {
            return Err(ConfigError::Invalid {
                key,
                reason: "must be at most 200 characters".into(),
            });
        }
        Ok(model)
    };
    let profiles = ManagedProfileModels {
        economical: model_for("BRAGNAN_MANAGED_PROVIDER_MODEL_ECONOMICAL")?,
        balanced: model_for("BRAGNAN_MANAGED_PROVIDER_MODEL_BALANCED")?,
        performance: model_for("BRAGNAN_MANAGED_PROVIDER_MODEL_PERFORMANCE")?,
        light: model_for("BRAGNAN_MANAGED_PROVIDER_MODEL_LIGHT")?,
    };
    Ok(Some(ManagedProviderConfig {
        base_url,
        api_key: Secret::new(api_key),
        name,
        model,
        profiles,
    }))
}

/// A comma-separated list of `http(s)://host[:port]` origins (no path, query or credentials),
/// normalized like a browser origin (default ports dropped).
fn origins_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
) -> Result<Vec<String>, ConfigError> {
    let mut out: Vec<String> = Vec::new();
    for raw in get(key).unwrap_or_default().split(',') {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let invalid = |reason: &str| ConfigError::Invalid {
            key,
            reason: format!("'{raw}': {reason}"),
        };
        let url = url::Url::parse(raw).map_err(|_| invalid("not a URL"))?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err(invalid("must be an http:// or https:// address"));
        }
        if !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(invalid("only scheme, host and port are allowed"));
        }
        let origin = url.origin().ascii_serialization();
        if !out.contains(&origin) {
            out.push(origin);
        }
    }
    Ok(out)
}

/// A comma-separated list of `host:port` pairs, lowercased (IPv6 hosts in brackets).
fn networks_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
) -> Result<Vec<Network>, ConfigError> {
    get(key)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|raw| !raw.is_empty())
        .map(|raw| {
            raw.parse().map_err(|()| ConfigError::Invalid {
                key,
                reason: format!("'{raw}': expected an address or a network such as 203.0.113.0/24"),
            })
        })
        .collect()
}

fn host_ports_from(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
) -> Result<Vec<String>, ConfigError> {
    let mut out: Vec<String> = Vec::new();
    for raw in get(key).unwrap_or_default().split(',') {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let invalid = || ConfigError::Invalid {
            key,
            reason: format!("'{raw}': expected host:port"),
        };
        let (host, port) = raw.rsplit_once(':').ok_or_else(invalid)?;
        let port: u16 = port.parse().map_err(|_| invalid())?;
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        let ok_host = !bare.is_empty()
            && (bare.parse::<std::net::IpAddr>().is_ok()
                || bare
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')));
        if port == 0 || !ok_host || (bare.contains(':') && !host.starts_with('[')) {
            return Err(invalid());
        }
        let pair = format!("{}:{port}", host.to_ascii_lowercase());
        if !out.contains(&pair) {
            out.push(pair);
        }
    }
    Ok(out)
}

fn is_loopback_url(url: &str) -> bool {
    let rest = url.trim_start_matches("http://");
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

fn parse_or<T: FromStr>(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    default: T,
) -> Result<T, ConfigError>
where
    T::Err: fmt::Display,
{
    match get(key) {
        None => Ok(default),
        Some(v) if v.trim().is_empty() => Ok(default),
        Some(v) => v.trim().parse().map_err(|e: T::Err| ConfigError::Invalid {
            key,
            reason: e.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|k| map.get(k).cloned())
    }

    #[test]
    fn deep_research_never_has_less_than_an_ordinary_request() {
        let mut limits = RequestLimits::DEFAULT;
        assert_eq!(limits.of(true), limits.research);
        limits.ordinary.tokens = 8_000_000;
        limits.ordinary.turns = 150;
        let deep = limits.of(true);
        assert_eq!((deep.tokens, deep.turns), (8_000_000, 150));
        assert_eq!((deep.actions, deep.minutes), (300, Some(120)));
        assert_eq!(limits.of(false), limits.ordinary);
    }

    #[test]
    fn the_kits_of_the_installer_are_a_list_of_names() {
        let kits = |value: &str| {
            cfg(&[
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_INSTALL_KITS", value),
            ])
            .map(|c| c.install_kits)
        };
        assert_eq!(kits("").unwrap_or_else(|e| panic!("{e}")), Vec::<String>::new());
        assert_eq!(
            kits(" data, maths,,data ").unwrap_or_else(|e| panic!("{e}")),
            ["data", "maths"]
        );
        assert!(kits("data;rm").is_err());
        assert!(kits("Data").is_err());
    }

    #[test]
    fn the_installer_says_whether_memory_search_gets_its_model() {
        let chosen = |value: &str| {
            cfg(&[
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_INSTALL_MEMORY_SEARCH", value),
            ])
            .map(|c| c.install_memory_search)
        };
        assert!(!chosen("").unwrap_or_else(|e| panic!("{e}")));
        assert!(!chosen("off").unwrap_or_else(|e| panic!("{e}")));
        assert!(chosen(" on ").unwrap_or_else(|e| panic!("{e}")));
        assert!(chosen("yes please").is_err());
    }

    #[test]
    fn the_installer_says_which_browser() {
        let chosen = |value: &str| {
            cfg(&[
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_INSTALL_BROWSER", value),
            ])
            .map(|c| c.install_browser)
        };
        assert_eq!(chosen("").unwrap_or_else(|e| panic!("{e}")), None);
        assert_eq!(
            chosen(" light ").unwrap_or_else(|e| panic!("{e}")).as_deref(),
            Some("light")
        );
        assert!(chosen("netscape").is_err());
    }

    #[test]
    fn the_browser_of_helpers_is_one_that_takes_less_or_the_same() {
        let read = |key: &'static str, value: &str| {
            cfg(&[
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                (key, value),
            ])
            .map(|c| c.install_helpers_browser)
        };
        let told = "BRAGNAN_INSTALL_HELPERS_BROWSER";
        assert_eq!(
            read(told, " same ").unwrap_or_else(|e| panic!("{e}")).as_deref(),
            Some("same")
        );
        assert_eq!(read(told, "").unwrap_or_else(|e| panic!("{e}")), None);
        assert!(read(told, "chrome").is_err());
    }

    #[test]
    fn the_helpers_that_suit_a_server_follow_its_size() {
        let of = RequestLimits::helpers_for;
        assert_eq!(of(3_900, 2), 2);
        assert_eq!(of(7_800, 4), 4);
        assert_eq!(of(15_800, 8), 8);
        assert_eq!(of(64_000, 4), 8, "few processors");
        assert_eq!(of(512_000, 64), 16);
        assert_eq!(of(0, 1), 2, "a server that does not say");
    }

    #[test]
    fn the_installer_says_how_the_home_screen_is_arranged() {
        let chosen = |value: &str| {
            cfg(&[
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_INSTALL_LAYOUT", value),
            ])
            .map(|c| c.install_layout)
        };
        assert_eq!(chosen("").unwrap_or_else(|e| panic!("{e}")), None);
        assert_eq!(
            chosen(" classic ").unwrap_or_else(|e| panic!("{e}")),
            Some("classic")
        );
        assert!(chosen("upside-down").is_err());
    }

    #[test]
    fn the_installer_says_which_features_are_on_or_off() {
        let chosen = |value: &str| {
            cfg(&[
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_INSTALL_FEATURES", value),
            ])
            .map(|c| c.install_features)
        };
        assert!(chosen("").unwrap_or_else(|e| panic!("{e}")).is_empty());
        assert_eq!(
            chosen(" browser, -wake_phrase,").unwrap_or_else(|e| panic!("{e}")),
            [("browser".to_owned(), true), ("wake_phrase".to_owned(), false)]
        );
        // One of another version does not keep the instance from starting.
        assert!(chosen("teleport").is_ok());
        assert!(chosen("browser;rm").is_err());
        assert!(chosen("-").is_err());
    }

    #[test]
    fn each_training_service_has_its_own_key() {
        let teaching = |pairs: &[(&str, &str)]| {
            let mut all = vec![
                ("BRAGNAN_MODE", "test"),
                ("DATABASE_URL", "postgres://x"),
                ("BRAGNAN_PUBLIC_URL", "http://localhost:3000"),
            ];
            all.extend_from_slice(pairs);
            cfg(&all).map(|c| c.teaching)
        };
        assert!(!teaching(&[]).unwrap_or_else(|e| panic!("{e}")).any());
        let both = teaching(&[
            ("BRAGNAN_TOGETHER_API_KEY", " t-key "),
            ("BRAGNAN_TUNING_LOCALAI_URL", "http://gpu.home:8080/"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let together = both.together.unwrap_or_else(|| panic!("together"));
        assert_eq!(
            (together.api_key.expose().as_str(), together.monthly_usd),
            ("t-key", 50)
        );
        let localai = both.localai.unwrap_or_else(|| panic!("localai"));
        // The key of one is never the key of the other.
        assert_eq!(
            (localai.url.as_str(), localai.api_key.is_none()),
            ("http://gpu.home:8080", true)
        );
        for wrong in [
            ("BRAGNAN_TUNING_LOCALAI_URL", "gpu.home"),
            ("BRAGNAN_TOGETHER_MONTHLY_USD", "0"),
        ] {
            assert!(teaching(&[wrong]).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn where_traces_go_is_read_from_the_settings() {
        let traces = |pairs: &[(&str, &str)]| {
            let mut all = vec![
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
            ];
            all.extend_from_slice(pairs);
            cfg(&all).map(|c| c.traces)
        };
        let headers = |t: &TracesConfig| -> Vec<(String, String)> {
            t.headers
                .iter()
                .map(|(n, v)| (n.clone(), v.expose().clone()))
                .collect()
        };
        // Nowhere by itself, nor with half of what a service needs.
        for half in [
            &[][..],
            &[
                ("BRAGNAN_TRACES", "off"),
                ("BRAGNAN_TRACES_URL", "http://collector:4318"),
            ][..],
            &[("BRAGNAN_TRACES", "otlp")][..],
            &[
                ("BRAGNAN_TRACES", "langfuse"),
                ("BRAGNAN_TRACES_URL", "https://cloud.langfuse.com"),
                ("BRAGNAN_TRACES_LANGFUSE_KEY", "sk-lf-1"),
            ][..],
        ] {
            let none = traces(half).unwrap_or_else(|e| panic!("{e}"));
            assert!(none.is_none(), "{half:?}");
        }
        let langfuse = traces(&[
            ("BRAGNAN_TRACES", "langfuse"),
            ("BRAGNAN_TRACES_URL", "https://cloud.langfuse.com/"),
            ("BRAGNAN_TRACES_LANGFUSE_PROJECT", "proj-1"),
            ("BRAGNAN_TRACES_LANGFUSE_KEY", " sk-lf-1 "),
        ])
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("no traces"));
        assert_eq!(
            langfuse.endpoint,
            "https://cloud.langfuse.com/api/public/otel/v1/traces"
        );
        let sent = headers(&langfuse);
        assert_eq!(sent[0], ("authorization".into(), "Bearer sk-lf-1".into()));
        assert_eq!(sent[1], ("langfuse-project-id".into(), "proj-1".into()));
        assert!(!format!("{langfuse:?}").contains("sk-lf-1"));

        // A collector asks for nothing; a service gives the whole address and the name of its header.
        for (given, header, endpoint) in [
            ("http://collector:4318", None, "http://collector:4318/v1/traces"),
            (
                "https://otlp.example.test/otlp/v1/traces",
                Some("Api-Key"),
                "https://otlp.example.test/otlp/v1/traces",
            ),
        ] {
            let mut of = vec![("BRAGNAN_TRACES", "otlp"), ("BRAGNAN_TRACES_URL", given)];
            if let Some(name) = header {
                of.extend([
                    ("BRAGNAN_TRACES_HEADER", name),
                    ("BRAGNAN_TRACES_HEADER_VALUE", "k"),
                ]);
            }
            let got = traces(&of)
                .unwrap_or_else(|e| panic!("{e}"))
                .unwrap_or_else(|| panic!("no traces"));
            assert_eq!(got.endpoint, endpoint);
            let expected: Vec<_> = header
                .map(|_| ("api-key".into(), "k".into()))
                .into_iter()
                .collect();
            assert_eq!(headers(&got), expected);
        }
        for wrong in [
            [
                ("BRAGNAN_TRACES", "datadog"),
                ("BRAGNAN_TRACES_URL", "http://collector:4318"),
            ],
            [
                ("BRAGNAN_TRACES", "otlp"),
                ("BRAGNAN_TRACES_URL", "collector:4318"),
            ],
            [
                ("BRAGNAN_TRACES", "otlp"),
                ("BRAGNAN_TRACES_URL", "https://me:pw@otlp.example.test"),
            ],
        ] {
            assert!(traces(&wrong).is_err(), "{wrong:?}");
        }
        let split = traces(&[
            ("BRAGNAN_TRACES", "otlp"),
            ("BRAGNAN_TRACES_URL", "http://collector:4318"),
            ("BRAGNAN_TRACES_HEADER_VALUE", "a\nb"),
        ]);
        assert!(split.is_err());
    }

    #[test]
    fn research_sources_are_read_from_the_settings() {
        let sources = |pairs: &[(&str, &str)]| {
            let mut all = vec![
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
            ];
            all.extend_from_slice(pairs);
            cfg(&all).map(|c| c.research_sources)
        };
        // Nothing set: no web search, papers on.
        let none = sources(&[]).unwrap_or_else(|e| panic!("{e}"));
        assert!(none.web.is_none() && none.papers);

        // SearXNG takes the address given, or else the one of this server.
        let own = sources(&[
            ("BRAGNAN_WEB_SEARCH", "searxng"),
            ("BRAGNAN_SEARCH_URL", "http://search:8080/"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let web = own.web.unwrap_or_else(|| panic!("no web search"));
        assert_eq!(
            (web.service, web.url.as_str()),
            (SearchService::Searxng, "http://search:8080")
        );
        let given = sources(&[
            ("BRAGNAN_WEB_SEARCH", "searxng"),
            ("BRAGNAN_SEARXNG_URL", "https://searx.example.test"),
            ("BRAGNAN_SEARCH_URL", "http://search:8080"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            given.web.map(|w| w.url).as_deref(),
            Some("https://searx.example.test")
        );
        // Installed here, it is used without being chosen, unless none is wanted.
        let here = sources(&[("BRAGNAN_SEARCH_URL", "http://search:8080")]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(here.web.map(|w| w.url).as_deref(), Some("http://search:8080"));
        let off = sources(&[
            ("BRAGNAN_WEB_SEARCH", "off"),
            ("BRAGNAN_SEARCH_URL", "http://search:8080"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(off.web.is_none());
        // It listens where it is told to, and nowhere else.
        let here = sources(&[
            ("BRAGNAN_WEB_SEARCH", "searxng"),
            ("BRAGNAN_SEARCH_URL", "http://search:8080"),
            ("BRAGNAN_SEARCH_RELAY_ADDR", "127.83.4.4"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            here.web.map(|w| w.away_at.to_string()).as_deref(),
            Some("127.83.4.4")
        );
        // Without any address, it is not offered.
        let nowhere = sources(&[("BRAGNAN_WEB_SEARCH", "searxng")]).unwrap_or_else(|e| panic!("{e}"));
        assert!(nowhere.web.is_none());

        // A service with a key, at its own address, and nothing without the key.
        let brave = sources(&[
            ("BRAGNAN_WEB_SEARCH", "brave"),
            ("BRAGNAN_WEB_SEARCH_API_KEY", " k-1 "),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let web = brave.web.unwrap_or_else(|| panic!("no web search"));
        assert_eq!(web.url, SearchService::Brave.endpoint());
        assert_eq!(web.api_key.map(|k| k.expose().to_owned()).as_deref(), Some("k-1"));
        let keyless = sources(&[("BRAGNAN_WEB_SEARCH", "kagi")]).unwrap_or_else(|e| panic!("{e}"));
        assert!(keyless.web.is_none());

        // Papers off, a contact, and what is refused.
        let papers = sources(&[
            ("BRAGNAN_PAPERS", "off"),
            ("BRAGNAN_PAPERS_CONTACT", "lab@example.test"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(!papers.papers);
        assert_eq!(papers.papers_contact.as_deref(), Some("lab@example.test"));
        assert!(papers.places_url.is_none());
        let places =
            sources(&[("BRAGNAN_PLACES_URL", " http://photon:2322/ ")]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(places.places_url.as_deref(), Some("http://photon:2322"));
        for bad in [
            [("BRAGNAN_WEB_SEARCH", "bing"), ("", "")],
            [
                ("BRAGNAN_WEB_SEARCH", "searxng"),
                ("BRAGNAN_SEARCH_RELAY_ADDR", "worker"),
            ],
            [
                ("BRAGNAN_WEB_SEARCH", "searxng"),
                ("BRAGNAN_SEARXNG_URL", "search:8080"),
            ],
            [("BRAGNAN_PAPERS", "maybe"), ("", "")],
            [("BRAGNAN_PAPERS_CONTACT", "not an address"), ("", "")],
            [("BRAGNAN_PLACES_URL", "photon:2322"), ("", "")],
        ] {
            assert!(sources(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn private_vault_import_origins_are_normalized() {
        let cfg = |v: &str| {
            Config::from_lookup(|k| match k {
                "BRAGNAN_PUBLIC_URL" => Some("https://b.example.test".into()),
                "DATABASE_URL" => Some("postgres://localhost/x".into()),
                "BRAGNAN_VAULT_IMPORT_PRIVATE" => Some(v.into()),
                _ => None,
            })
        };
        let c = cfg("http://127.0.0.1:8087, HTTP://Connect.lan:80/,http://127.0.0.1:8087")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            c.vault_import_private,
            vec!["http://127.0.0.1:8087", "http://connect.lan"]
        );
        for bad in ["ftp://x", "http://x/path", "http://u:p@x", "http://x/?q", "nope"] {
            assert!(cfg(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn calendar_services_and_private_origins_are_checked() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
            ("DATABASE_URL", "postgres://localhost/x"),
        ];
        let c = cfg(&base).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c.calendar_google_api, "https://www.googleapis.com");
        assert_eq!(c.calendar_graph_api, "https://graph.microsoft.com");
        assert_eq!(c.contacts_google_api, "https://people.googleapis.com");
        assert_eq!(c.bank_enable_api, "https://api.enablebanking.com");
        assert!(c.calendar_private.is_empty());
        let with = |k: &'static str, v: &'static str| {
            let mut pairs = base.to_vec();
            pairs.push((k, v));
            cfg(&pairs)
        };
        let c = with(
            "BRAGNAN_CALENDAR_PRIVATE",
            "http://192.168.1.5:5232/, https://nas.lan",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            c.calendar_private,
            vec!["http://192.168.1.5:5232", "https://nas.lan"]
        );
        assert!(with("BRAGNAN_CALENDAR_PRIVATE", "http://x/path").is_err());
        // Plain HTTP only on this computer, and never in production.
        assert!(with("BRAGNAN_CALENDAR_GOOGLE_API_URL", "http://127.0.0.1:9001").is_err());
        let mut pairs = base.to_vec();
        pairs.extend([
            ("BRAGNAN_MODE", "test"),
            ("BRAGNAN_CALENDAR_GOOGLE_API_URL", "http://127.0.0.1:9001"),
        ]);
        let c = cfg(&pairs).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c.calendar_google_api, "http://127.0.0.1:9001");
        pairs.push(("BRAGNAN_CALENDAR_GRAPH_API_URL", "http://graph.example.test"));
        assert!(cfg(&pairs).is_err());
    }

    #[test]
    fn private_ssh_hosts_for_imports_are_checked() {
        let cfg = |v: &str| {
            Config::from_lookup(|k| match k {
                "BRAGNAN_PUBLIC_URL" => Some("https://b.example.test".into()),
                "DATABASE_URL" => Some("postgres://localhost/x".into()),
                "BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS" => Some(v.into()),
                _ => None,
            })
        };
        let c = cfg("Old-Box.lan:22, 127.0.0.1:2222").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            c.import_ssh_private_hosts,
            vec!["old-box.lan:22", "127.0.0.1:2222"]
        );
        assert!(
            cfg("")
                .unwrap_or_else(|e| panic!("{e}"))
                .import_ssh_private_hosts
                .is_empty()
        );
        for bad in ["old-box.lan", "old-box.lan:0", "a b:22"] {
            assert!(cfg(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn trusted_proxies_are_checked() {
        let cfg = |cloudflare: &str, networks: &str| {
            Config::from_lookup(|k| match k {
                "BRAGNAN_PUBLIC_URL" => Some("https://b.example.test".into()),
                "DATABASE_URL" => Some("postgres://localhost/x".into()),
                "BRAGNAN_TRUST_CLOUDFLARE" => Some(cloudflare.into()),
                "BRAGNAN_TRUSTED_PROXIES" => Some(networks.into()),
                _ => None,
            })
        };
        let c = cfg("false", "198.51.100.7, 2001:db8::/32").unwrap_or_else(|e| panic!("{e}"));
        assert!(!c.trusted_proxies.cloudflare);
        assert_eq!(c.trusted_proxies.networks.len(), 2);
        assert!(cfg("", "").is_ok_and(|c| c.trusted_proxies.cloudflare));
        assert!(cfg("true", "0.0.0.0/0").is_err());
    }

    #[test]
    fn private_mail_hosts_are_checked() {
        let cfg = |v: &str| {
            Config::from_lookup(|k| match k {
                "BRAGNAN_PUBLIC_URL" => Some("https://b.example.test".into()),
                "DATABASE_URL" => Some("postgres://localhost/x".into()),
                "BRAGNAN_MAIL_PRIVATE_HOSTS" => Some(v.into()),
                _ => None,
            })
        };
        let c = cfg("Mail.LAN:143, 127.0.0.1:3025,[::1]:993,mail.lan:143").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            c.mail_private_hosts,
            vec!["mail.lan:143", "127.0.0.1:3025", "[::1]:993"]
        );
        for bad in ["mail.lan", "mail.lan:0", "mail.lan:x", "::1:25", "a b:25", ":25"] {
            assert!(cfg(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn subscription_services_move_only_outside_production() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "http://localhost:3000"),
                ("DATABASE_URL", "postgres://localhost/x"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let c = cfg(&[]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c.subscriptions.chatgpt_issuer, CHATGPT_ISSUER);
        assert_eq!(c.subscriptions.chatgpt_api_url, CHATGPT_API_URL);
        assert_eq!(c.subscriptions.openrouter_url, OPENROUTER_URL);
        assert_eq!(c.github.url, GITHUB_URL);
        assert_eq!(c.github.api_url, GITHUB_API_URL);
        assert!(cfg(&[("BRAGNAN_CHATGPT_ISSUER", "https://auth.example.org")]).is_err());
        assert!(cfg(&[("BRAGNAN_GITHUB_API_URL", "https://api.example.org")]).is_err());
        let c = cfg(&[
            ("BRAGNAN_MODE", "test"),
            ("BRAGNAN_CHATGPT_ISSUER", "http://127.0.0.1:9000/"),
            ("BRAGNAN_OPENROUTER_URL", "http://127.0.0.1:9001"),
            ("BRAGNAN_GITHUB_API_URL", "http://127.0.0.1:9002/"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c.github.api_url, "http://127.0.0.1:9002");
        assert_eq!(c.subscriptions.chatgpt_issuer, "http://127.0.0.1:9000");
        assert_eq!(c.subscriptions.openrouter_url, "http://127.0.0.1:9001");
        assert!(
            cfg(&[
                ("BRAGNAN_MODE", "test"),
                ("BRAGNAN_CHATGPT_API_URL", "http://api.example")
            ])
            .is_err()
        );
        // Card issuers (ADR-0079): at the real issuers unless a test moves them all to a stand-in.
        assert_eq!(c.card_issuers_url, None);
        assert!(cfg(&[("BRAGNAN_CARD_ISSUERS_URL", "https://issuers.example.org")]).is_err());
        let c = cfg(&[
            ("BRAGNAN_MODE", "test"),
            ("BRAGNAN_CARD_ISSUERS_URL", "http://127.0.0.1:9003/"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c.card_issuers_url.as_deref(), Some("http://127.0.0.1:9003"));
    }

    #[test]
    fn chat_channels_are_checked() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let c = cfg(&[]).unwrap_or_else(|e| panic!("{e}"));
        assert!(c.telegram.is_none() && c.whatsapp.is_none());
        let c = cfg(&[("BRAGNAN_TELEGRAM_BOT_TOKEN", "123456:AA-bc_DEF")]).unwrap_or_else(|e| panic!("{e}"));
        let t = c.telegram.unwrap_or_else(|| panic!("telegram"));
        assert_eq!(t.api_url, "https://api.telegram.org");
        assert!(t.webhook_secret.is_none());
        for bad in [
            vec![("BRAGNAN_TELEGRAM_BOT_TOKEN", "no-colon")],
            vec![("BRAGNAN_TELEGRAM_BOT_TOKEN", "12:a/b")],
            vec![
                ("BRAGNAN_TELEGRAM_BOT_TOKEN", "1:a"),
                ("BRAGNAN_TELEGRAM_WEBHOOK_SECRET", "short"),
            ],
            vec![
                ("BRAGNAN_TELEGRAM_BOT_TOKEN", "1:a"),
                ("BRAGNAN_TELEGRAM_API_URL", "http://api.example"),
            ],
            vec![("BRAGNAN_WHATSAPP_PHONE_NUMBER_ID", "123")],
            vec![
                ("BRAGNAN_WHATSAPP_PHONE_NUMBER_ID", "123"),
                ("BRAGNAN_WHATSAPP_ACCESS_TOKEN", "t"),
                ("BRAGNAN_WHATSAPP_APP_SECRET", "s"),
                ("BRAGNAN_WHATSAPP_VERIFY_TOKEN", "v"),
                ("BRAGNAN_WHATSAPP_TEMPLATE", "Bad Name"),
            ],
        ] {
            assert!(cfg(&bad).is_err(), "{bad:?}");
        }
        let c = cfg(&[
            ("BRAGNAN_WHATSAPP_PHONE_NUMBER_ID", "1055"),
            ("BRAGNAN_WHATSAPP_ACCESS_TOKEN", "t"),
            ("BRAGNAN_WHATSAPP_APP_SECRET", "s"),
            ("BRAGNAN_WHATSAPP_VERIFY_TOKEN", "v"),
            ("BRAGNAN_WHATSAPP_NUMBER", "+33 6 12 34 56 78"),
            ("BRAGNAN_WHATSAPP_TEMPLATE", "bragnan_notice:en_US"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let w = c.whatsapp.unwrap_or_else(|| panic!("whatsapp"));
        assert_eq!(w.number.as_deref(), Some("33612345678"));
        assert_eq!(w.template, Some(("bragnan_notice".into(), "en_US".into())));
    }

    #[test]
    fn other_chat_apps_need_their_whole_setup() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_MODE", "production"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let c = cfg(&[
            ("BRAGNAN_DISCORD_BOT_TOKEN", "MTA.abc.def"),
            ("BRAGNAN_SLACK_BOT_TOKEN", "xoxb-1-2"),
            ("BRAGNAN_SLACK_APP_TOKEN", "xapp-1-2"),
            ("BRAGNAN_MATTERMOST_URL", "https://chat.example.test/"),
            ("BRAGNAN_MATTERMOST_BOT_TOKEN", "mm"),
            ("BRAGNAN_ROCKETCHAT_URL", "https://rc.example.test"),
            ("BRAGNAN_ROCKETCHAT_USER_ID", "aBc123"),
            ("BRAGNAN_ROCKETCHAT_TOKEN", "rc"),
            ("BRAGNAN_ZULIP_URL", "https://z.example.test"),
            ("BRAGNAN_ZULIP_BOT_EMAIL", "nova-bot@z.example.test"),
            ("BRAGNAN_ZULIP_API_KEY", "zk"),
            ("BRAGNAN_MATRIX_HOMESERVER_URL", "https://m.example.test"),
            ("BRAGNAN_MATRIX_ACCESS_TOKEN", "syt_x"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            c.discord.map(|d| d.api_url).as_deref(),
            Some("https://discord.com/api/v10")
        );
        assert!(c.slack.is_some() && c.rocket_chat.is_some() && c.zulip.is_some() && c.matrix.is_some());
        assert_eq!(
            c.mattermost.map(|m| m.server_url).as_deref(),
            Some("https://chat.example.test")
        );
        for bad in [
            vec![("BRAGNAN_SLACK_BOT_TOKEN", "xoxb-1")],
            vec![
                ("BRAGNAN_SLACK_BOT_TOKEN", "xoxp-1"),
                ("BRAGNAN_SLACK_APP_TOKEN", "xapp-1"),
            ],
            vec![("BRAGNAN_DISCORD_BOT_TOKEN", "two words")],
            vec![("BRAGNAN_MATTERMOST_URL", "https://chat.example.test")],
            vec![
                ("BRAGNAN_MATTERMOST_URL", "http://chat.example.test"),
                ("BRAGNAN_MATTERMOST_BOT_TOKEN", "t"),
            ],
            vec![
                ("BRAGNAN_MATTERMOST_URL", "http://127.0.0.1:8065"),
                ("BRAGNAN_MATTERMOST_BOT_TOKEN", "t"),
            ],
            vec![
                ("BRAGNAN_ROCKETCHAT_URL", "https://rc.example.test"),
                ("BRAGNAN_ROCKETCHAT_TOKEN", "t"),
            ],
            vec![
                ("BRAGNAN_ZULIP_URL", "https://z.example.test"),
                ("BRAGNAN_ZULIP_BOT_EMAIL", "no-at"),
                ("BRAGNAN_ZULIP_API_KEY", "k"),
            ],
            vec![("BRAGNAN_MATRIX_HOMESERVER_URL", "https://m.example.test")],
        ] {
            assert!(cfg(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn chat_apps_with_a_webhook_need_their_whole_setup() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_MODE", "production"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let key = r#"{"type":"service_account","client_email":"chat@p.iam.gserviceaccount.com",
            "private_key":"-----BEGIN PRIVATE KEY-----\nAA==\n-----END PRIVATE KEY-----\n"}"#;
        let guid = "1F2E3D4C-0000-4000-8000-00000000AB12";
        // In parts: a whole Twilio-shaped identifier trips secret scanners.
        let sid = concat!("AC", "0123456789abcdef", "0123456789abcdef");
        let c = cfg(&[
            ("BRAGNAN_TEAMS_APP_ID", guid),
            ("BRAGNAN_TEAMS_APP_PASSWORD", "secret"),
            ("BRAGNAN_TEAMS_TENANT_ID", "00000000-0000-0000-0000-000000000001"),
            ("BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT", key),
            ("BRAGNAN_MESSENGER_PAGE_ID", "1055"),
            ("BRAGNAN_MESSENGER_PAGE_TOKEN", "EAA"),
            ("BRAGNAN_MESSENGER_APP_SECRET", "s"),
            ("BRAGNAN_MESSENGER_VERIFY_TOKEN", "v"),
            ("BRAGNAN_LINE_CHANNEL_TOKEN", "lt"),
            ("BRAGNAN_LINE_CHANNEL_SECRET", "ls"),
            ("BRAGNAN_VIBER_TOKEN", "vt"),
            ("BRAGNAN_TWILIO_ACCOUNT_SID", sid),
            ("BRAGNAN_TWILIO_AUTH_TOKEN", "tt"),
            ("BRAGNAN_TWILIO_FROM", "+15550001111"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let teams = c.teams.unwrap_or_else(|| panic!("Teams is set up"));
        assert_eq!(teams.app_id, guid.to_ascii_lowercase());
        assert_eq!(
            teams.openid_url,
            "https://login.botframework.com/v1/.well-known/openidconfiguration"
        );
        assert_eq!(
            c.google_chat.map(|g| g.client_email).as_deref(),
            Some("chat@p.iam.gserviceaccount.com")
        );
        assert!(c.messenger.is_some() && c.line.is_some() && c.viber.is_some());
        assert_eq!(
            c.sms.map(|s| s.api_url).as_deref(),
            Some("https://api.twilio.com")
        );
        for bad in [
            vec![("BRAGNAN_TEAMS_APP_ID", guid)],
            vec![
                ("BRAGNAN_TEAMS_APP_ID", "bot"),
                ("BRAGNAN_TEAMS_APP_PASSWORD", "s"),
                ("BRAGNAN_TEAMS_TENANT_ID", guid),
            ],
            // Only tests may move where Microsoft's signing keys are read.
            vec![
                ("BRAGNAN_TEAMS_APP_ID", guid),
                ("BRAGNAN_TEAMS_APP_PASSWORD", "s"),
                ("BRAGNAN_TEAMS_TENANT_ID", guid),
                ("BRAGNAN_TEAMS_OPENID_URL", "https://keys.example.test"),
            ],
            vec![("BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT", r#"{"type":"user"}"#)],
            vec![("BRAGNAN_MESSENGER_PAGE_ID", "my-page")],
            vec![
                ("BRAGNAN_MESSENGER_PAGE_ID", "1055"),
                ("BRAGNAN_MESSENGER_PAGE_TOKEN", "EAA"),
            ],
            vec![("BRAGNAN_LINE_CHANNEL_TOKEN", "lt")],
            vec![
                ("BRAGNAN_TWILIO_ACCOUNT_SID", "AC12"),
                ("BRAGNAN_TWILIO_AUTH_TOKEN", "t"),
                ("BRAGNAN_TWILIO_FROM", "+15550001111"),
            ],
            vec![
                ("BRAGNAN_TWILIO_ACCOUNT_SID", sid),
                ("BRAGNAN_TWILIO_AUTH_TOKEN", "t"),
                ("BRAGNAN_TWILIO_FROM", "0612345678"),
            ],
        ] {
            assert!(cfg(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn notification_apps_are_off_until_set_up_and_check_their_keys() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_MODE", "production"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let none = cfg(&[]).unwrap_or_else(|e| panic!("{e}"));
        assert!(none.ntfy.is_none() && none.gotify.is_none() && none.pushover.is_none());
        assert!(none.notify_webhooks.is_none());
        let app_token = "a".repeat(30);
        let c = cfg(&[
            ("BRAGNAN_NTFY_URL", "https://ntfy.sh/"),
            ("BRAGNAN_NTFY_TOKEN", "tk_0123456789abcdefghijklmnopqrs"),
            ("BRAGNAN_GOTIFY_URL", "https://push.example.org"),
            ("BRAGNAN_PUSHOVER_APP_TOKEN", &app_token),
            ("BRAGNAN_NOTIFY_WEBHOOKS", "true"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let ntfy = c.ntfy.unwrap_or_else(|| panic!("ntfy is set up"));
        assert_eq!(ntfy.url, "https://ntfy.sh");
        assert!(ntfy.token.is_some());
        assert_eq!(
            c.gotify.map(|g| g.url).as_deref(),
            Some("https://push.example.org")
        );
        assert_eq!(
            c.pushover.map(|p| p.api_url).as_deref(),
            Some("https://api.pushover.net")
        );
        assert!(c.notify_webhooks.is_some_and(|w| !w.private));

        let refused = |pairs: &[(&str, &str)]| cfg(pairs).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(
            refused(&[
                ("BRAGNAN_NTFY_URL", "https://ntfy.sh"),
                ("BRAGNAN_NTFY_TOKEN", "secret")
            ])
            .contains("BRAGNAN_NTFY_TOKEN")
        );
        assert!(refused(&[("BRAGNAN_GOTIFY_URL", "http://push.example.org")]).contains("BRAGNAN_GOTIFY_URL"));
        assert!(refused(&[("BRAGNAN_PUSHOVER_APP_TOKEN", "short")]).contains("BRAGNAN_PUSHOVER_APP_TOKEN"));
        assert!(refused(&[("BRAGNAN_NOTIFY_WEBHOOKS", "maybe")]).contains("BRAGNAN_NOTIFY_WEBHOOKS"));
    }

    #[test]
    fn talk_zalo_feishu_wecom_and_dingtalk_need_their_whole_setup() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_MODE", "production"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let secret = "s".repeat(40);
        let c = cfg(&[
            ("BRAGNAN_NEXTCLOUD_TALK_URL", "https://cloud.example.org/"),
            ("BRAGNAN_NEXTCLOUD_TALK_SECRET", &secret),
            ("BRAGNAN_ZALO_BOT_TOKEN", "1234567890:AbCd-ef_GH"),
            ("BRAGNAN_FEISHU_SITE", "lark"),
            ("BRAGNAN_FEISHU_APP_ID", "cli_a1b2c3"),
            ("BRAGNAN_FEISHU_APP_SECRET", "as"),
            ("BRAGNAN_FEISHU_ENCRYPT_KEY", "ek"),
            ("BRAGNAN_FEISHU_VERIFICATION_TOKEN", "vt"),
            ("BRAGNAN_WECOM_BOT_ID", "aib123"),
            ("BRAGNAN_WECOM_BOT_SECRET", "ws"),
            ("BRAGNAN_DINGTALK_CLIENT_ID", "client1"),
            ("BRAGNAN_DINGTALK_CLIENT_SECRET", "ds"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let talk = c.nextcloud_talk.unwrap_or_else(|| panic!("Talk is set up"));
        assert_eq!(talk.url, "https://cloud.example.org");
        assert_eq!(
            c.zalo.map(|z| z.api_url).as_deref(),
            Some("https://bot-api.zaloplatforms.com")
        );
        let feishu = c.feishu.unwrap_or_else(|| panic!("Lark is set up"));
        assert_eq!(
            (feishu.site, feishu.api_url.as_str()),
            (FeishuSite::Lark, "https://open.larksuite.com")
        );
        assert_eq!(
            feishu.token_url,
            "https://open.larksuite.com/open-apis/auth/v3/tenant_access_token/internal"
        );
        assert_eq!(
            c.wecom.map(|w| w.url).as_deref(),
            Some("wss://openws.work.weixin.qq.com")
        );
        let dingtalk = c.dingtalk.unwrap_or_else(|| panic!("DingTalk is set up"));
        assert_eq!(dingtalk.robot_code, "client1");

        let refused = |pairs: &[(&str, &str)]| cfg(pairs).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(
            refused(&[
                ("BRAGNAN_NEXTCLOUD_TALK_URL", "https://cloud.example.org"),
                ("BRAGNAN_NEXTCLOUD_TALK_SECRET", "short")
            ])
            .contains("BRAGNAN_NEXTCLOUD_TALK_SECRET")
        );
        assert!(
            refused(&[
                ("BRAGNAN_NEXTCLOUD_TALK_URL", "http://cloud.example.org"),
                ("BRAGNAN_NEXTCLOUD_TALK_SECRET", &secret)
            ])
            .contains("BRAGNAN_NEXTCLOUD_TALK_URL")
        );
        assert!(refused(&[("BRAGNAN_ZALO_BOT_TOKEN", "../x")]).contains("BRAGNAN_ZALO_BOT_TOKEN"));
        assert!(refused(&[("BRAGNAN_FEISHU_APP_ID", "cli_a1")]).contains("BRAGNAN_FEISHU_APP_SECRET"));
        assert!(
            refused(&[
                ("BRAGNAN_FEISHU_APP_ID", "cli_a1"),
                ("BRAGNAN_FEISHU_APP_SECRET", "as"),
                ("BRAGNAN_FEISHU_VERIFICATION_TOKEN", "vt")
            ])
            .contains("BRAGNAN_FEISHU_ENCRYPT_KEY")
        );
        assert!(
            refused(&[
                ("BRAGNAN_FEISHU_SITE", "elsewhere"),
                ("BRAGNAN_FEISHU_APP_ID", "cli_a1")
            ])
            .contains("BRAGNAN_FEISHU_SITE")
        );
        assert!(refused(&[("BRAGNAN_FEISHU_APP_ID", "a/b")]).contains("BRAGNAN_FEISHU_APP_ID"));
        assert!(
            refused(&[
                ("BRAGNAN_WECOM_BOT_ID", "aib"),
                ("BRAGNAN_WECOM_BOT_SECRET", "ws"),
                ("BRAGNAN_WECOM_URL", "ws://127.0.0.1:1")
            ])
            .contains("BRAGNAN_WECOM_URL")
        );
        assert!(
            refused(&[
                ("BRAGNAN_DINGTALK_CLIENT_ID", "ding"),
                ("BRAGNAN_DINGTALK_CLIENT_SECRET", "ds"),
                ("BRAGNAN_DINGTALK_API_URL", "https://elsewhere.example")
            ])
            .contains("BRAGNAN_DINGTALK_API_URL")
        );
    }

    #[test]
    fn chat_apps_on_a_connection_need_their_whole_setup() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_MODE", "production"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let c = cfg(&[
            ("BRAGNAN_SIGNAL_URL", "http://signal:8080/"),
            ("BRAGNAN_SIGNAL_ACCOUNT", "+15550001111"),
            ("BRAGNAN_IRC_SERVER", "irc.libera.chat"),
            ("BRAGNAN_IRC_NICK", "bragnan_bot"),
            ("BRAGNAN_IRC_PASSWORD", "p"),
            ("BRAGNAN_IRC_CONTACT", "Ada <ada@example.org>"),
            ("BRAGNAN_XMPP_JID", "assistant@example.org"),
            ("BRAGNAN_XMPP_PASSWORD", "p"),
            ("BRAGNAN_XMPP_SERVER", "xmpp.example.org:5223"),
            ("BRAGNAN_XMPP_DIRECT_TLS", "true"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let signal = c.signal.unwrap_or_else(|| panic!("Signal is set up"));
        assert_eq!(signal.url, "http://signal:8080");
        let irc = c.irc.unwrap_or_else(|| panic!("IRC is set up"));
        assert_eq!(
            (irc.port, irc.tls, irc.account.as_str()),
            (6697, true, "bragnan_bot")
        );
        let xmpp = c.xmpp.unwrap_or_else(|| panic!("XMPP is set up"));
        assert!(xmpp.direct_tls && xmpp.tls);
        assert_eq!(xmpp.server.as_deref(), Some("xmpp.example.org:5223"));

        let refused = |pairs: &[(&str, &str)]| cfg(pairs).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(refused(&[("BRAGNAN_SIGNAL_URL", "http://signal:8080")]).contains("BRAGNAN_SIGNAL_ACCOUNT"));
        assert!(
            refused(&[
                ("BRAGNAN_SIGNAL_URL", "http://signal:8080"),
                ("BRAGNAN_SIGNAL_ACCOUNT", "15550001111")
            ])
            .contains("BRAGNAN_SIGNAL_ACCOUNT")
        );
        let irc = [
            ("BRAGNAN_IRC_SERVER", "irc.libera.chat"),
            ("BRAGNAN_IRC_NICK", "bragnan_bot"),
            ("BRAGNAN_IRC_PASSWORD", "p"),
        ];
        assert!(refused(&irc).contains("BRAGNAN_IRC_CONTACT"));
        let mut plain = irc.to_vec();
        plain.extend([("BRAGNAN_IRC_CONTACT", "Ada"), ("BRAGNAN_IRC_TLS", "false")]);
        assert!(refused(&plain).contains("BRAGNAN_IRC_TLS"));
        let mut bad_nick = irc.to_vec();
        bad_nick[1] = ("BRAGNAN_IRC_NICK", "9 bot");
        assert!(refused(&bad_nick).contains("BRAGNAN_IRC_NICK"));
        assert!(
            refused(&[
                ("BRAGNAN_XMPP_JID", "assistant@example.org/home"),
                ("BRAGNAN_XMPP_PASSWORD", "p")
            ])
            .contains("BRAGNAN_XMPP_JID")
        );
        assert!(refused(&[("BRAGNAN_XMPP_JID", "assistant@example.org")]).contains("BRAGNAN_XMPP_PASSWORD"));
    }

    #[test]
    fn mobile_push_is_off_until_chosen() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
                ("BRAGNAN_MODE", "production"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        assert!(cfg(&[]).unwrap_or_else(|e| panic!("{e}")).mobile_push.is_none());
        let c = cfg(&[("BRAGNAN_MOBILE_PUSH", "expo")]).unwrap_or_else(|e| panic!("{e}"));
        let m = c.mobile_push.unwrap_or_else(|| panic!("on"));
        assert_eq!(m.url, EXPO_PUSH_URL);
        assert!(m.access_token.is_none());
        assert!(cfg(&[("BRAGNAN_MOBILE_PUSH", "fcm")]).is_err());
        assert!(
            cfg(&[
                ("BRAGNAN_MOBILE_PUSH", "expo"),
                ("BRAGNAN_MOBILE_PUSH_URL", "http://push.example.test")
            ])
            .is_err(),
            "plain HTTP only on loopback outside production"
        );
    }

    #[test]
    fn a_platform_turns_on_the_optional_services_it_runs() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
            ("DATABASE_URL", "postgres://localhost/x"),
            ("BRAGNAN_VOICE_TOKEN", "0123456789abcdef0123456789abcdef"),
            ("BRAGNAN_LOCAL_MODELS_TOKEN", "0123456789abcdef0123456789abcdef"),
            ("BRAGNAN_SANDBOX_TOKEN", "0123456789abcdef0123456789abcdef"),
            ("BRAGNAN_TUNNELS_TOKEN", "0123456789abcdef0123456789abcdef"),
        ];
        let with = |pairs: &[(&str, &str)]| cfg(&[&base[..], pairs].concat());
        let on = |services: &'static str| {
            with(&[
                ("BRAGNAN_PLATFORM", "coolify"),
                ("BRAGNAN_PLATFORM_SERVICES", services),
            ])
            .unwrap_or_else(|e| panic!("{e}"))
        };
        let none = on("");
        assert!(none.platform.is_some());
        assert!(none.voice.is_none() && none.files.clamav_addr.is_none() && none.local_models.is_none());
        let models = on("models").local_models;
        assert_eq!(models.map(|m| m.url).as_deref(), Some("http://models:8080"));
        let tunnels = on("tunnels").tunnels;
        assert_eq!(tunnels.map(|t| t.url).as_deref(), Some("http://tunnels:8098"));
        let both = on("antivirus,voice");
        assert_eq!(both.files.clamav_addr.as_deref(), Some("clamav:3310"));
        assert_eq!(both.voice.map(|v| v.url).as_deref(), Some("http://voice:8096"));
        assert!(both.sandbox.is_none());
        let sandbox = on("sandbox").sandbox;
        assert_eq!(sandbox.map(|s| s.url).as_deref(), Some("http://sandbox:8095"));
        // Without a platform these variables do nothing, and an unknown platform is a mistake.
        assert!(
            with(&[("BRAGNAN_PLATFORM_SERVICES", "voice")])
                .unwrap_or_else(|e| panic!("{e}"))
                .voice
                .is_none()
        );
        assert!(matches!(
            with(&[("BRAGNAN_PLATFORM", "heroku")]),
            Err(ConfigError::Invalid {
                key: "BRAGNAN_PLATFORM",
                ..
            })
        ));
    }

    #[test]
    fn the_voice_service_needs_a_base_url_and_a_long_token() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let token = "v".repeat(40);
        let token = token.as_str();
        assert!(cfg(&[]).unwrap_or_else(|e| panic!("{e}")).voice.is_none());
        let c = cfg(&[
            ("BRAGNAN_VOICE_URL", "http://voice:8096/"),
            ("BRAGNAN_VOICE_TOKEN", token),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(c.voice.map(|v| v.url).as_deref(), Some("http://voice:8096"));
        for bad in [
            vec![("BRAGNAN_VOICE_URL", "http://voice:8096")],
            vec![
                ("BRAGNAN_VOICE_URL", "http://voice:8096"),
                ("BRAGNAN_VOICE_TOKEN", "short"),
            ],
            vec![
                ("BRAGNAN_VOICE_URL", "http://voice:8096/v1"),
                ("BRAGNAN_VOICE_TOKEN", token),
            ],
            vec![
                ("BRAGNAN_VOICE_URL", "http://u:p@voice:8096"),
                ("BRAGNAN_VOICE_TOKEN", token),
            ],
            vec![
                ("BRAGNAN_VOICE_URL", "ftp://voice"),
                ("BRAGNAN_VOICE_TOKEN", token),
            ],
        ] {
            assert!(cfg(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_local_models_know_the_memory_they_may_use() {
        let load = |memory: &str, isolation| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_MODE", "development"),
                ("BRAGNAN_PUBLIC_URL", "http://localhost:3000"),
                ("DATABASE_URL", "postgres://x"),
                ("BRAGNAN_LOCAL_MODELS_URL", "http://models:8080/"),
                ("BRAGNAN_LOCAL_MODELS_TOKEN", "0123456789abcdef0123456789abcdef"),
                ("BRAGNAN_LOCAL_MODELS_MEMORY", memory),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
            Config::from_lookup_in(|k| map.get(k).cloned(), isolation)
        };
        use crate::isolation::Isolation;
        for (memory, mb) in [
            ("", None),
            ("0", None),
            ("12g", Some(12_288)),
            ("12288m", Some(12_288)),
            ("2GB", Some(2048)),
        ] {
            let m = load(memory, Isolation::Vm)
                .unwrap_or_else(|e| panic!("{e}"))
                .local_models;
            assert_eq!(
                m.map(|m| (m.url, m.memory_mb)),
                Some(("http://models:8080".to_owned(), mb)),
                "{memory}"
            );
        }
        assert!(load("plenty", Isolation::Vm).is_err());
        // Real models never run on a developer's own computer.
        assert!(load("", Isolation::Host).is_err_and(|e| e.to_string().contains("make dev-vm")));
    }

    #[test]
    fn the_sandbox_needs_a_base_url_and_a_long_token() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let token = "0123456789abcdef0123456789abcdef";
        assert!(cfg(&[]).unwrap_or_else(|e| panic!("{e}")).sandbox.is_none());
        let c = cfg(&[
            ("BRAGNAN_SANDBOX_URL", "http://sandbox:8095/"),
            ("BRAGNAN_SANDBOX_TOKEN", token),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(!c.sandbox.as_ref().is_some_and(|s| s.internet));
        assert_eq!(c.sandbox.map(|s| s.url).as_deref(), Some("http://sandbox:8095"));
        let online = cfg(&[
            ("BRAGNAN_SANDBOX_URL", "http://sandbox:8095"),
            ("BRAGNAN_SANDBOX_TOKEN", token),
            ("BRAGNAN_SANDBOX_INTERNET", "true"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(online.sandbox.as_ref().is_some_and(|s| s.internet && !s.browser));
        // The browser reaches pages through the egress proxy: it needs internet access.
        let browsing = cfg(&[
            ("BRAGNAN_SANDBOX_URL", "http://sandbox:8095"),
            ("BRAGNAN_SANDBOX_TOKEN", token),
            ("BRAGNAN_SANDBOX_INTERNET", "true"),
            ("BRAGNAN_SANDBOX_BROWSER", "true"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(browsing.sandbox.is_some_and(|s| s.browser && !s.app_builds));
        let building = cfg(&[
            ("BRAGNAN_SANDBOX_URL", "http://sandbox:8095"),
            ("BRAGNAN_SANDBOX_TOKEN", token),
            ("BRAGNAN_SANDBOX_APP_BUILDS", "true"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            building
                .sandbox
                .is_some_and(|s| s.app_builds && !s.internet && !s.workshop)
        );
        assert!(
            cfg(&[
                ("BRAGNAN_SANDBOX_URL", "http://sandbox:8095"),
                ("BRAGNAN_SANDBOX_TOKEN", token),
                ("BRAGNAN_SANDBOX_BROWSER", "true"),
            ])
            .is_err()
        );
        assert!(cfg(&[("BRAGNAN_SANDBOX_URL", "http://sandbox:8095")]).is_err());
        assert!(
            cfg(&[
                ("BRAGNAN_SANDBOX_URL", "http://sandbox:8095"),
                ("BRAGNAN_SANDBOX_TOKEN", "short")
            ])
            .is_err()
        );
        assert!(
            cfg(&[
                ("BRAGNAN_SANDBOX_URL", "http://sandbox:8095/v1"),
                ("BRAGNAN_SANDBOX_TOKEN", token)
            ])
            .is_err()
        );
        assert!(
            cfg(&[
                ("BRAGNAN_SANDBOX_URL", "ftp://sandbox"),
                ("BRAGNAN_SANDBOX_TOKEN", token)
            ])
            .is_err()
        );
    }

    #[test]
    fn oauth_apps_are_checked() {
        let cfg = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, String> = [
                ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
                ("DATABASE_URL", "postgres://localhost/x"),
            ]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Config::from_lookup(|k| map.get(k).cloned())
        };
        let c = cfg(&[]).unwrap_or_else(|e| panic!("{e}"));
        assert!(c.oauth_google.is_none() && c.oauth_microsoft.is_none());
        let c = cfg(&[
            ("BRAGNAN_OAUTH_GOOGLE_CLIENT_ID", "g-id"),
            ("BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET", "g-secret"),
            ("BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID", "m-id"),
            ("BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET", "m-secret"),
            ("BRAGNAN_OAUTH_MICROSOFT_TENANT", "contoso.onmicrosoft.com"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let g = c.oauth_google.unwrap_or_else(|| panic!("google"));
        assert_eq!(g.token_url, "https://oauth2.googleapis.com/token");
        assert_eq!(
            g.revoke_url.as_deref(),
            Some("https://oauth2.googleapis.com/revoke")
        );
        let m = c.oauth_microsoft.unwrap_or_else(|| panic!("microsoft"));
        assert_eq!(
            m.auth_url,
            "https://login.microsoftonline.com/contoso.onmicrosoft.com/oauth2/v2.0/authorize"
        );
        assert!(m.revoke_url.is_none());
        assert!(c.oauth_dropbox.is_none() && !c.google_drive_full);
        assert_eq!(c.drive_apis, DriveApis::default());
        let c = cfg(&[
            ("BRAGNAN_OAUTH_DROPBOX_CLIENT_ID", "d-id"),
            ("BRAGNAN_OAUTH_DROPBOX_CLIENT_SECRET", "d-secret"),
            ("BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS", "full"),
        ])
        .unwrap_or_else(|e| panic!("{e}"));
        let d = c.oauth_dropbox.unwrap_or_else(|| panic!("dropbox"));
        assert_eq!(d.token_url, "https://api.dropboxapi.com/oauth2/token");
        assert!(d.revoke_url.is_none() && c.google_drive_full);
        for bad in [
            vec![("BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS", "everything")],
            vec![("BRAGNAN_DRIVES_GOOGLE_URL", "http://drive.example")],
        ] {
            assert!(cfg(&bad).is_err(), "{bad:?}");
        }
        for bad in [
            vec![("BRAGNAN_OAUTH_GOOGLE_CLIENT_ID", "g-id")],
            vec![
                ("BRAGNAN_OAUTH_GOOGLE_CLIENT_ID", "g-id"),
                ("BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET", "s"),
                ("BRAGNAN_OAUTH_GOOGLE_TOKEN_URL", "http://tokens.example"),
            ],
            vec![
                ("BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID", "m-id"),
                ("BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET", "s"),
                ("BRAGNAN_OAUTH_MICROSOFT_TENANT", "a/b"),
            ],
        ] {
            assert!(cfg(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_sandbox_in_development_needs_the_dev_vm() {
        use crate::isolation::Isolation;
        let pairs = |mode: &'static str| {
            [
                ("BRAGNAN_MODE", mode),
                ("BRAGNAN_PUBLIC_URL", "http://localhost:3000"),
                ("DATABASE_URL", "postgres://x"),
                ("BRAGNAN_SANDBOX_URL", "http://127.0.0.1:8095"),
                ("BRAGNAN_SANDBOX_TOKEN", "0123456789abcdef0123456789abcdef"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect::<HashMap<_, _>>()
        };
        let load = |mode: &'static str, isolation| {
            let map = pairs(mode);
            Config::from_lookup_in(|k| map.get(k).cloned(), isolation)
        };
        for mode in ["development", "demo"] {
            let refused = load(mode, Isolation::Host)
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default();
            assert!(
                refused.contains("BRAGNAN_SANDBOX_URL") && refused.contains("make dev-vm"),
                "{refused}"
            );
            assert!(load(mode, Isolation::Vm).is_ok_and(|c| c.sandbox.is_some()));
        }
        for mode in ["production", "test"] {
            assert!(load(mode, Isolation::Host).is_ok_and(|c| c.sandbox.is_some()));
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn the_app_catalog_comes_from_the_settings_or_the_build() {
        use base64::Engine as _;
        let key = base64::engine::general_purpose::STANDARD.encode([7u8; 32]);
        let other = base64::engine::general_purpose::STANDARD.encode([9u8; 32]);
        let get = |pairs: Vec<(&'static str, String)>| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone())
        };
        let built = (Some("https://catalog.example/api"), Some(key.as_str()));
        // Nothing set: the built-in catalog, if the build gave one.
        let c = catalog_from(&get(vec![]), Mode::Production, built)
            .unwrap()
            .unwrap();
        assert_eq!(c.url, "https://catalog.example/api/");
        assert_eq!(c.public_key, key);
        assert!(
            catalog_from(&get(vec![]), Mode::Production, (None, None))
                .unwrap()
                .is_none()
        );
        // Off, or another catalog with its own key.
        let off = get(vec![("BRAGNAN_APP_REGISTRY_URL", "off".into())]);
        assert!(catalog_from(&off, Mode::Production, built).unwrap().is_none());
        let mine = get(vec![
            ("BRAGNAN_APP_REGISTRY_URL", "https://apps.club.example/".into()),
            ("BRAGNAN_APP_REGISTRY_PUBLIC_KEY", other.clone()),
        ]);
        let c = catalog_from(&mine, Mode::Production, built).unwrap().unwrap();
        assert_eq!(
            (c.url.as_str(), c.public_key.as_str()),
            ("https://apps.club.example/", other.as_str())
        );
        // Another catalog never borrows the built-in key.
        let keyless = get(vec![(
            "BRAGNAN_APP_REGISTRY_URL",
            "https://apps.club.example/".into(),
        )]);
        assert!(catalog_from(&keyless, Mode::Production, built).is_err());
        let local = get(vec![
            ("BRAGNAN_APP_REGISTRY_URL", "http://127.0.0.1:9/".into()),
            ("BRAGNAN_APP_REGISTRY_PUBLIC_KEY", other.clone()),
        ]);
        assert!(catalog_from(&local, Mode::Production, built).is_err());
        assert!(catalog_from(&local, Mode::Test, built).unwrap().is_some());
    }

    #[test]
    fn servers_of_videos_are_names_and_nothing_else() {
        let sites = |text: &str| {
            cfg(&[
                ("BRAGNAN_PUBLIC_URL", "https://bragnan.example"),
                ("DATABASE_URL", "postgres://x"),
                ("BRAGNAN_VIDEO_SITES", text),
            ])
            .map(|c| c.video_sites)
        };
        assert!(sites("").expect("none").is_empty());
        assert_eq!(
            sites("Video.example, https://tube.example/,video.example").expect("valid"),
            ["video.example", "tube.example"]
        );
        for bad in [
            "video.example/w",
            "video.example:9000",
            "*.example",
            "10.0.0.1",
            "localhost",
            "a.example; script-src *",
        ] {
            assert!(sites(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn app_registries_are_checked() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://bragnan.example"),
            ("DATABASE_URL", "postgres://x"),
        ];
        let with = |extra: &[(&str, &str)]| cfg(&[&base[..], extra].concat());
        let none = with(&[]).expect("valid").apps;
        assert!(none.registries.is_empty() && none.registry.is_none());
        let key = "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";
        let a = with(&[
            ("BRAGNAN_MODE", "development"),
            (
                "BRAGNAN_APP_REGISTRIES",
                &format!("https://apps.example/reg|{key}, http://127.0.0.1:9/r/|{key}"),
            ),
        ])
        .expect("valid")
        .apps;
        assert_eq!(a.registries[0].url, "https://apps.example/reg/");
        assert_eq!(a.registries[1].url, "http://127.0.0.1:9/r/");
        for bad in [
            format!("http://apps.example/|{key}"),
            format!("https://apps.example/?x=1|{key}"),
            "https://apps.example/|short".to_owned(),
            "https://apps.example/".to_owned(),
            format!("https://a.example/|{key},https://a.example|{key}"),
        ] {
            assert!(with(&[("BRAGNAN_APP_REGISTRIES", &bad)]).is_err(), "{bad}");
        }
        // Plain http is for a local registry outside production only.
        assert!(with(&[("BRAGNAN_APP_REGISTRIES", &format!("http://localhost/|{key}"))]).is_err());
        // Only the shape is checked here; the key itself is parsed when the index is signed.
        let pkcs8 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [7u8; 85]);
        let pkcs8 = pkcs8.as_str();
        let r = with(&[
            ("BRAGNAN_REGISTRY_KEY", pkcs8),
            ("BRAGNAN_REGISTRY_NAME", "Club apps"),
        ])
        .expect("valid")
        .apps
        .registry
        .expect("serving");
        assert_eq!(r.name, "Club apps");
        assert!(!format!("{r:?}").contains(pkcs8));
        assert!(with(&[("BRAGNAN_REGISTRY_KEY", "nope")]).is_err());
    }

    #[test]
    fn oidc_is_optional_and_checked() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://bragnan.example"),
            ("DATABASE_URL", "postgres://x"),
        ];
        let with = |extra: &[(&str, &str)]| cfg(&[&base[..], extra].concat());
        assert!(with(&[]).expect("valid").oidc.is_none());
        assert!(matches!(
            with(&[("BRAGNAN_OIDC_ISSUER", "https://id.example")]),
            Err(ConfigError::Missing("BRAGNAN_OIDC_CLIENT_ID"))
        ));
        let o = with(&[
            ("BRAGNAN_OIDC_ISSUER", "https://id.example"),
            ("BRAGNAN_OIDC_CLIENT_ID", "b"),
        ])
        .expect("valid")
        .oidc
        .expect("oidc on");
        assert_eq!(
            (o.name.as_str(), o.scopes.as_str()),
            ("single sign-on", "openid email profile")
        );
        assert!(!o.link_by_email && o.client_secret.is_none());
        // Nobody gets an account from the provider unless the operator says so.
        assert!(o.owner_subject.is_none() && !o.create_accounts);
        let on = [
            ("BRAGNAN_OIDC_ISSUER", "https://id.example"),
            ("BRAGNAN_OIDC_CLIENT_ID", "b"),
        ];
        let o = with(
            &[
                &on[..],
                &[
                    ("BRAGNAN_OIDC_OWNER_SUBJECT", " u42 "),
                    ("BRAGNAN_OIDC_CREATE_ACCOUNTS", "true"),
                ],
            ]
            .concat(),
        )
        .expect("valid")
        .oidc
        .expect("oidc on");
        assert_eq!(o.owner_subject.as_deref(), Some("u42"));
        assert!(o.create_accounts);
        let long = "s".repeat(256);
        assert!(with(&[&on[..], &[("BRAGNAN_OIDC_OWNER_SUBJECT", long.as_str())]].concat()).is_err());
        assert!(with(&[&on[..], &[("BRAGNAN_OIDC_CREATE_ACCOUNTS", "maybe")]].concat()).is_err());
        // Without a provider the two settings mean nothing and are not read.
        assert!(
            with(&[("BRAGNAN_OIDC_OWNER_SUBJECT", "u42")])
                .expect("valid")
                .oidc
                .is_none()
        );
        // Plain http only for a local provider, and never in production.
        for issuer in ["http://id.example", "ftp://id.example"] {
            assert!(with(&[("BRAGNAN_OIDC_ISSUER", issuer), ("BRAGNAN_OIDC_CLIENT_ID", "b")]).is_err());
        }
        assert!(
            with(&[
                ("BRAGNAN_OIDC_ISSUER", "http://localhost:8080"),
                ("BRAGNAN_OIDC_CLIENT_ID", "b")
            ])
            .is_err()
        );
        assert!(
            with(&[
                ("BRAGNAN_MODE", "development"),
                ("BRAGNAN_OIDC_ISSUER", "http://localhost:8080"),
                ("BRAGNAN_OIDC_CLIENT_ID", "b")
            ])
            .is_ok()
        );
        assert!(
            with(&[
                ("BRAGNAN_OIDC_ISSUER", "https://id.example"),
                ("BRAGNAN_OIDC_CLIENT_ID", "b"),
                ("BRAGNAN_OIDC_SCOPES", "email profile")
            ])
            .is_err()
        );
    }

    #[test]
    fn a_company_directory_is_optional_and_checked() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://bragnan.example"),
            ("DATABASE_URL", "postgres://x"),
        ];
        let with = |extra: &[(&str, &str)]| cfg(&[&base[..], extra].concat());
        let none = with(&[]).expect("valid");
        assert!(none.saml.is_none() && none.ldap.is_none());

        let saml = |extra: &[(&str, &str)]| with(extra).map(|c| c.saml.expect("on"));
        let url = saml(&[("BRAGNAN_SAML_METADATA_URL", "https://id.example/metadata")]).expect("valid");
        assert_eq!(
            url.metadata,
            SamlMetadata::Url("https://id.example/metadata".into())
        );
        assert!(!url.link_by_email && !url.create_accounts);
        let file = saml(&[("BRAGNAN_SAML_METADATA", " <EntityDescriptor/> ")]).expect("valid");
        assert_eq!(file.metadata, SamlMetadata::Xml("<EntityDescriptor/>".into()));
        for wrong in [
            ("BRAGNAN_SAML_METADATA_URL", "http://id.example/metadata"),
            ("BRAGNAN_SAML_METADATA_URL", "http://localhost/metadata"),
            ("BRAGNAN_SAML_METADATA", "https://id.example/metadata"),
        ] {
            assert!(with(&[wrong]).is_err(), "{wrong:?}");
        }

        const BASE: (&str, &str) = ("BRAGNAN_LDAP_BASE_DN", "dc=example,dc=org");
        let ldap = |url: &str, extra: &[(&str, &str)]| {
            with(&[&[("BRAGNAN_LDAP_URL", url), BASE], extra].concat()).map(|c| c.ldap.expect("on"))
        };
        let plain = ("BRAGNAN_LDAP_ENCRYPTION", "none");
        for (url, extra, security, port) in [
            ("ldaps://dir.example.org", &[][..], LdapSecurity::Tls, 636),
            ("ldaps://dir.example.org", &[plain][..], LdapSecurity::Tls, 636),
            ("ldap://dir.example.org/", &[][..], LdapSecurity::StartTls, 389),
            ("ldap://lldap:3890", &[plain][..], LdapSecurity::None, 3890),
        ] {
            let l = ldap(url, extra).expect("valid");
            assert_eq!((l.security, l.port), (security, port), "{url}");
            assert!(l.bind.is_none() && !l.create_accounts && l.filter == LDAP_FILTER);
        }
        assert!(matches!(
            with(&[("BRAGNAN_LDAP_URL", "ldaps://dir.example.org")]),
            Err(ConfigError::Missing("BRAGNAN_LDAP_BASE_DN"))
        ));
        // A name without a password would be let in by most directories, whoever it is.
        assert!(
            ldap(
                "ldaps://dir.example.org",
                &[("BRAGNAN_LDAP_BIND_DN", "cn=reader")]
            )
            .is_err()
        );
        for url in [
            "https://dir.example.org",
            "ldaps://",
            "ldaps://u:p@dir.example.org",
            "ldaps://d/ou=x",
        ] {
            assert!(ldap(url, &[]).is_err(), "{url}");
        }
        for filter in ["uid={login}", "(uid=ada)"] {
            assert!(ldap("ldaps://d", &[("BRAGNAN_LDAP_FILTER", filter)]).is_err());
        }
    }

    #[test]
    fn managed_provider_is_optional_and_checked() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://bragnan.example"),
            ("DATABASE_URL", "postgres://x"),
        ];
        let with = |extra: &[(&str, &str)]| cfg(&[&base[..], extra].concat());
        const URL: (&str, &str) = ("BRAGNAN_MANAGED_PROVIDER_URL", "https://models.example/v1/");
        const KEY: (&str, &str) = ("BRAGNAN_MANAGED_PROVIDER_KEY", "key-0123456789");
        assert!(with(&[]).expect("valid").managed_provider.is_none());
        // A key alone turns nothing on; a URL alone is a mistake.
        assert!(with(&[KEY]).expect("valid").managed_provider.is_none());
        assert!(matches!(
            with(&[URL]),
            Err(ConfigError::Missing("BRAGNAN_MANAGED_PROVIDER_KEY"))
        ));
        let m = with(&[URL, KEY]).expect("valid").managed_provider.expect("on");
        assert_eq!(
            (m.base_url.as_str(), m.name.as_str(), m.model.as_deref()),
            ("https://models.example/v1/", "Included models", None)
        );
        assert_eq!(m.api_key.expose(), "key-0123456789");
        assert!(!format!("{m:?}").contains("key-0123456789"));
        let m = with(&[
            URL,
            KEY,
            ("BRAGNAN_MANAGED_PROVIDER_NAME", " Hosted models "),
            ("BRAGNAN_MANAGED_PROVIDER_MODEL", "vendor/model-1"),
        ])
        .expect("valid")
        .managed_provider
        .expect("on");
        assert_eq!(
            (m.name.as_str(), m.model.as_deref()),
            ("Hosted models", Some("vendor/model-1"))
        );
        assert_eq!(m.profiles, ManagedProfileModels::default());
        // One model per profile, and a light one; each is optional.
        let m = with(&[
            URL,
            KEY,
            ("BRAGNAN_MANAGED_PROVIDER_MODEL_ECONOMICAL", " vendor/small "),
            ("BRAGNAN_MANAGED_PROVIDER_MODEL_PERFORMANCE", "vendor/large"),
            ("BRAGNAN_MANAGED_PROVIDER_MODEL_LIGHT", "vendor/tiny"),
        ])
        .expect("valid")
        .managed_provider
        .expect("on");
        assert_eq!(
            m.profiles,
            ManagedProfileModels {
                economical: Some("vendor/small".into()),
                balanced: None,
                performance: Some("vendor/large".into()),
                light: Some("vendor/tiny".into()),
            }
        );
        let long_model = "m".repeat(201);
        for key in [
            "BRAGNAN_MANAGED_PROVIDER_MODEL_ECONOMICAL",
            "BRAGNAN_MANAGED_PROVIDER_MODEL_BALANCED",
            "BRAGNAN_MANAGED_PROVIDER_MODEL_PERFORMANCE",
            "BRAGNAN_MANAGED_PROVIDER_MODEL_LIGHT",
        ] {
            assert!(with(&[URL, KEY, (key, &long_model)]).is_err(), "{key}");
        }
        // Plain http only on loopback, and never in production.
        for url in [
            "http://models.example/v1",
            "ftp://models.example",
            "https://models.example/v1?x=1",
            "https://user:pw@models.example/v1",
            "http://localhost:8080/v1",
        ] {
            assert!(
                with(&[("BRAGNAN_MANAGED_PROVIDER_URL", url), KEY]).is_err(),
                "{url}"
            );
        }
        assert!(
            with(&[
                ("BRAGNAN_MODE", "development"),
                ("BRAGNAN_MANAGED_PROVIDER_URL", "http://localhost:8080/v1"),
                KEY
            ])
            .is_ok()
        );
        assert!(with(&[URL, ("BRAGNAN_MANAGED_PROVIDER_KEY", "short")]).is_err());
        assert!(with(&[URL, ("BRAGNAN_MANAGED_PROVIDER_KEY", "has a space in it")]).is_err());
        let long = "n".repeat(81);
        assert!(with(&[URL, KEY, ("BRAGNAN_MANAGED_PROVIDER_NAME", &long)]).is_err());
    }

    #[test]
    fn requires_public_url_and_database() {
        assert!(matches!(
            cfg(&[]),
            Err(ConfigError::Missing("BRAGNAN_PUBLIC_URL"))
        ));
        assert!(matches!(
            cfg(&[("BRAGNAN_PUBLIC_URL", "http://localhost:3000")]),
            Err(ConfigError::Missing("DATABASE_URL"))
        ));
    }

    #[test]
    fn production_requires_https_for_remote_hosts() {
        let err = cfg(&[
            ("BRAGNAN_PUBLIC_URL", "http://example.org"),
            ("DATABASE_URL", "postgres://x"),
        ]);
        assert!(matches!(
            err,
            Err(ConfigError::Invalid {
                key: "BRAGNAN_PUBLIC_URL",
                ..
            })
        ));
        let ok = cfg(&[
            ("BRAGNAN_PUBLIC_URL", "http://localhost:3000/"),
            ("DATABASE_URL", "postgres://x"),
        ])
        .expect("loopback http allowed");
        assert_eq!(ok.public_url, "http://localhost:3000");
        assert!(!ok.secure_cookies());
    }

    #[test]
    fn mode_parsing_and_fake_provider_gate() {
        assert_eq!("DEMO".parse::<Mode>().ok(), Some(Mode::Demo));
        assert!(Mode::Test.allows_fake_providers());
        assert!(!Mode::Production.allows_fake_providers());
        assert!(!Mode::Development.allows_fake_providers());
        assert!("nope".parse::<Mode>().is_err());
    }

    #[test]
    fn smtp_is_optional_and_validated() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://b.example"),
            ("DATABASE_URL", "postgres://x"),
        ];
        let c = cfg(&base).expect("valid");
        assert!(c.smtp.is_none());
        let mut with = base.to_vec();
        with.push(("BRAGNAN_SMTP_HOST", "smtp.example"));
        assert!(matches!(
            cfg(&with),
            Err(ConfigError::Missing("BRAGNAN_SMTP_FROM"))
        ));
        with.push(("BRAGNAN_SMTP_FROM", "Bragnan <b@example.org>"));
        with.push(("BRAGNAN_SMTP_USERNAME", "b"));
        with.push(("BRAGNAN_SMTP_PASSWORD", "hunter2"));
        let c = cfg(&with).expect("valid");
        let smtp = c.smtp.as_ref().expect("smtp");
        assert_eq!((smtp.port, smtp.security), (587, SmtpSecurity::StartTls));
        assert!(!format!("{c:?}").contains("hunter2"));
        with.push(("BRAGNAN_SMTP_SECURITY", "ssl"));
        assert!(cfg(&with).is_err());
        let mut bad = base.to_vec();
        bad.push(("BRAGNAN_PUSH_CONTACT", "admin@example.org"));
        assert!(cfg(&bad).is_err());
    }

    /// Push services take `mailto:` and `https:` contacts (RFC 8292); Apple's refuses every message
    /// signed with a `localhost` one, so notifications turned on at `http://localhost:3100` never
    /// arrived.
    #[test]
    fn push_services_never_get_a_contact_they_refuse() {
        let contact = |public: &str, set: Option<&str>| {
            let mut vars = vec![("BRAGNAN_PUBLIC_URL", public), ("DATABASE_URL", "postgres://x")];
            vars.extend(set.map(|v| ("BRAGNAN_PUSH_CONTACT", v)));
            cfg(&vars).expect("valid").push_contact
        };
        assert_eq!(contact("https://b.example.org", None), "https://b.example.org");
        for private in [
            "http://localhost:3100",
            "https://localhost",
            "https://192.168.1.20",
            "https://[fd00::1]",
            "https://bragnan",
            "https://bragnan.local",
            "https://nas.home.arpa",
        ] {
            assert_eq!(contact(private, None), env!("CARGO_PKG_REPOSITORY"), "{private}");
        }
        assert!(env!("CARGO_PKG_REPOSITORY").starts_with("https://"));
        assert_eq!(
            contact("http://localhost:3100", Some("mailto:ops@example.org")),
            "mailto:ops@example.org"
        );
    }

    #[test]
    fn database_url_is_redacted_in_debug() {
        let c = cfg(&[
            ("BRAGNAN_PUBLIC_URL", "https://bragnan.example"),
            ("DATABASE_URL", "postgres://user:hunter2@db/bragnan"),
        ])
        .expect("valid");
        assert!(!format!("{c:?}").contains("hunter2"));
    }

    #[test]
    fn only_a_published_build_in_production_that_nobody_hosts_is_counted() {
        let there = Some("https://count.example.test/v1/installs");
        let read = |pairs: &[(&str, &str)], mode, built_in| {
            let map: HashMap<String, String> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            install_count_from(&|k: &str| map.get(k).cloned(), mode, built_in)
        };
        let yes = [("BRAGNAN_INSTALL_COUNT", "on")];
        let counted = read(&yes, Mode::Production, there).unwrap_or_default();
        assert_eq!((counted.on, counted.url.as_deref()), (Some(true), there));
        let unanswered = read(&[("BRAGNAN_INSTALL_COUNT", "")], Mode::Production, there).unwrap_or_default();
        assert_eq!(unanswered.on, None);
        let hosted = [yes[0], ("BRAGNAN_CLOUD_DOMAINS_URL", "https://host.example.test")];
        for (pairs, mode, built_in) in [
            (&yes[..], Mode::Production, None),
            (&yes[..], Mode::Production, Some("")),
            (&yes[..], Mode::Test, there),
            (&yes[..], Mode::Demo, there),
            (&hosted[..], Mode::Production, there),
        ] {
            assert!(
                read(pairs, mode, built_in).is_ok_and(|c| c.url.is_none()),
                "{mode:?} {pairs:?}"
            );
        }
        assert!(read(&[("BRAGNAN_INSTALL_COUNT", "maybe")], Mode::Production, there).is_err());
    }

    #[test]
    fn update_checks_work_without_a_setting_in_published_images() {
        let key = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        let built_in = (Some("https://releases.example.test/list.json"), Some(key));
        let read = |pairs: &[(&str, &str)], built_in| {
            let map: HashMap<String, String> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            updates_from(&|k: &str| map.get(k).cloned(), built_in)
        };
        // The address in compose.yml is empty unless someone sets it.
        let url = |pairs, built_in| {
            read(pairs, built_in)
                .unwrap_or_else(|e| panic!("{e}"))
                .map(|u| u.manifest_url)
        };
        let empty = &[
            ("BRAGNAN_UPDATE_MANIFEST_URL", ""),
            ("BRAGNAN_UPDATE_PUBLIC_KEY", ""),
        ];
        assert_eq!(url(empty, built_in).as_deref(), built_in.0);
        assert_eq!(url(empty, (None, None)), None, "a build of one's own has none");
        assert_eq!(
            url(empty, (built_in.0, Some(""))),
            None,
            "never a list without a key"
        );
        assert_eq!(url(&[("BRAGNAN_UPDATE_MANIFEST_URL", "off")], built_in), None);
        // Another list comes with its own key.
        let other = (
            "BRAGNAN_UPDATE_MANIFEST_URL",
            "https://other.example.test/list.json",
        );
        assert!(read(&[other], built_in).is_err());
        assert_eq!(
            url(&[other, ("BRAGNAN_UPDATE_PUBLIC_KEY", key)], built_in).as_deref(),
            Some(other.1)
        );
    }

    #[test]
    fn the_manager_needs_a_base_url_and_a_long_token() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
            ("DATABASE_URL", "postgres://localhost/x"),
        ];
        let with = |more: &[(&str, &str)]| cfg(&[&base[..], more].concat());
        assert!(with(&[]).is_ok_and(|c| c.manager.is_none()));
        let token = "0123456789abcdefghijklmnopqrstuvwxyz";
        let url = ("BRAGNAN_MANAGER_URL", "http://manager:8097");
        assert!(with(&[url, ("BRAGNAN_MANAGER_TOKEN", token)]).is_ok_and(|c| c.manager.is_some()));
        assert!(with(&[url]).is_err());
        assert!(with(&[url, ("BRAGNAN_MANAGER_TOKEN", "short")]).is_err());
        let path = ("BRAGNAN_MANAGER_URL", "http://manager:8097/x");
        assert!(with(&[path, ("BRAGNAN_MANAGER_TOKEN", token)]).is_err());
    }

    #[test]
    fn relaynest_needs_a_base_url_and_one_of_its_tokens() {
        let base = [
            ("BRAGNAN_PUBLIC_URL", "https://b.example.test"),
            ("DATABASE_URL", "postgres://localhost/x"),
        ];
        let with = |more: &[(&str, &str)]| cfg(&[&base[..], more].concat());
        assert!(with(&[]).is_ok_and(|c| c.relaynest.is_none() && c.dns_json_url == DNS_JSON_URL));
        let token = "rn_ABCDEFGHIJ_0123456789abcdefghij0123456789ABCDEFGHIJ";
        let url = ("BRAGNAN_RELAYNEST_URL", "http://relaynest-api:3333");
        assert!(with(&[url, ("BRAGNAN_RELAYNEST_TOKEN", token)]).is_ok_and(|c| c.relaynest.is_some()));
        assert!(with(&[url]).is_err());
        assert!(with(&[url, ("BRAGNAN_RELAYNEST_TOKEN", "rn_short_x")]).is_err());
        let path = ("BRAGNAN_RELAYNEST_URL", "http://relaynest-api:3333/api");
        assert!(with(&[path, ("BRAGNAN_RELAYNEST_TOKEN", token)]).is_err());
        // DNS lookups go to an HTTPS endpoint in production.
        assert!(with(&[("BRAGNAN_DNS_JSON_URL", "http://dns.example.test/q")]).is_err());
        // What install.sh way-in writes, and nothing else.
        assert!(with(&[("BRAGNAN_WAY_IN", "")]).is_ok_and(|c| c.way_in.is_none()));
        for (written, way) in [
            ("tailscale", WayIn::Tailscale),
            ("tailscale-public", WayIn::TailscalePublic),
            ("cloudflare", WayIn::Cloudflare),
        ] {
            assert!(with(&[("BRAGNAN_WAY_IN", written)]).is_ok_and(|c| c.way_in == Some(way)));
        }
        assert!(with(&[("BRAGNAN_WAY_IN", "ngrok")]).is_err());
        // The pages of the hosting account are https:// addresses, and optional.
        assert!(with(&[]).is_ok_and(|c| c.cloud_domains_url.is_none() && c.cloud_account_url.is_none()));
        let account = "BRAGNAN_CLOUD_ACCOUNT_URL";
        assert!(
            with(&[(account, "https://cloud.example.org/account")])
                .is_ok_and(|c| c.cloud_account_url.as_deref() == Some("https://cloud.example.org/account"))
        );
        assert!(with(&[(account, " ")]).is_ok_and(|c| c.cloud_account_url.is_none()));
        for bad in [
            "http://cloud.example.org/account",
            "javascript:alert(1)",
            "/account",
        ] {
            assert!(with(&[(account, bad)]).is_err(), "{bad}");
        }
        // The subscription is read with a key, by an instance that knows where it is managed.
        let page = (account, "https://cloud.example.org/account");
        let read = (
            "BRAGNAN_CLOUD_SUBSCRIPTION_URL",
            "https://cloud.example.org/v1/subscription",
        );
        let key = (
            "BRAGNAN_CLOUD_SUBSCRIPTION_KEY",
            "brs_0123456789abcdefghij0123456789abcdefghij",
        );
        assert!(with(&[page, read, key]).is_ok_and(|c| c.cloud_subscription.is_some()));
        assert!(with(&[page, key]).is_ok_and(|c| c.cloud_subscription.is_none()));
        assert!(with(&[page, read]).is_err());
        assert!(with(&[read, key]).is_err());
        assert!(with(&[page, read, ("BRAGNAN_CLOUD_SUBSCRIPTION_KEY", "brs_short")]).is_err());
        let plain = ("BRAGNAN_CLOUD_SUBSCRIPTION_URL", "http://cloud.example.org/v1/s");
        assert!(with(&[page, plain, key]).is_err());
        assert!(
            with(&[(
                "BRAGNAN_CLOUD_DOMAINS_URL",
                "https://cloud.example.org/instances/i1/domains/"
            )])
            .is_ok_and(
                |c| c.cloud_domains_url.as_deref() == Some("https://cloud.example.org/instances/i1/domains")
            )
        );
        assert!(with(&[("BRAGNAN_CLOUD_DOMAINS_URL", "http://cloud.example.org/d")]).is_err());
    }
}
