//! The memory each service of Bragnan may use (ADR-0133), chosen in the app. The manager knows the services, the
//! variables of `.env` that hold their limits and the least each one starts with; a request only names a service
//! and gives a number.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A service whose memory can be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerService)]
pub enum Service {
    Api,
    Worker,
    Web,
    Voice,
    Models,
    Antivirus,
    Search,
    Signal,
}

/// No server has more: a number beyond it is a mistake.
const MOST_MB: u32 = 4 * 1024 * 1024;

impl Service {
    pub const ALL: [Self; 8] = [
        Self::Api,
        Self::Worker,
        Self::Web,
        Self::Voice,
        Self::Models,
        Self::Antivirus,
        Self::Search,
        Self::Signal,
    ];

    /// Its Compose service, which is also its name for `install.sh memory`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Worker => "worker",
            Self::Web => "web",
            Self::Voice => "voice",
            Self::Models => "models",
            Self::Antivirus => "antivirus",
            Self::Search => "search",
            Self::Signal => "signal",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The variable of `.env` that `compose.yml` reads.
    pub fn variable(self) -> &'static str {
        match self {
            Self::Api => "BRAGNAN_API_MEMORY",
            Self::Worker => "BRAGNAN_WORKER_MEMORY",
            Self::Web => "BRAGNAN_WEB_MEMORY",
            Self::Voice => "BRAGNAN_VOICE_MEMORY",
            Self::Models => "BRAGNAN_LOCAL_MODELS_MEMORY",
            Self::Antivirus => "BRAGNAN_ANTIVIRUS_MEMORY",
            Self::Search => "BRAGNAN_SEARCH_MEMORY",
            Self::Signal => "BRAGNAN_SIGNAL_MEMORY",
        }
    }

    /// The least it starts with, in MB: below, Linux would stop it again and again.
    pub fn least_mb(self) -> u32 {
        match self {
            Self::Api | Self::Web | Self::Search => 256,
            Self::Signal => 384,
            Self::Worker => 512,
            Self::Voice | Self::Models => 1024,
            // The list of known malware is kept in memory.
            Self::Antivirus => 2048,
        }
    }

    /// What it gets when nobody chose, in MB, on a machine with `machine_mb`.
    pub fn default_mb(self, machine_mb: u32) -> u32 {
        match self {
            Self::Api => 1024,
            Self::Worker | Self::Voice => 2048,
            Self::Web | Self::Search => 512,
            Self::Signal => 768,
            Self::Antivirus => 3072,
            // Three quarters of the machine, as the installer does.
            Self::Models => machine_mb / 4 * 3,
        }
    }

    /// Whether a number can be a limit of this service. The installer also compares it with the machine.
    pub fn accepts(self, mb: u32) -> bool {
        (self.least_mb()..=MOST_MB).contains(&mb)
    }
}

/// What a service may use, and what it could.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ServerServiceMemory)]
pub struct ServiceMemory {
    pub service: Service,
    /// It is part of this install now; the choice of one that is not counts once it is added.
    pub installed: bool,
    /// Its limit, in MB; `null` when it has none.
    #[schema(required = true)]
    pub mb: Option<u32>,
    /// The limit differs from what Bragnan gives by itself.
    pub chosen: bool,
    pub default_mb: u32,
    pub least_mb: u32,
}

/// A limit as `compose.yml` takes it (`1g`, `512m`, a number of bytes), in MB. `Some(0)` is no limit.
fn megabytes(text: &str) -> Option<u32> {
    let text = text.trim().to_ascii_lowercase();
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let number: f64 = digits.parse().ok().filter(|n: &f64| *n >= 0.0)?;
    let mb = match &text[digits.len()..] {
        "g" | "gb" => number * 1024.0,
        "m" | "mb" => number,
        "k" | "kb" => number / 1024.0,
        "" | "b" => number / 1024.0 / 1024.0,
        _ => return None,
    };
    Some(mb.min(f64::from(MOST_MB)).round() as u32)
}

