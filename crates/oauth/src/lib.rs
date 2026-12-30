//! OAuth connections (C-005, ADR-0024).
//!
//! A person signs in at another service so that Bragnan may act there for them: their email at
//! Google or Microsoft, their drive at Google, Microsoft or Dropbox (apps the administrator
//! registered), an MCP server (found and registered on the fly, [`discovery`]), or a web API they connected
//! themselves, with an app of their own there (ADR-0272).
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
/// Where the document that describes Bragnan is served (see [`discovery::client_document`]).
pub const CLIENT_PATH: &str = "/api/v1/oauth/client.json";

/// Who issues the tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = OAuthProvider)]
pub enum Provider {
    Google,
    Microsoft,
    /// Dropbox (drives only).
    Dropbox,
    /// The authorization server of an MCP server.
    Mcp,
    /// A web API the person connected, where they registered an app of their own (ADR-0272).
    Api,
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
            Provider::Dropbox => "dropbox",
            Provider::Mcp => "mcp",
            Provider::Api => "api",
            Provider::Chatgpt => "chatgpt",
            Provider::Openrouter => "openrouter",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "google" => Some(Provider::Google),
            "microsoft" => Some(Provider::Microsoft),
            "dropbox" => Some(Provider::Dropbox),
            "mcp" => Some(Provider::Mcp),
            "api" => Some(Provider::Api),
            "chatgpt" => Some(Provider::Chatgpt),
            "openrouter" => Some(Provider::Openrouter),
            _ => None,
        }
    }

    /// Whether the connection carries its own endpoints and client (found or registered during the
    /// sign-in, or given by the person) rather than an app the administrator configured.
    pub(crate) fn self_described(self) -> bool {
        matches!(self, Provider::Mcp | Provider::Api | Provider::Chatgpt)
    }
}

/// What a connection is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Mail,
    Mcp,
    /// A web API the person connected (ADR-0272).
    Api,
    /// A model provider (ADR-0070).
    Model,
    Calendar,
    /// An address book, read only (ADR-0192).
    Contacts,
    /// A personal drive (ADR-0072).
    Drive,
}

impl Purpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Purpose::Mail => "mail",
            Purpose::Mcp => "mcp",
            Purpose::Api => "api",
            Purpose::Model => "model",
            Purpose::Calendar => "calendar",
            Purpose::Contacts => "contacts",
            Purpose::Drive => "drive",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "mail" => Some(Purpose::Mail),
            "mcp" => Some(Purpose::Mcp),
            "api" => Some(Purpose::Api),
            "model" => Some(Purpose::Model),
            "calendar" => Some(Purpose::Calendar),
            "contacts" => Some(Purpose::Contacts),
            "drive" => Some(Purpose::Drive),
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
        Provider::Dropbox | Provider::Mcp | Provider::Api | Provider::Chatgpt | Provider::Openrouter => {
            (&[], &[])
        }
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
        Provider::Dropbox | Provider::Mcp | Provider::Api | Provider::Chatgpt | Provider::Openrouter => {
            (&[], &[])
        }
    }
}

/// Scopes asked of a configured provider for contacts, read only, and among them those the person must grant.
pub fn contacts_scopes(p: Provider) -> (&'static [&'static str], &'static [&'static str]) {
    match p {
        Provider::Google => (
            &[
                "openid",
                "email",
                "https://www.googleapis.com/auth/contacts.readonly",
            ],
            &["https://www.googleapis.com/auth/contacts.readonly"],
        ),
        Provider::Microsoft => (
            &[
                "openid",
                "email",
                "offline_access",
                "https://graph.microsoft.com/Contacts.Read",
            ],
            &["https://graph.microsoft.com/Contacts.Read"],
        ),
        Provider::Dropbox | Provider::Mcp | Provider::Api | Provider::Chatgpt | Provider::Openrouter => {
            (&[], &[])
        }
    }
}

