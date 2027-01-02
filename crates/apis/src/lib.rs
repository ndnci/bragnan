//! The web APIs a person connects their assistant to (ADR-0089).
//!
//! A connection says where an API is, how it is signed in to and which item of the vault holds the
//! key. It never holds the key itself: the item is opened for one call, sent to that API only, and
//! removed from what comes back ([`http`]).
//!
//! - [`services`]: ready-made APIs, whose addresses and rules come with Bragnan;
//! - [`openapi`] and [`graphql`]: what an API can do, read from its own document;
//! - [`store`]: the connections of a person (row-level security), what the assistant proposes and
//!   what the person approved;
//! - [`connect`]: checks a key and reads a document before anything is saved;
//! - [`account`]: APIs that act for somebody once they signed in on a page of their own (ADR-0272).

pub mod account;
pub mod connect;
pub mod graphql;
pub mod http;
pub mod oauth2;
pub mod openapi;
pub mod services;
pub mod store;
#[cfg(feature = "testing")]
pub mod testing;

use std::collections::BTreeMap;

use bragnan_core::error::Error;
use bragnan_net::{Policy, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Largest document (OpenAPI or GraphQL schema) read from an API.
pub const MAX_DOCUMENT: usize = 12 * 1024 * 1024;
/// Operations kept from one document.
pub const MAX_OPERATIONS: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = ApiKind)]
pub enum Kind {
    Rest,
    Graphql,
}

/// How an API is signed in to. Nothing here is secret: the key is an item of the vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "as", rename_all = "lowercase", deny_unknown_fields)]
#[schema(as = ApiAuth)]
pub enum Auth {
    /// An open API: no key at all.
    None,
    /// `Authorization: Bearer <key>`.
    Bearer,
    /// `Authorization: Basic <username:password>`, from a login of the vault.
    Basic {
        /// What the user name is for this API: `email`, `email_token`, `user_name` or `any` for a
        /// ready-made service (the screen says it in the person's language), else a few words.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username: Option<String>,
    },
    /// A header of its own, with an optional word before the key.
    Header {
        name: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        prefix: String,
    },
    /// A query parameter; `username`: the one that carries the user name, for an API that wants two
    /// keys (a login of the vault holds both).
    Query {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username: Option<String>,
    },
    /// OAuth 2 client credentials: a login of the vault (client id and secret) is exchanged at
    /// `token_url` for a short-lived token, kept in memory only.
    Oauth2 {
        token_url: String,
        #[serde(default)]
        scopes: Vec<String>,
    },
    /// The person's account there: they sign in on the service's own page, at `authorize_url`, for an app they
    /// registered (OAuth 2 authorization code). A login of the vault holds the ID and the secret of that app;
    /// Bragnan keeps the token of the sign-in, sealed, and renews it (ADR-0272).
    Account {
        authorize_url: String,
        token_url: String,
        #[serde(default)]
        scopes: Vec<String>,
    },
    /// In the JSON body of each call, at this place (`/params/apikey`). Only for a ready-made service whose
    /// every call is one body sent to one address; nobody describes an API this way by hand.
    Body { pointer: String },
}

impl Auth {
    /// How the key leaves, for the assistant: without the key.
    pub fn told(&self) -> String {
        match self {
            Auth::None => "without a key".into(),
            Auth::Bearer => "as `Authorization: Bearer <key>`".into(),
            Auth::Basic { .. } => "as a user name and a password (Basic)".into(),
            Auth::Header { name, prefix } => format!("as `{name}: {}<key>`", Auth::sent_prefix(prefix)),
            Auth::Query { name, .. } => format!("in the address, as `{name}=<key>`"),
            Auth::Oauth2 { .. } => "as a token exchanged for the client ID and secret (OAuth 2)".into(),
            Auth::Account { .. } => {
                "as the token of the person's own account there, signed in on the service's page (OAuth 2)"
                    .into()
            }
            Auth::Body { .. } => "in the body of each call, by itself".into(),
        }
    }

    /// The word before a key in a header as it is sent: a word (`Bot`) is set apart from the key by a
    /// space, which people leave out; `key=` is not.
    pub fn sent_prefix(prefix: &str) -> String {
        if prefix.ends_with(char::is_alphanumeric) {
            format!("{prefix} ")
        } else {
            prefix.to_owned()
        }
    }

    /// Where the person signs in, for an API that wants their account there.
    pub fn sign_in_page(&self) -> Option<&str> {
        match self {
            Auth::Account { authorize_url, .. } => Some(authorize_url),
            _ => None,
        }
    }

