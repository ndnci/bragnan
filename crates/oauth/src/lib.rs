//! OAuth connections (C-005, ADR-0024).
//!
//! A person signs in at another service so that Bragnan may act there for them: their email at
//! Google or Microsoft (apps the administrator registered), or an MCP server (found and registered
//! on the fly, [`discovery`]).
//!
//! - [`flow`]: the authorization code flow with PKCE (S256). An attempt is single use, lasts ten
//!   minutes and can only be completed by the person who started it.
//! - [`connections`]: the resulting connections, with their tokens sealed in the row. An access
//!   token is refreshed under a row lock when it is about to expire, so a rotating refresh token
//!   is never used twice. A connection the service refuses is marked for a new sign-in. Removing
//!   a connection revokes its tokens at the service when it offers revocation (RFC 7009).
//!
//! - [`chatgpt`] and [`openrouter`]: subscriptions a person already pays for, used for models
//!   (ADR-0070): a ChatGPT plan through OpenAI's sign-in for open-source apps, and an OpenRouter
//!   key made by OpenRouter's own sign-in.
//!
//! Tokens never leave this crate except as the bearer of one outgoing request; they are not
//! logged, audited, returned by the API or given to the model. Every request goes through the
//! egress guard.

pub mod chatgpt;
pub mod connections;
pub mod discovery;
pub mod flow;
mod http;
pub mod openrouter;
#[cfg(feature = "testing")]
pub mod stand_in;
#[cfg(feature = "testing")]
pub mod testing;

use std::sync::Arc;

use bragnan_core::config::{Config, OAuthAppConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::Secret;
use bragnan_net::{Policy, Url};
use serde::{Deserialize, Serialize};

/// AAD purpose of a connection's sealed tokens (also listed for key rotation).
pub const TOKENS_PURPOSE: &str = "oauth.tokens";
/// AAD purpose of an attempt's sealed PKCE verifier (also listed for key rotation).
pub const ATTEMPT_PURPOSE: &str = "oauth.attempt";
/// Where services send the browser back, under the public URL.
pub const CALLBACK_PATH: &str = "/api/v1/oauth/callback";

/// Who issues the tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = OAuthProvider)]
pub enum Provider {
    Google,
    Microsoft,
    /// The authorization server of an MCP server.
    Mcp,
    /// OpenAI's sign-in, for a ChatGPT plan (ADR-0070).
    Chatgpt,
    /// OpenRouter's sign-in, which makes an API key (ADR-0070).
    Openrouter,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::Microsoft => "microsoft",
            Provider::Mcp => "mcp",
            Provider::Chatgpt => "chatgpt",
            Provider::Openrouter => "openrouter",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "google" => Some(Provider::Google),
            "microsoft" => Some(Provider::Microsoft),
            "mcp" => Some(Provider::Mcp),
            "chatgpt" => Some(Provider::Chatgpt),
            "openrouter" => Some(Provider::Openrouter),
            _ => None,
        }
    }

    /// Whether the connection carries its own endpoints and client (found or registered during the
    /// sign-in) rather than an app the administrator configured.
    pub(crate) fn self_described(self) -> bool {
        matches!(self, Provider::Mcp | Provider::Chatgpt)
    }
}

/// What a connection is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Mail,
    Mcp,
    /// A model provider (ADR-0070).
    Model,
    Calendar,
}

impl Purpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Purpose::Mail => "mail",
            Purpose::Mcp => "mcp",
            Purpose::Model => "model",
            Purpose::Calendar => "calendar",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "mail" => Some(Purpose::Mail),
            "mcp" => Some(Purpose::Mcp),
            "model" => Some(Purpose::Model),
            "calendar" => Some(Purpose::Calendar),
            _ => None,
        }
    }
}

/// Scopes asked of a configured provider for email (IMAP and SMTP with XOAUTH2), and among them
/// those the person must grant for the connection to be usable.
pub fn mail_scopes(p: Provider) -> (&'static [&'static str], &'static [&'static str]) {
    match p {
        Provider::Google => (
            &["openid", "email", "https://mail.google.com/"],
            &["https://mail.google.com/"],
        ),
        Provider::Microsoft => (
            &[
                "openid",
                "email",
                "offline_access",
                "https://outlook.office.com/IMAP.AccessAsUser.All",
                "https://outlook.office.com/SMTP.Send",
            ],
            &[
                "https://outlook.office.com/IMAP.AccessAsUser.All",
                "https://outlook.office.com/SMTP.Send",
            ],
        ),
        Provider::Mcp | Provider::Chatgpt | Provider::Openrouter => (&[], &[]),
    }
}

/// Scopes asked of a configured provider for calendars, and among them those the person must
/// grant. They are asked only when a calendar is connected, in a connection of their own, so a
/// mail token never carries calendar access and the reverse.
pub fn calendar_scopes(p: Provider) -> (&'static [&'static str], &'static [&'static str]) {
    match p {
        Provider::Google => (
            &[
                "openid",
                "email",
                "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
                "https://www.googleapis.com/auth/calendar.events",
            ],
            &[
                "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
                "https://www.googleapis.com/auth/calendar.events",
            ],
        ),
        Provider::Microsoft => (
            &[
                "openid",
                "email",
                "offline_access",
                "https://graph.microsoft.com/Calendars.ReadWrite",
            ],
            &["https://graph.microsoft.com/Calendars.ReadWrite"],
        ),
        Provider::Mcp => (&[], &[]),
    }
}

