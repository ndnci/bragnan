//! Email accounts (C-001): IMAP to search, read and keep drafts, SMTP to send, and commands sent
//! to the agent by email, accepted only when the receiving server authenticated them.
//!
//! - Every connection goes through the egress guard: the host is resolved once, every address is
//!   checked, and the connection is made to a checked address (no second lookup). Private
//!   addresses (a local bridge such as Proton Mail Bridge, a test server) are reached only when an
//!   administrator listed `host:port` in `BRAGNAN_MAIL_PRIVATE_HOSTS`; only those may skip TLS.
//! - Passwords are sealed in the account row (envelope encryption, purpose `mail.password`) and
//!   opened just for the connection; they never reach the model, logs or events.
//! - Messages read from a mailbox are untrusted content: tools mark them as such.

pub mod accounts;
pub mod auth;
pub mod compose;
pub mod folder_names;
pub mod imap;
pub mod inbound;
pub mod parse;
pub mod smtp;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::way_out::{self, Out};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Connections and single commands give up after this long.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Largest message read in full.
pub const MAX_MESSAGE: usize = 25 * 1024 * 1024;

/// Instance settings that apply to every account.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// `host:port` pairs on private networks that accounts may use, lowercase.
    pub private_hosts: Vec<String>,
    /// Sign-in with Google or Microsoft (XOAUTH2), when the administrator set it up (C-005).
    pub oauth: bragnan_oauth::Clients,
    /// The way out of the person whose mailbox it is (ADR-0137); never to a private host.
    pub out: Option<Out>,
}

impl Settings {
    fn allows_private(&self, host: &str, port: u16) -> bool {
        let key = format!("{}:{port}", host.to_ascii_lowercase());
        self.private_hosts.contains(&key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    /// TLS from the first byte (IMAP 993, SMTP 465).
    Tls,
    /// Plain connection upgraded with STARTTLS (IMAP 143, SMTP 587).
    StartTls,
    /// No encryption: only for an allowed private host.
    None,
}

impl Security {
    pub fn as_str(self) -> &'static str {
        match self {
            Security::Tls => "tls",
            Security::StartTls => "starttls",
            Security::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "tls" => Some(Security::Tls),
            "starttls" => Some(Security::StartTls),
            "none" => Some(Security::None),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
}

/// Sign-in for both servers. Debug hides the password.
pub struct Credentials {
    pub username: String,
    /// The password, or with `xoauth2` an OAuth access token.
    pub password: Zeroizing<String>,
    /// Sign in with SASL XOAUTH2 (Google, Microsoft) instead of a password.
    pub xoauth2: bool,
}

/// Servers of the providers people sign in to with OAuth.
pub fn oauth_servers(provider: bragnan_oauth::Provider) -> Option<(Server, Server)> {
    let s = |host: &str, port: u16, security: Security| Server {
        host: host.into(),
        port,
        security,
    };
    match provider {
        bragnan_oauth::Provider::Google => Some((
            s("imap.gmail.com", 993, Security::Tls),
            s("smtp.gmail.com", 465, Security::Tls),
        )),
        bragnan_oauth::Provider::Microsoft => Some((
            s("outlook.office365.com", 993, Security::Tls),
            s("smtp.office365.com", 587, Security::StartTls),
        )),
        bragnan_oauth::Provider::Dropbox
        | bragnan_oauth::Provider::Mcp
        | bragnan_oauth::Provider::Api
        | bragnan_oauth::Provider::Chatgpt
        | bragnan_oauth::Provider::Openrouter => None,
    }
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .field("xoauth2", &self.xoauth2)
            .finish_non_exhaustive()
    }
}

/// A connection problem, with a stable code for the interface: `not_allowed`, `tls_required`,
/// `unreachable`, `way_out`, `tls`, `auth_failed`, `rejected` (a message, not the sign-in), `protocol`.
pub fn fail(code: &'static str) -> Error {
    let message = match code {
        "not_allowed" => "This mail server is on a private network that is not allowed.",
        "tls_required" => "This mail server must be reached with TLS.",
        "unreachable" => "The mail server did not answer.",
        "way_out" => {
            "The way out chosen for mail let nothing through, and nothing was sent directly instead. It can be \
             checked in My Bragnan → Ways out."
        }
        "tls" => "A secure connection to the mail server could not be made.",
        "auth_failed" => "The mail server refused the sign-in.",
        "rejected" => "The mail server refused the message.",
        _ => "The mail server answered something unexpected.",
    };
    let mut e = Error::new(ErrorKind::Unavailable, message);
    e.fields.push(bragnan_core::error::FieldError {
        field: "server".into(),
        code: code.into(),
    });
    e
}

/// Checks a host name the person typed (no scheme, path or spaces).
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':'))
}

