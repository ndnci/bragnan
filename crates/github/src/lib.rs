//! GitHub (ADR-0078).
//!
//! - [`app`]: the instance's GitHub App, registered from a manifest by an administrator; its
//!   secrets sealed by the vault.
//! - [`account`]: each person's connection, a user access token got through the web flow with
//!   PKCE, renewed under a row lock; the installations and repositories that token can see.
//! - [`repos`]: what the agent's tools do in a repository, always with the person's own token.
//! - [`drafts`]: app drafts pushed to a repository, one commit per revision.
//! - [`webhook`]: deliveries checked against the app's secret, deduplicated, and turned into
//!   automation events and notifications for the people who can see the repository.
//!
//! Every request goes through the egress guard to GitHub's two addresses only. Tokens and keys
//! never leave this crate except as the credentials of one request; they are not logged, returned,
//! put in prompts or events.

pub mod account;
pub mod app;
pub mod drafts;
mod http;
mod jwt;
pub mod repos;
#[cfg(feature = "testing")]
pub mod testing;
pub mod webhook;

use std::sync::Arc;

use bragnan_core::config::Config;
use bragnan_core::error::{Error, ErrorKind};

/// Vault purpose of the app's sealed secrets (also listed for key rotation).
pub const APP_PURPOSE: &str = "github.app";
/// Vault purpose of a person's sealed tokens (also listed for key rotation).
pub const TOKENS_PURPOSE: &str = "github.tokens";
/// Vault purpose of a sign-in attempt's sealed PKCE verifier (also listed for key rotation).
pub const ATTEMPT_PURPOSE: &str = "github.attempt";

/// Where GitHub sends the browser back after a sign-in, under the public address.
pub const CALLBACK_PATH: &str = "/api/v1/github/callback";
/// Where GitHub sends the browser back after registering the app from its manifest.
pub const MANIFEST_CALLBACK_PATH: &str = "/api/v1/github/manifest/callback";
/// Where GitHub sends the browser after an installation is added or changed.
pub const SETUP_PATH: &str = "/api/v1/github/setup";
/// Where GitHub delivers events.
pub const WEBHOOK_PATH: &str = "/api/v1/github/webhook";

/// The REST API version every request asks for.
pub const API_VERSION: &str = "2026-03-10";

/// Where GitHub is, and this instance's public address.
#[derive(Clone, Debug)]
pub struct Settings {
    /// `https://github.com`, or a stand-in in tests.
    pub web_url: String,
    /// `https://api.github.com`, or a stand-in in tests.
    pub api_url: String,
    /// `BRAGNAN_PUBLIC_URL`, without a final slash.
    pub public_url: String,
    /// Origins on a private network that may be reached: only a stand-in's, in tests.
    pub private_origins: Arc<Vec<String>>,
}

impl Settings {
    pub fn from_config(cfg: &Config) -> Self {
        let web_url = cfg.github.url.trim_end_matches('/').to_owned();
        let api_url = cfg.github.api_url.trim_end_matches('/').to_owned();
        let mut private = Vec::new();
        for u in [&web_url, &api_url] {
            if let Ok(url) = url::Url::parse(u)
                && url.scheme() == "http"
            {
                let origin = url.origin().ascii_serialization();
                if !private.contains(&origin) {
                    private.push(origin);
                }
            }
        }
        Settings {
            web_url,
            api_url,
            public_url: cfg.public_url.trim_end_matches('/').to_owned(),
            private_origins: Arc::new(private),
        }
    }

    pub fn callback_url(&self) -> String {
        format!("{}{CALLBACK_PATH}", self.public_url)
    }

    /// Where GitHub delivers events to this instance.
    pub fn hook_url(&self) -> String {
        format!("{}{WEBHOOK_PATH}", self.public_url)
    }

    /// Why GitHub could not deliver events to this instance, if it could not: `not_https` or
    /// `local_address`. GitHub only reaches a public HTTPS address.
    pub fn webhooks_blocked(&self) -> Option<&'static str> {
        let Ok(url) = url::Url::parse(&self.public_url) else {
            return Some("local_address");
        };
        if url.scheme() != "https" {
            return Some("not_https");
        }
        let local = match url.host() {
            Some(url::Host::Domain(d)) => {
                d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local") || !d.contains('.')
            }
            Some(url::Host::Ipv4(ip)) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
            None => true,
        };
        local.then_some("local_address")
    }
}

/// Why GitHub could not be used. The codes are stable (API fields, statuses shown on screen).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// No administrator has set up the GitHub App.
    #[error("not_configured")]
    NotConfigured,
    /// The person has not connected GitHub.
    #[error("not_connected")]
    NotConnected,
    /// GitHub no longer accepts the connection: connect again.
    #[error("needs_reconnect")]
    NeedsReconnect,
    /// The egress guard refused the address.
    #[error("not_allowed")]
    NotAllowed,
    #[error("unreachable")]
    Unreachable,
    /// The attempt is unknown, used, expired, or another person's.
    #[error("expired")]
    Expired,
    /// The person cancelled on GitHub.
    #[error("denied")]
    Denied,
    /// GitHub has no such repository, file or branch, or the token cannot see it.
    #[error("not_found")]
    NotFound,
    /// GitHub refuses: the token lacks the permission, or a limit was reached.
    #[error("forbidden")]
    Forbidden,
    /// GitHub refuses the change as it is (its validation).
    #[error("rejected")]
    Rejected(String),
    /// The branch moved on GitHub since the last push.
    #[error("diverged")]
    Diverged,
    #[error("too_large")]
    TooLarge,
    #[error("invalid_response")]
    InvalidResponse,
}