/// Scopes asked for a purpose, and those that must be granted.
pub fn scopes_for(purpose: Purpose, p: Provider) -> (&'static [&'static str], &'static [&'static str]) {
    match purpose {
        Purpose::Mail => mail_scopes(p),
        Purpose::Calendar => calendar_scopes(p),
        Purpose::Mcp | Purpose::Model => (&[], &[]),
    }
}

/// An app the administrator registered at a provider (confidential client).
pub struct App {
    pub client_id: String,
    pub client_secret: Secret<String>,
    pub auth_url: String,
    pub token_url: String,
    pub revoke_url: Option<String>,
}

impl From<&OAuthAppConfig> for App {
    fn from(c: &OAuthAppConfig) -> Self {
        App {
            client_id: c.client_id.clone(),
            client_secret: c.client_secret.clone(),
            auth_url: c.auth_url.clone(),
            token_url: c.token_url.clone(),
            revoke_url: c.revoke_url.clone(),
        }
    }
}

/// What the flows need from the configuration.
#[derive(Clone, Default)]
pub struct Clients {
    pub google: Option<Arc<App>>,
    pub microsoft: Option<Arc<App>>,
    /// `BRAGNAN_PUBLIC_URL` + [`CALLBACK_PATH`].
    pub redirect_uri: String,
    /// Origins on private networks that may be reached: `BRAGNAN_MCP_PRIVATE`, and the local
    /// endpoints of configured apps (HTTP on loopback is only accepted outside production).
    pub private_origins: Arc<Vec<String>>,
    /// Where the subscription services are, and the instance's public URL (ADR-0070).
    pub subscriptions: Arc<Subscriptions>,
}

/// The subscription services (ADR-0070), from [`bragnan_core::config::SubscriptionsConfig`].
#[derive(Debug, Clone)]
pub struct Subscriptions {
    pub public_url: String,
    pub chatgpt_issuer: String,
    pub chatgpt_api_url: String,
    pub openrouter_url: String,
}

impl Default for Subscriptions {
    fn default() -> Self {
        use bragnan_core::config::{CHATGPT_API_URL, CHATGPT_ISSUER, OPENROUTER_URL};
        Subscriptions {
            public_url: "http://localhost:3000".into(),
            chatgpt_issuer: CHATGPT_ISSUER.into(),
            chatgpt_api_url: CHATGPT_API_URL.into(),
            openrouter_url: OPENROUTER_URL.into(),
        }
    }
}

impl std::fmt::Debug for Clients {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clients")
            .field("google", &self.google.is_some())
            .field("microsoft", &self.microsoft.is_some())
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

impl Clients {
    pub fn from_config(cfg: &Config) -> Self {
        let mut private = cfg.mcp_private.clone();
        let subs = &cfg.subscriptions;
        let apps = [&cfg.oauth_google, &cfg.oauth_microsoft]
            .into_iter()
            .flatten()
            .flat_map(|app| [Some(&app.auth_url), Some(&app.token_url), app.revoke_url.as_ref()])
            .flatten();
        // Subscription services are only moved to loopback HTTP by tests (configuration refuses it
        // in production).
        let services = [&subs.chatgpt_issuer, &subs.chatgpt_api_url, &subs.openrouter_url];
        for u in apps.chain(services) {
            if let Ok(url) = Url::parse(u)
                && url.scheme() == "http"
            {
                let origin = url.origin().ascii_serialization();
                if !private.contains(&origin) {
                    private.push(origin);
                }
            }
        }
        Clients {
            google: cfg.oauth_google.as_ref().map(|a| Arc::new(App::from(a))),
            microsoft: cfg.oauth_microsoft.as_ref().map(|a| Arc::new(App::from(a))),
            redirect_uri: format!("{}{CALLBACK_PATH}", cfg.public_url.trim_end_matches('/')),
            private_origins: Arc::new(private),
            subscriptions: Arc::new(Subscriptions {
                public_url: cfg.public_url.trim_end_matches('/').to_owned(),
                chatgpt_issuer: subs.chatgpt_issuer.clone(),
                chatgpt_api_url: subs.chatgpt_api_url.clone(),
                openrouter_url: subs.openrouter_url.clone(),
            }),
        }
    }

    /// The configured app of a provider (never for [`Provider::Mcp`]).
    pub fn app(&self, p: Provider) -> Option<&App> {
        match p {
            Provider::Google => self.google.as_deref(),
            Provider::Microsoft => self.microsoft.as_deref(),
            Provider::Mcp | Provider::Chatgpt | Provider::Openrouter => None,
        }
    }