/// Resolves the server and checks every address against the egress policy.
pub async fn resolve(server: &Server, settings: &Settings) -> Result<Vec<SocketAddr>, Error> {
    if !valid_host(&server.host) || server.port == 0 {
        return Err(Error::field("host", "invalid"));
    }
    let private = settings.allows_private(&server.host, server.port);
    if server.security == Security::None && !private {
        return Err(fail("tls_required"));
    }
    let policy = if private {
        bragnan_net::Policy::AllowPrivate
    } else {
        bragnan_net::Policy::PublicOnly
    };
    // The guard works on URLs; the scheme only selects the HTTPS rule, which mail does not need.
    let url = bragnan_net::Url::parse(&format!("https://{}:{}/", server.host, server.port))
        .map_err(|_| Error::field("host", "invalid"))?;
    bragnan_net::resolve_checked(&url, policy)
        .await
        .map_err(|e| match e {
            bragnan_net::NetError::Forbidden => fail("not_allowed"),
            bragnan_net::NetError::Unresolvable => fail("unreachable"),
            _ => Error::field("host", "invalid"),
        })
}

/// The way out this server is reached by.
pub(crate) fn way_out<'a>(server: &Server, settings: &'a Settings) -> Option<&'a Out> {
    let host = server.host.trim_matches(['[', ']']);
    settings
        .out
        .as_ref()
        .filter(|o| !settings.allows_private(&server.host, server.port) && o.sites.hold(host))
}

/// Opens a TCP connection to the first checked address of the server that answers, by the way out if there is one.
pub async fn connect(
    server: &Server,
    addrs: &[SocketAddr],
    settings: &Settings,
) -> Result<tokio::net::TcpStream, Error> {
    way_out::dial(&server.host, addrs, way_out(server, settings))
        .await
        .map_err(|e| match e {
            bragnan_net::NetError::WayOut(why) => {
                tracing::info!(%why, "the way out of a mailbox let nothing through");
                fail("way_out")
            }
            _ => fail("unreachable"),
        })
}

/// TLS client settings: the system's trusted roots, as the rest of Bragnan uses.
pub fn tls_connector() -> Result<tokio_rustls::TlsConnector, Error> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let config = tokio_rustls::rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|_| fail("tls"))?
        .with_no_client_auth();
    Ok(tokio_rustls::TlsConnector::from(Arc::new(config)))
}

/// The server name presented and checked during the TLS handshake.
pub fn server_name(host: &str) -> Result<tokio_rustls::rustls::pki_types::ServerName<'static>, Error> {
    tokio_rustls::rustls::pki_types::ServerName::try_from(host.trim_matches(['[', ']']).to_owned())
        .map_err(|_| Error::field("host", "invalid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn private_hosts_need_the_administrator_and_plain_text_needs_a_private_host() {
        let local = Server {
            host: "127.0.0.1".into(),
            port: 3143,
            security: Security::None,
        };
        let none = Settings::default();
        let e = resolve(&local, &none)
            .await
            .err()
            .map(|e| e.fields[0].code.clone());
        assert_eq!(e.as_deref(), Some("tls_required"));
        let tls_local = Server {
            security: Security::Tls,
            ..local.clone()
        };
        let e = resolve(&tls_local, &none)
            .await
            .err()
            .map(|e| e.fields[0].code.clone());
        assert_eq!(e.as_deref(), Some("not_allowed"));
        let allowed = Settings {
            private_hosts: vec!["127.0.0.1:3143".into()],
            ..Default::default()
        };
        assert!(resolve(&local, &allowed).await.is_ok());
        for bad in ["imap.example.org/x", "a b", "", "user@host"] {
            let s = Server {
                host: bad.into(),
                ..tls_local.clone()
            };
            assert!(resolve(&s, &allowed).await.is_err(), "{bad}");
        }
    }
}