impl Failure {
    pub fn code(&self) -> &'static str {
        match self {
            Failure::NotConfigured => "not_configured",
            Failure::NotConnected => "not_connected",
            Failure::NeedsReconnect => "needs_reconnect",
            Failure::NotAllowed => "not_allowed",
            Failure::Unreachable => "unreachable",
            Failure::Expired => "expired",
            Failure::Denied => "denied",
            Failure::NotFound => "not_found",
            Failure::Forbidden => "forbidden",
            Failure::Rejected(_) => "rejected",
            Failure::Diverged => "diverged",
            Failure::TooLarge => "too_large",
            Failure::InvalidResponse => "invalid_response",
        }
    }
}

impl From<Failure> for Error {
    fn from(f: Failure) -> Self {
        match f {
            Failure::NotConfigured => Error::new(
                ErrorKind::Unavailable,
                "GitHub is not set up on this instance. An administrator can set it up in Administration, GitHub.",
            ),
            Failure::NotConnected => Error::new(
                ErrorKind::Conflict,
                "GitHub is not connected. Connect it in My Bragnan, GitHub.",
            ),
            Failure::NeedsReconnect => Error::new(
                ErrorKind::Conflict,
                "GitHub no longer accepts this connection. Connect it again in My Bragnan, GitHub.",
            ),
            Failure::NotFound => Error::new(
                ErrorKind::NotFound,
                "GitHub has nothing there, or the connection cannot see it.",
            ),
            Failure::Forbidden => Error::new(
                ErrorKind::Forbidden,
                "GitHub refused: the app or the account lacks the permission, or a limit was reached.",
            ),
            Failure::Rejected(m) => {
                Error::new(ErrorKind::Validation, format!("GitHub refused the change: {m}"))
            }
            Failure::Diverged => Error::new(
                ErrorKind::Conflict,
                "The branch changed on GitHub since the last push.",
            ),
            Failure::Expired => {
                Error::new(ErrorKind::BadRequest, "This GitHub sign-in expired. Start again.")
            }
            other => Error::new(
                ErrorKind::Unavailable,
                format!("GitHub could not be used ({}).", other.code()),
            ),
        }
    }
}

/// A GitHub login or organization name: letters, digits and single hyphens, 39 characters at most.
pub fn valid_login(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 39
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
}

/// `owner/name`, as GitHub spells a repository.
pub fn valid_repository(s: &str) -> bool {
    match s.split_once('/') {
        Some((owner, name)) => {
            valid_login(owner)
                && !name.is_empty()
                && name.len() <= 100
                && name != "."
                && name != ".."
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        }
        None => false,
    }
}

/// A branch name GitHub and git accept (a safe subset of `git check-ref-format`).
pub fn valid_branch(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && !s.starts_with('/')
        && !s.ends_with('/')
        && !s.ends_with(".lock")
        && !s.starts_with('-')
        && !s.contains("..")
        && !s.contains("//")
        && !s.contains("@{")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn settings(public: &str) -> Settings {
        Settings {
            web_url: "https://github.com".into(),
            api_url: "https://api.github.com".into(),
            public_url: public.into(),
            private_origins: Arc::new(Vec::new()),
        }
    }

    #[test]
    fn events_only_reach_a_public_https_address() {
        assert_eq!(settings("https://bragnan.example.org").webhooks_blocked(), None);
        assert_eq!(
            settings("http://bragnan.example.org").webhooks_blocked(),
            Some("not_https")
        );
        for local in [
            "https://localhost:3000",
            "https://bragnan.local",
            "https://nas",
            "https://192.168.1.4",
            "https://10.0.0.2",
            "https://[::1]",
        ] {
            assert_eq!(
                settings(local).webhooks_blocked(),
                Some("local_address"),
                "{local}"
            );
        }
    }

    #[test]
    fn names_are_checked_as_github_spells_them() {
        assert!(valid_login("octo-cat"));
        assert!(!valid_login("-octo"));
        assert!(!valid_login("octo--cat"));
        assert!(!valid_login(&"a".repeat(40)));
        assert!(valid_repository("octo-cat/hello.world_2"));
        assert!(!valid_repository("octo-cat/.."));
        assert!(!valid_repository("octo-cat"));
        assert!(!valid_repository("octo cat/x"));
        assert!(valid_branch("bragnan/fix-readme"));
        assert!(!valid_branch("a..b"));
        assert!(!valid_branch("main.lock"));
        assert!(!valid_branch("x@{1}"));
        assert!(!valid_branch("-f"));
    }
}