    /// The key has two parts, a user name and a password: a login of the vault.
    pub fn needs_login(&self) -> bool {
        matches!(
            self,
            Auth::Basic { .. }
                | Auth::Oauth2 { .. }
                | Auth::Account { .. }
                | Auth::Query {
                    username: Some(_),
                    ..
                }
        )
    }
}

/// An operation an API offers, as its document says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub kind: OperationKind,
    /// The operation's id, or the GraphQL field or type.
    pub name: String,
    /// REST: the HTTP method.
    pub method: Option<String>,
    /// REST: the path after the connection's address, `{x}` for its variable parts.
    pub path: Option<String>,
    pub summary: String,
    /// Everything needed to call it, written for the assistant.
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OperationKind {
    /// A REST operation.
    Rest,
    Query,
    Mutation,
    /// A type of a GraphQL schema.
    Type,
}

impl OperationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            OperationKind::Rest => "rest",
            OperationKind::Query => "query",
            OperationKind::Mutation => "mutation",
            OperationKind::Type => "type",
        }
    }
}

/// What a connection is made of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "lowercase")]
pub enum Setup {
    /// A ready-made service: its rules are read from the catalog each time, so an update of
    /// Bragnan corrects them for everyone.
    Service {
        service: String,
        /// The part of the address that is the person's own (`{domain}`, `{address}`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<String>,
    },
    Custom(Custom),
}

/// A header whose value is in the vault: only which item, never what it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ApiSecretHeader)]
pub struct SecretHeader {
    /// A login or an API key of the vault.
    pub item: Uuid,
    /// A field the person added to it (ADR-0273), by its id. Without one, its key or its password is sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// What is written before its value, as it is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub before: String,
}

/// An API described by hand, or by its document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Custom {
    pub kind: Kind,
    /// Where every call goes: scheme, host and the path all operations share.
    pub base_url: String,
    pub auth: Auth,
    /// Fixed headers the API asks for (a version); never a secret.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Headers filled in from the vault, for an API that wants more than one key. Only the person chooses them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub secret_headers: BTreeMap<String, SecretHeader>,
    #[serde(default)]
    pub openapi_url: Option<String>,
    #[serde(default)]
    pub docs_url: Option<String>,
    /// What to read to know whether the key works (`/users/@me`), when somebody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_path: Option<String>,
}

impl Custom {
    /// The ready-made service at this address: its rules, when it is the same kind of API.
    fn known(&self) -> Option<(Setup, Target)> {
        let (service, address) = services::at(&self.base_url)?;
        let target = service.target(address.as_deref()).ok()?;
        let setup = Setup::Service {
            service: service.id.clone(),
            address,
        };
        (target.kind == self.kind).then_some((setup, target))
    }

    /// What tells whether a key works at this address, when Bragnan knows the service there and calls it with
    /// the headers it needs.
    fn known_check(&self) -> Option<services::Check> {
        let (_, target) = self.known()?;
        let sent = |name: &String| self.headers.keys().any(|h| h.eq_ignore_ascii_case(name));
        target.check.filter(|_| target.headers.keys().all(sent))
    }
}

impl Setup {
    /// The ready-made service at the address of a description made by hand, or its way of signing in when the
    /// description says more than the service does. Anything else stays as it is.
    pub fn or_ready_made(self) -> Setup {
        let Setup::Custom(c) = self else {
            return self;
        };
        let Some((service, target)) = c.known() else {
            return Setup::Custom(c);
        };
        let more = c.openapi_url.is_some()
            || c.test_path.is_some()
            || !c.secret_headers.is_empty()
            || c.headers.keys().any(|h| !target.headers.contains_key(h));
        if more {
            Setup::Custom(Custom {
                auth: target.auth,
                ..c
            })
        } else {
            service
        }
    }

    /// The same connection, its key sent the way the service at its address wants it. `None` when it is sent
    /// so already, and when the key would go somewhere it does not go today.
    pub fn signed_as_its_service(&self, private: &[String]) -> Option<Setup> {
        let Setup::Custom(c) = self else {
            return None;
        };
        let (_, target) = c.known()?;
        let other = Setup::Custom(Custom {
            auth: target.auth,
            ..c.clone()
        });
        let (today, then) = (self.target(private).ok()?, other.target(private).ok()?);
        (today.auth != then.auth && today.key_stays_with(&then)).then_some(other)
    }
}