/// Google Drive scope for files Bragnan created or was given (non-sensitive): the default.
pub const GOOGLE_DRIVE_FILE: &str = "https://www.googleapis.com/auth/drive.file";
/// Google Drive scope for the whole drive (restricted: a hosted service needs Google's
/// verification). Only when the administrator chooses it (`BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS=full`).
pub const GOOGLE_DRIVE_FULL: &str = "https://www.googleapis.com/auth/drive";

/// Scopes asked of a provider for a drive (ADR-0072), and among them those the person must grant.
/// The narrowest that work: Google `drive.file` unless the administrator chose the whole drive,
/// Microsoft `Files.ReadWrite` (the person's own files), Dropbox the file scopes.
pub fn drive_scopes(p: Provider, google_full: bool) -> (Vec<&'static str>, Vec<&'static str>) {
    match p {
        Provider::Google => {
            let drive = if google_full {
                GOOGLE_DRIVE_FULL
            } else {
                GOOGLE_DRIVE_FILE
            };
            (vec!["openid", "email", drive], vec![drive])
        }
        Provider::Microsoft => (
            vec![
                "openid",
                "email",
                "offline_access",
                "https://graph.microsoft.com/Files.ReadWrite",
            ],
            vec!["https://graph.microsoft.com/Files.ReadWrite"],
        ),
        Provider::Dropbox => (
            vec![
                "openid",
                "email",
                "account_info.read",
                "files.metadata.read",
                "files.content.read",
                "files.content.write",
            ],
            vec!["files.metadata.read", "files.content.read", "files.content.write"],
        ),
        Provider::Mcp | Provider::Api | Provider::Chatgpt | Provider::Openrouter => (vec![], vec![]),
    }
}