/// Every service with its limit, from the settings of the install. `setting` reads `.env`.
pub fn read(
    machine_bytes: u64,
    setting: impl Fn(&str) -> Option<String>,
    installed: impl Fn(Service) -> bool,
) -> Vec<ServiceMemory> {
    let machine_mb = u32::try_from(machine_bytes >> 20).unwrap_or(MOST_MB);
    Service::ALL
        .into_iter()
        .map(|service| {
            let default_mb = service.default_mb(machine_mb);
            let set = setting(service.variable()).and_then(|v| megabytes(&v));
            // `compose.yml` leaves the models without a limit when the installer wrote none.
            let mb = set.unwrap_or(if service == Service::Models { 0 } else { default_mb });
            ServiceMemory {
                service,
                installed: installed(service),
                mb: (mb > 0).then_some(mb),
                // The installer writes the default of the models down, to the nearest megabyte.
                chosen: set.is_some_and(|n| n.abs_diff(default_mb) > 2),
                default_mb,
                least_mb: service.least_mb(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const COMPOSE: &str = include_str!("../../../deploy/compose/compose.yml");
    const INSTALLER: &str = include_str!("../../../deploy/install/install.sh");

    #[test]
    fn limits_are_read_as_compose_writes_them() {
        for (text, mb) in [
            ("1g", 1024),
            ("1.5G", 1536),
            ("512m", 512),
            ("512MB", 512),
            ("1048576k", 1024),
            ("1073741824", 1024),
            ("0", 0),
        ] {
            assert_eq!(megabytes(text), Some(mb), "{text}");
        }
        for bad in ["", "much", "-1g", "1t"] {
            assert_eq!(megabytes(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_service_says_its_limit_and_whether_somebody_chose_it() {
        let env = |k: &str| match k {
            "BRAGNAN_API_MEMORY" => Some("2g".to_owned()),
            "BRAGNAN_WEB_MEMORY" => Some("512m".to_owned()),
            "BRAGNAN_SEARCH_MEMORY" => Some("0".to_owned()),
            "BRAGNAN_LOCAL_MODELS_MEMORY" => Some("6143m".to_owned()),
            _ => None,
        };
        let read = read(8 << 30, env, |s| s != Service::Voice);
        let of = |s: Service| read.iter().find(|m| m.service == s).unwrap();
        assert_eq!((of(Service::Api).mb, of(Service::Api).chosen), (Some(2048), true));
        assert!(!of(Service::Web).chosen, "the same as the default");
        assert_eq!(
            (of(Service::Worker).mb, of(Service::Worker).chosen),
            (Some(2048), false)
        );
        assert_eq!((of(Service::Search).mb, of(Service::Search).chosen), (None, true));
        assert!(!of(Service::Models).chosen);
        assert!(!of(Service::Voice).installed);
    }

    #[test]
    fn a_number_below_what_a_service_needs_is_refused() {
        for s in Service::ALL {
            assert!(!s.accepts(s.least_mb() - 1) && s.accepts(s.least_mb()));
            assert!(s.default_mb(4096) >= s.least_mb(), "{s:?}");
            assert!(!s.accepts(u32::MAX));
            assert_eq!(Service::named(s.name()), Some(s));
        }
        assert_eq!(Service::named("postgres"), None);
    }

    /// The three places that know the limits say the same: this file, `compose.yml` and the installer.
    #[test]
    fn compose_and_the_installer_agree() {
        for s in Service::ALL {
            let line = COMPOSE
                .lines()
                .find(|l| l.contains(&format!("mem_limit: ${{{}:-", s.variable())))
                .unwrap_or_else(|| panic!("compose.yml has no limit for {s:?}"));
            let written = line.split(":-").nth(1).unwrap().trim_end_matches('}');
            if s != Service::Models {
                assert_eq!(megabytes(written), Some(s.default_mb(0)), "{s:?}");
            }
            let line = format!("    {}) echo {} {} ;;", s.name(), s.variable(), s.least_mb());
            assert!(INSTALLER.contains(&line), "install.sh lacks: {line}");
        }
    }
}