/// A connection's rules, ready to use.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub kind: Kind,
    pub base_url: String,
    pub auth: Auth,
    pub headers: BTreeMap<String, String>,
    pub secret_headers: BTreeMap<String, SecretHeader>,
    pub openapi_url: Option<String>,
    pub docs_url: Option<String>,
    /// POST paths that only read.
    pub read_posts: Vec<String>,
    /// The only GET paths that just read, for an API that also changes things with a GET. Empty: they all do.
    pub read_gets: Vec<String>,
    pub check: Option<services::Check>,
    /// Operations written by hand, when the service has no document.
    pub operations: Vec<services::ListedOperation>,
}

impl Setup {
    /// The rules of this connection, checked. `private`: the origins an administrator allowed.
    pub fn target(&self, private: &[String]) -> Result<Target, Error> {
        let target = match self {
            Setup::Service { service, address } => {
                let s = services::find(service).ok_or_else(|| Error::field("service", "unknown"))?;
                s.target(address.as_deref())?
            }
            Setup::Custom(c) => Target {
                kind: c.kind,
                base_url: c.base_url.trim().trim_end_matches('/').to_owned(),
                auth: c.auth.clone(),
                headers: c.headers.clone(),
                secret_headers: c.secret_headers.clone(),
                openapi_url: c.openapi_url.clone().filter(|u| !u.trim().is_empty()),
                docs_url: c.docs_url.clone().filter(|u| !u.trim().is_empty()),
                read_posts: Vec::new(),
                read_gets: Vec::new(),
                check: c
                    .test_path
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty() && c.kind == Kind::Rest)
                    .map(|path| services::Check::Rest {
                        method: "GET".into(),
                        path: path.to_owned(),
                        body: None,
                    })
                    .or_else(|| c.known_check()),
                operations: Vec::new(),
            },
        };
        if matches!((self, &target.auth), (Setup::Custom(_), Auth::Body { .. })) {
            return Err(Error::field("auth", "invalid"));
        }
        target.validate(private)?;
        Ok(target)
    }
}

