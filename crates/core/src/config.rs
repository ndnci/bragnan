//! Typed configuration loaded from environment variables.
//!
//! Every variable is documented in `.env.example`. Missing required values produce explicit errors
//! instead of silent defaults for anything security-relevant.

use std::{fmt, net::SocketAddr, path::PathBuf, str::FromStr};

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
    pub log_format: LogFormat,
    pub metrics_enabled: bool,
    /// Trust `X-Forwarded-For` (only when the API sits behind a reverse proxy you control).
    pub trust_proxy_headers: bool,
    /// Lifetime of web sessions.
    pub session_ttl: time::Duration,
    /// Lifetime of one-time bootstrap tokens.
    pub bootstrap_ttl: time::Duration,
}

impl Config {
    /// Loads configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Loads configuration from an arbitrary lookup function (used by tests).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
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
        let storage_dir = get("BRAGNAN_STORAGE_DIR")
            .unwrap_or_else(|| "./data/objects".into())
            .into();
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
        let metrics_enabled = parse_or(&get, "BRAGNAN_METRICS_ENABLED", false)?;
        let trust_proxy_headers = parse_or(&get, "BRAGNAN_TRUST_PROXY_HEADERS", false)?;
        let session_hours: i64 = parse_or(&get, "BRAGNAN_SESSION_TTL_HOURS", 24 * 14)?;
        let bootstrap_minutes: i64 = parse_or(&get, "BRAGNAN_BOOTSTRAP_TTL_MINUTES", 60)?;

        Ok(Config {
            mode,
            public_url,
            bind_addr,
            database_url: Secret::new(database_url),
            db_max_connections,
            master_key_file,
            storage_dir,
            log_format,
            metrics_enabled,
            trust_proxy_headers,
            session_ttl: time::Duration::hours(session_hours),
            bootstrap_ttl: time::Duration::minutes(bootstrap_minutes),
        })
    }

    /// Whether cookies must carry the `Secure` attribute.
    pub fn secure_cookies(&self) -> bool {
        self.public_url.starts_with("https://")
    }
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
    fn database_url_is_redacted_in_debug() {
        let c = cfg(&[
            ("BRAGNAN_PUBLIC_URL", "https://bragnan.example"),
            ("DATABASE_URL", "postgres://user:hunter2@db/bragnan"),
        ])
        .expect("valid");
        assert!(!format!("{c:?}").contains("hunter2"));
    }
}