    /// Checks an address before any request: a valid `http(s)` URL without credentials or
    /// fragment, public HTTPS unless its origin is allowed on a private network.
    pub(crate) fn checked(&self, raw: &str) -> Result<(Url, Policy), Failure> {
        let url = bragnan_net::validate_url(raw).map_err(|_| Failure::InvalidResponse)?;
        if url.fragment().is_some() {
            return Err(Failure::InvalidResponse);
        }
        let origin = url.origin().ascii_serialization();
        let policy = if self.private_origins.contains(&origin) {
            Policy::AllowPrivate
        } else {
            Policy::PublicOnly
        };
        Ok((url, policy))
    }
}

/// Why a sign-in or a token could not be had. The codes are stable (API fields, URL fragments).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The administrator did not set up this provider.
    NotConfigured,
    /// The address is not allowed by the egress guard.
    NotAllowed,
    Unreachable,
    /// The server does not announce OAuth (no protected resource or authorization server metadata).
    NotOAuth,
    /// The authorization server does not support PKCE with S256.
    NoPkce,
    /// The authorization server does not let clients register themselves.
    NoRegistration,
    /// The service refused (its error code, kept short).
    Refused(String),
    /// The person cancelled or refused at the service.
    Denied,
    /// The attempt is unknown, used, expired, or another person's.
    Expired,
    InvalidResponse,
    /// The person did not grant what Bragnan needs.
    MissingScopes,
    /// The service no longer accepts the connection: sign in again.
    NeedsReconnect,
    /// A new sign-in came back as another account than the one it was for (ChatGPT).
    AccountMismatch,
    /// The browser came back from somewhere else than this computer (ChatGPT only accepts
    /// `127.0.0.1`): Bragnan must be opened on the computer it runs on.
    LoopbackOnly,
}

impl Failure {
    pub fn code(&self) -> &'static str {
        match self {
            Failure::NotConfigured => "not_configured",
            Failure::NotAllowed => "not_allowed",
            Failure::Unreachable => "unreachable",
            Failure::NotOAuth => "not_oauth",
            Failure::NoPkce => "no_pkce",
            Failure::NoRegistration => "no_registration",
            Failure::Refused(_) => "refused",
            Failure::Denied => "denied",
            Failure::Expired => "expired",
            Failure::InvalidResponse => "invalid_response",
            Failure::MissingScopes => "missing_scopes",
            Failure::NeedsReconnect => "needs_reconnect",
            Failure::AccountMismatch => "account_mismatch",
            Failure::LoopbackOnly => "loopback_only",
        }
    }

    /// The failure as a field error of a form.
    pub fn into_field(self, field: &str) -> Error {
        Error::field(field, self.code())
    }
}

impl From<Failure> for Error {
    fn from(f: Failure) -> Self {
        match f {
            Failure::NeedsReconnect | Failure::MissingScopes => Error::new(
                ErrorKind::Conflict,
                "This connected account needs a new sign-in (My Bragnan → Connected accounts).",
            ),
            Failure::NotConfigured => Error::new(
                ErrorKind::Unavailable,
                "This sign-in is not set up on this instance.",
            ),
            other => Error::new(
                ErrorKind::Unavailable,
                format!("The connected service could not be used ({}).", other.code()),
            ),
        }
    }
}

/// Splits a space-separated scope string.
pub(crate) fn scope_list(s: &str) -> Vec<String> {
    s.split_whitespace().take(50).map(str::to_owned).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn providers_and_purposes_round_trip() {
        for p in [
            Provider::Google,
            Provider::Microsoft,
            Provider::Mcp,
            Provider::Chatgpt,
            Provider::Openrouter,
        ] {
            assert_eq!(Provider::parse(p.as_str()), Some(p));
        }
        for p in [Purpose::Mail, Purpose::Mcp, Purpose::Model, Purpose::Calendar] {
            assert_eq!(Purpose::parse(p.as_str()), Some(p));
        }
        assert_eq!(Provider::parse("github"), None);
    }

    #[test]
    fn required_mail_scopes_are_asked() {
        for p in [Provider::Google, Provider::Microsoft] {
            for purpose in [Purpose::Mail, Purpose::Calendar] {
                let (asked, required) = scopes_for(purpose, p);
                assert!(!required.is_empty());
                assert!(required.iter().all(|r| asked.contains(r)));
            }
        }
        // A calendar connection never asks for mail, and a mail connection never for calendars.
        for p in [Provider::Google, Provider::Microsoft] {
            let mail = mail_scopes(p).1;
            assert!(calendar_scopes(p).0.iter().all(|s| !mail.contains(s)));
        }
    }

    #[test]
    fn only_listed_private_origins_are_allowed() {
        let c = Clients {
            private_origins: Arc::new(vec!["http://127.0.0.1:9000".into()]),
            ..Clients::default()
        };
        assert_eq!(
            c.checked("http://127.0.0.1:9000/token").unwrap().1,
            Policy::AllowPrivate
        );
        assert_eq!(
            c.checked("https://as.example.org/token").unwrap().1,
            Policy::PublicOnly
        );
        assert!(c.checked("https://u:p@as.example.org/token").is_err());
        assert!(c.checked("ftp://as.example.org/").is_err());
        assert!(c.checked("https://as.example.org/#x").is_err());
    }
}