/// Scopes asked for a purpose, and those that must be granted.
/// `google_drive_full`: the administrator chose the whole Google Drive (drives only).
pub fn scopes_for(
    purpose: Purpose,
    p: Provider,
    google_drive_full: bool,
) -> (Vec<&'static str>, Vec<&'static str>) {
    let fixed = |(asked, required): (&'static [&'static str], &'static [&'static str])| {
        (asked.to_vec(), required.to_vec())
    };
    match purpose {
        Purpose::Mail => fixed(mail_scopes(p)),
        Purpose::Calendar => fixed(calendar_scopes(p)),
        Purpose::Contacts => fixed(contacts_scopes(p)),
        Purpose::Drive => drive_scopes(p, google_drive_full),
        Purpose::Mcp | Purpose::Api | Purpose::Model => (Vec::new(), Vec::new()),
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
    pub dropbox: Option<Arc<App>>,
    /// Google Drive sign-ins ask for the whole drive instead of `drive.file` (ADR-0072).
    pub google_drive_full: bool,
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
            .field("dropbox", &self.dropbox.is_some())
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

impl Clients {
    /// The address of the document that describes Bragnan: its client ID at the servers that read it.
    /// They only accept `https`.
    pub fn client_document(&self) -> Option<String> {
        let base = self.redirect_uri.strip_suffix(CALLBACK_PATH)?;
        base.starts_with("https://")
            .then(|| format!("{base}{CLIENT_PATH}"))
    }

    /// The same, which also reaches these origins on private networks: those an administrator allowed for APIs.
    pub fn also_reaching(&self, origins: &[String]) -> Self {
        let mut all = self.private_origins.as_ref().clone();
        all.extend(
            origins
                .iter()
                .filter(|o| !self.private_origins.contains(o))
                .cloned(),
        );
        Clients {
            private_origins: Arc::new(all),
            ..self.clone()
        }
    }

    pub fn from_config(cfg: &Config) -> Self {
        let mut private = cfg.mcp_private.clone();
        let subs = &cfg.subscriptions;
        let apps = [&cfg.oauth_google, &cfg.oauth_microsoft, &cfg.oauth_dropbox]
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
            dropbox: cfg.oauth_dropbox.as_ref().map(|a| Arc::new(App::from(a))),
            google_drive_full: cfg.google_drive_full,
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

    /// The configured app of a provider (never for [`Provider::Mcp`] nor [`Provider::Api`]).
    pub fn app(&self, p: Provider) -> Option<&App> {
        match p {
            Provider::Google => self.google.as_deref(),
            Provider::Microsoft => self.microsoft.as_deref(),
            Provider::Dropbox => self.dropbox.as_deref(),
            Provider::Mcp | Provider::Api | Provider::Chatgpt | Provider::Openrouter => None,
        }
    }

    /// Whether the service knows the app an administrator registered there: a made-up code is
    /// exchanged, which it refuses in any case, for another reason when the app's ID or secret is
    /// wrong. Microsoft may refuse the code before it looks at the secret: a sign-in then tells.
    pub async fn check_app(&self, p: Provider) -> Result<(), Failure> {
        let app = self.app(p).ok_or(Failure::NotConfigured)?;
        let auth = http::ClientAuth {
            client_id: app.client_id.clone(),
            secret: Some(zeroize::Zeroizing::new(app.client_secret.expose().clone())),
            method: http::Method::Post,
        };
        let params = [
            ("grant_type", "authorization_code"),
            ("code", "bragnan-settings-check"),
            ("redirect_uri", self.redirect_uri.as_str()),
        ];
        match http::token(self, &app.token_url, &auth, &params).await {
            Err(http::TokenError::Rejected(code))
                if matches!(code.as_str(), "invalid_client" | "unauthorized_client") =>
            {
                Err(Failure::Refused(code))
            }
            Err(http::TokenError::Failed(e)) => Err(e),
            Ok(_) | Err(http::TokenError::Rejected(_)) => Ok(()),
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
            Provider::Dropbox,
            Provider::Mcp,
            Provider::Api,
            Provider::Chatgpt,
            Provider::Openrouter,
        ] {
            assert_eq!(Provider::parse(p.as_str()), Some(p));
        }
        for p in [
            Purpose::Mail,
            Purpose::Mcp,
            Purpose::Api,
            Purpose::Model,
            Purpose::Calendar,
            Purpose::Contacts,
            Purpose::Drive,
        ] {
            assert_eq!(Purpose::parse(p.as_str()), Some(p));
        }
        assert_eq!(Provider::parse("github"), None);
    }

    #[test]
    fn required_mail_scopes_are_asked() {
        for p in [Provider::Google, Provider::Microsoft] {
            for purpose in [Purpose::Mail, Purpose::Calendar, Purpose::Contacts] {
                let (asked, required) = scopes_for(purpose, p, false);
                assert!(!required.is_empty());
                assert!(required.iter().all(|r| asked.contains(r)));
            }
        }
        // A calendar connection never asks for mail, and a mail connection never for calendars.
        for p in [Provider::Google, Provider::Microsoft] {
            let mail = mail_scopes(p).1;
            assert!(calendar_scopes(p).0.iter().all(|s| !mail.contains(s)));
            // Contacts are only read, and nothing else is asked with them.
            let contacts = contacts_scopes(p).1;
            assert!(
                contacts
                    .iter()
                    .all(|s| s.to_lowercase().contains("contacts.read"))
            );
            assert!(calendar_scopes(p).0.iter().all(|s| !contacts.contains(s)));
        }
    }

    #[test]
    fn drive_scopes_are_the_narrowest_that_work() {
        for p in [Provider::Google, Provider::Microsoft, Provider::Dropbox] {
            let (asked, required) = drive_scopes(p, false);
            assert!(!required.is_empty() && required.iter().all(|r| asked.contains(r)));
        }
        // Google: drive.file unless the administrator chose the whole drive.
        assert!(
            drive_scopes(Provider::Google, false)
                .0
                .contains(&GOOGLE_DRIVE_FILE)
        );
        assert!(
            !drive_scopes(Provider::Google, false)
                .0
                .contains(&GOOGLE_DRIVE_FULL)
        );
        assert!(
            drive_scopes(Provider::Google, true)
                .0
                .contains(&GOOGLE_DRIVE_FULL)
        );
        // Microsoft: the person's own files, never every file they can reach.
        assert!(
            !drive_scopes(Provider::Microsoft, false)
                .0
                .iter()
                .any(|s| s.ends_with(".All"))
        );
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