impl Target {
    fn validate(&self, private: &[String]) -> Result<(), Error> {
        let (url, _) = endpoint(&self.base_url, private).map_err(|code| Error::field("base_url", code))?;
        if url.query().is_some() {
            return Err(Error::field("base_url", "invalid"));
        }
        if let Some(u) = &self.openapi_url {
            endpoint(u, private).map_err(|code| Error::field("openapi_url", code))?;
        }
        if let Some(u) = &self.docs_url {
            let url = bragnan_net::validate_url(u.split('#').next().unwrap_or(u));
            if u.len() > 2000 || url.is_err() {
                return Err(Error::field("docs_url", "invalid"));
            }
        }
        if let Some(services::Check::Rest { path, .. }) = &self.check
            && (path.len() > 500 || http::address(&self.base_url, path, None, &self.auth).is_err())
        {
            return Err(Error::field("test_path", "invalid"));
        }
        if self.headers.len() + self.secret_headers.len() > 20 {
            return Err(Error::field("headers", "too_many"));
        }
        for (name, value) in &self.headers {
            http::header_name(name).map_err(|_| Error::field("headers", "invalid"))?;
            if value.len() > 1000 || value.chars().any(char::is_control) {
                return Err(Error::field("headers", "invalid"));
            }
            // A key typed as a header would be kept in clear: the vault is the only place for it.
            let shown = serde_json::json!({ name: value });
            if bragnan_core::redact::redact_json(&shown) != shown {
                return Err(Error::field("headers", "contains_secret"));
            }
        }
        for (name, value) in &self.secret_headers {
            let twice = self.headers.keys().any(|h| h.eq_ignore_ascii_case(name))
                || matches!(&self.auth, Auth::Header { name: key, .. } if key.trim().eq_ignore_ascii_case(name));
            if twice
                || http::header_name(name).is_err()
                || value.before.len() > 100
                || value.before.chars().any(char::is_control)
                || value.field.as_ref().is_some_and(|f| f.is_empty() || f.len() > 60)
            {
                return Err(Error::field("headers", "invalid"));
            }
        }
        match &self.auth {
            Auth::Header { name, prefix } => {
                http::key_header(name).map_err(|_| Error::field("auth", "invalid"))?;
                if prefix.len() > 40 || prefix.chars().any(char::is_control) {
                    return Err(Error::field("auth", "invalid"));
                }
            }
            Auth::Query { name, username } => {
                let bad = |n: &str| n.trim().is_empty() || n.len() > 100;
                if bad(name) || username.as_deref().is_some_and(|u| bad(u) || u == name) {
                    return Err(Error::field("auth", "invalid"));
                }
            }
            Auth::Oauth2 { token_url, scopes }
            | Auth::Account {
                token_url, scopes, ..
            } => {
                endpoint(token_url, private).map_err(|_| Error::field("auth", "token_url"))?;
                if let Some(page) = self.auth.sign_in_page() {
                    let (url, _) =
                        endpoint(page, private).map_err(|_| Error::field("auth", "authorize_url"))?;
                    if url.fragment().is_some() {
                        return Err(Error::field("auth", "authorize_url"));
                    }
                }
                if scopes.len() > 50
                    || scopes
                        .iter()
                        .any(|s| s.len() > 200 || s.contains(char::is_whitespace))
                {
                    return Err(Error::field("auth", "invalid"));
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn host(&self) -> String {
        Url::parse(&self.base_url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase()))
            .unwrap_or_default()
    }

    /// Every place the key is sent to, as origins: the API, and what exchanges the key for a token.
    pub fn key_origins(&self) -> Vec<String> {
        let token_url = match &self.auth {
            Auth::None if self.secret_headers.is_empty() => return Vec::new(),
            Auth::Oauth2 { token_url, .. } | Auth::Account { token_url, .. } => Some(token_url),
            _ => None,
        };
        let mut origins: Vec<String> = Vec::new();
        for url in [Some(&self.base_url), token_url].into_iter().flatten() {
            let origin = Url::parse(url).map(|u| u.origin().ascii_serialization());
            if let Ok(origin) = origin
                && !origins.contains(&origin)
            {
                origins.push(origin);
            }
        }
        origins
    }

    /// Whether today's key may go on with `next`: it goes nowhere it does not go already, and the person signs
    /// in on no other site.
    pub fn key_stays_with(&self, next: &Target) -> bool {
        let known = self.key_origins();
        let page = |t: &Target| {
            let page = t.auth.sign_in_page().and_then(|u| Url::parse(u).ok());
            page.map(|u| u.origin().ascii_serialization())
        };
        next.key_origins().iter().all(|o| known.contains(o))
            && page(next).is_none_or(|p| page(self).as_ref() == Some(&p) || known.contains(&p))
    }

    /// Whether an account signed in to for this API is the one `next` asks for: the same app, the same rights,
    /// and nowhere else to send its token.
    pub fn account_stays_with(&self, next: &Target) -> bool {
        self.auth.sign_in_page().is_some() && self.auth == next.auth && self.key_stays_with(next)
    }

    /// This POST only reads data, the service says so. Where everything goes to one address, what it says is the
    /// method in the body (`/jeeApi.php#cmd::all`), and nothing may be said beside it.
    pub fn post_reads(&self, path: &str, told: &Value) -> bool {
        let bare = path.split('?').next().unwrap_or(path);
        let method = told["body"]["method"].as_str();
        let alone = bare == path && told["query"].as_object().is_none_or(|q| q.is_empty());
        self.read_posts.iter().any(|p| match p.split_once('#') {
            Some((p, reads)) => alone && method == Some(reads) && path_matches(p, bare),
            None => path_matches(p, bare),
        })
    }

    /// This GET only reads data. Where a service lists those that do, an address written in any other way counts
    /// as a change.
    pub fn get_reads(&self, path: &str) -> bool {
        if matches!(self.auth, Auth::Body { .. }) {
            return false;
        }
        if self.read_gets.is_empty() {
            return true;
        }
        let bare = path.split('?').next().unwrap_or(path);
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-');
        bare.bytes().all(plain) && self.read_gets.iter().any(|p| path_matches(p, bare))
    }
}

/// `pattern` (`/databases/{id}/query`) covers `path`.
fn path_matches(pattern: &str, path: &str) -> bool {
    let (mut a, mut b) = (pattern.split('/'), path.trim_end_matches('/').split('/'));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(p), Some(x)) if p == x => {}
            (Some(p), Some(x)) if p.starts_with('{') && p.ends_with('}') && !x.is_empty() => {}
            _ => return false,
        }
    }
}

/// An address, checked, and the egress policy that applies to it: public HTTPS, unless an
/// administrator listed its origin.
pub fn endpoint(raw: &str, private: &[String]) -> Result<(Url, Policy), &'static str> {
    if raw.len() > 2000 {
        return Err("invalid");
    }
    let url = bragnan_net::validate_url(raw).map_err(|_| "invalid")?;
    if private.contains(&url.origin().ascii_serialization()) {
        return Ok((url, Policy::AllowPrivate));
    }
    if url.scheme() != "https" {
        return Err("https_required");
    }
    Ok((url, Policy::PublicOnly))
}

/// Words of an operation, for the search: `getPageById` and `/v1/pages/{page_id}` both hold "page".
pub(crate) fn words(parts: &[&str]) -> String {
    let mut out = String::new();
    for part in parts {
        let mut before = ' ';
        for c in part.chars() {
            if c.is_alphanumeric() {
                if c.is_uppercase() && before.is_lowercase() {
                    out.push(' ');
                }
                out.extend(c.to_lowercase());
            } else if !out.ends_with(' ') {
                out.push(' ');
            }
            before = c;
        }
        out.push(' ');
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `max` characters, with an ellipsis when something was cut.
pub(crate) fn short(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max {
        return text;
    }
    let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_header_from_the_vault_is_named_never_written() {
        let named = |name: &str, before: &str| {
            let mut c = custom();
            c.auth = Auth::None;
            let header = SecretHeader {
                field: None,
                item: Uuid::nil(),
                before: before.into(),
            };
            c.secret_headers.insert(name.into(), header);
            Setup::Custom(c).target(&[])
        };
        let target = named("X-App-Key", "Token ").unwrap();
        // It goes to the API like any key: elsewhere, it is chosen again.
        assert_eq!(target.key_origins(), ["https://api.example.com"]);
        assert!(
            !Setup::Custom(Custom {
                auth: Auth::None,
                ..custom()
            })
            .target(&[])
            .unwrap()
            .key_stays_with(&target)
        );
        for (name, before) in [
            ("Authorization", ""),
            ("Host", ""),
            ("a b", ""),
            ("X-Key", "a\nb"),
        ] {
            assert!(named(name, before).is_err(), "{name}");
        }
        let mut twice = custom();
        twice.headers.insert("X-App-Key".into(), "1".into());
        let header = SecretHeader {
            field: None,
            item: Uuid::nil(),
            before: String::new(),
        };
        twice.secret_headers.insert("x-app-key".into(), header);
        assert!(Setup::Custom(twice).target(&[]).is_err());
        let kept = serde_json::to_value(Setup::Custom(custom())).unwrap();
        assert!(
            kept.get("secret_headers").is_none(),
            "nothing changes for the others: {kept}"
        );
    }

    fn custom() -> Custom {
        Custom {
            kind: Kind::Rest,
            base_url: "https://api.example.com/v1/".into(),
            auth: Auth::Bearer,
            headers: BTreeMap::new(),
            secret_headers: BTreeMap::new(),
            openapi_url: None,
            docs_url: None,
            test_path: None,
        }
    }

    #[test]
    fn an_address_is_public_and_encrypted_unless_an_administrator_listed_it() {
        assert_eq!(
            Setup::Custom(custom()).target(&[]).unwrap().base_url,
            "https://api.example.com/v1"
        );
        let mut c = custom();
        c.base_url = "http://192.168.1.4:8123".into();
        assert!(Setup::Custom(c.clone()).target(&[]).is_err());
        assert!(
            Setup::Custom(c)
                .target(&["http://192.168.1.4:8123".to_owned()])
                .is_ok()
        );
        for bad in [
            "https://user:pass@api.example.com",
            "https://api.example.com?key=1",
            "ftp://x",
        ] {
            let mut c = custom();
            c.base_url = bad.into();
            assert!(Setup::Custom(c).target(&[]).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_key_never_hides_in_the_fixed_headers() {
        let mut c = custom();
        c.headers.insert("X-Version".into(), "2026-01-01".into());
        assert!(Setup::Custom(c.clone()).target(&[]).is_ok());
        c.headers.insert("Authorization".into(), "Bearer abc".into());
        assert!(Setup::Custom(c).target(&[]).is_err());
        let mut c = custom();
        c.headers
            .insert("X-Api-Key".into(), "sk-live-0123456789abcdef0123456789".into());
        assert!(Setup::Custom(c).target(&[]).is_err());
    }

    #[test]
    fn a_key_goes_nowhere_new_by_itself() {
        let target = |base_url: &str, auth: Auth| {
            Setup::Custom(Custom {
                kind: Kind::Rest,
                base_url: base_url.into(),
                auth,
                headers: BTreeMap::new(),
                secret_headers: BTreeMap::new(),
                openapi_url: None,
                docs_url: None,
                test_path: None,
            })
            .target(&[])
            .unwrap()
        };
        let tokens = |token_url: &str| Auth::Oauth2 {
            token_url: token_url.into(),
            scopes: vec![],
        };
        let now = target("https://api.example.com/v1", Auth::Bearer);
        assert!(now.key_stays_with(&target(
            "https://api.example.com/v2",
            Auth::Basic { username: None }
        )));
        assert!(now.key_stays_with(&target("https://open.example.org", Auth::None)));
        for elsewhere in [
            target("https://api.example.com:8443/v1", Auth::Bearer),
            target("https://api.example.org/v1", Auth::Bearer),
            target(
                "https://api.example.com/v1",
                tokens("https://evil.example.org/token"),
            ),
        ] {
            assert!(!now.key_stays_with(&elsewhere), "{:?}", elsewhere.key_origins());
        }
        let exchanged = target(
            "https://api.example.com",
            tokens("https://login.example.com/token"),
        );
        assert_eq!(
            exchanged.key_origins(),
            ["https://api.example.com", "https://login.example.com"]
        );
        assert!(exchanged.key_stays_with(&now));
    }

    #[test]
    fn a_post_reads_only_where_the_service_says_so() {
        let mut t = Setup::Custom(custom()).target(&[]).unwrap();
        t.read_posts = vec!["/v1/databases/{id}/query".into(), "/v1/search".into()];
        let t = |path: &str| t.post_reads(path, &Value::Null);
        assert!(t("/v1/search"));
        assert!(t("/v1/databases/abc/query"));
        assert!(!t("/v1/databases/abc"));
        assert!(!t("/v1/databases//query"));
        assert!(!t("/v1/databases/a/b/query"));
        assert!(!t("/v1/pages"));
    }

    #[test]
    fn where_everything_goes_to_one_address_the_body_says_whether_it_reads() {
        let mut t = Setup::Custom(custom()).target(&[]).unwrap();
        t.read_posts = vec!["/api.php#cmd::all".into()];
        let asks = |body: Value| json!({ "method": "POST", "path": "/api.php", "body": body });
        assert!(t.post_reads("/api.php", &asks(json!({ "method": "cmd::all" }))));
        for other in [
            json!({ "method": "cmd::execCmd" }),
            json!([{ "method": "cmd::all" }, { "method": "cmd::execCmd" }]),
            json!("{\"method\":\"cmd::all\"}"),
            json!({}),
            Value::Null,
        ] {
            assert!(!t.post_reads("/api.php", &asks(other.clone())), "{other}");
        }
        let all = json!({ "method": "cmd::all" });
        assert!(!t.post_reads("/api.php?type=scenario", &asks(all.clone())));
        assert!(!t.post_reads("/other.php", &asks(all.clone())));
        let beside = json!({ "query": { "type": "scenario" }, "body": all });
        assert!(!t.post_reads("/api.php", &beside));
    }

    #[test]
    fn a_get_that_is_not_known_to_read_counts_as_a_change() {
        let mut t = Setup::Custom(custom()).target(&[]).unwrap();
        assert!(t.get_reads("/devices/1/on"), "as everywhere else");
        t.read_gets = vec![
            "/devices".into(),
            "/devices/{id}".into(),
            "/devices/{id}/events".into(),
        ];
        for path in ["/devices", "/devices/12", "/devices/12/events", "/devices?a=1"] {
            assert!(t.get_reads(path), "{path}");
        }
        for path in [
            "/devices/12/unlock",
            "/devices/12/events/../unlock",
            "/devices/%2e%2e",
            "/devices/12%2Funlock",
            "/devices/12;x",
            "/devices//events",
            "/modes/1",
        ] {
            assert!(!t.get_reads(path), "{path}");
        }
        // No key could be put on it.
        t.read_gets.clear();
        t.auth = Auth::Body {
            pointer: "/key".into(),
        };
        assert!(!t.get_reads("/devices"));
    }

    #[test]
    fn a_key_in_the_body_is_for_ready_made_services() {
        let mut c = custom();
        c.auth = Auth::Body {
            pointer: "/params/apikey".into(),
        };
        assert!(Setup::Custom(c).target(&[]).is_err());
    }

    #[test]
    fn operations_are_found_by_their_words() {
        assert_eq!(
            words(&["getPageById", "/v1/pages/{page_id}"]),
            "get page by id v1 pages page id"
        );
    }
}
