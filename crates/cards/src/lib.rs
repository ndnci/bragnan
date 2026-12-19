//! Virtual cards (ADR-0079): a card made for one purchase by the issuer the person chose, then
//! frozen or closed.
//!
//! Every issuer is a connector behind [`Issuer`]: one module that speaks its official API, one
//! entry of [`catalog`] that says what it can do and which credentials it needs, and its part of
//! the stand-in ([`testing`]) that its tests run against. Adding an issuer is those three things.
//!
//! Requests go through the egress guard to the issuer's own address only, without redirects;
//! answers are size-limited. Credentials and card numbers never leave this crate except as the
//! credentials of one request, or as [`Details`] handed to the one caller that fills a checkout:
//! they are not logged, not put in errors, prompts or events. Errors carry the issuer's short
//! refusal at most, never a request.

pub mod airwallex;
pub mod bunq;
pub mod catalog;
mod http;
pub mod lithic;
pub mod privacy;
pub mod qonto;
pub mod revolut;
pub mod stripe;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use zeroize::Zeroizing;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The issuers Bragnan speaks to.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[schema(as = CardIssuerKind)]
pub enum Kind {
    Bunq,
    Privacy,
    RevolutBusiness,
    Qonto,
    StripeIssuing,
    Airwallex,
    Lithic,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Bunq,
        Kind::Privacy,
        Kind::RevolutBusiness,
        Kind::Qonto,
        Kind::StripeIssuing,
        Kind::Airwallex,
        Kind::Lithic,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Bunq => "bunq",
            Kind::Privacy => "privacy",
            Kind::RevolutBusiness => "revolut_business",
            Kind::Qonto => "qonto",
            Kind::StripeIssuing => "stripe_issuing",
            Kind::Airwallex => "airwallex",
            Kind::Lithic => "lithic",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// The issuer's real service, or its sandbox where nothing is paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = CardIssuerEnvironment)]
pub enum Environment {
    Live,
    Sandbox,
}

impl Environment {
    pub fn as_str(self) -> &'static str {
        match self {
            Environment::Live => "live",
            Environment::Sandbox => "sandbox",
        }
    }

    pub fn parse(s: &str) -> Option<Environment> {
        match s {
            "live" => Some(Environment::Live),
            "sandbox" => Some(Environment::Sandbox),
            _ => None,
        }
    }
}

/// The card wanted for one purchase.
#[derive(Debug, Clone)]
pub struct Spec {
    /// Shown in the issuer's app next to the card (the merchant and the run): no secret.
    pub label: String,
    /// The most the card may ever spend, in hundredths of `currency`.
    pub amount: i64,
    /// ISO 4217, upper case.
    pub currency: String,
    /// The merchant's site, for the issuers that lock a card to the first merchant on their own.
    pub merchant: String,
    /// When the card should stop working at the latest.
    pub until: OffsetDateTime,
    /// A key the issuer deduplicates the creation with, where it supports one.
    pub idempotency_key: String,
}

/// A card's state at its issuer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Made but not usable yet.
    Pending,
    Active,
    Frozen,
    /// Closed for good (also: expired, cancelled).
    Closed,
}

/// What Bragnan keeps of a card: never its number or code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// The issuer's id of the card.
    pub id: String,
    pub last4: String,
    pub exp_month: Option<u8>,
    pub exp_year: Option<u16>,
    pub state: State,
}

/// What creating a card gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Created {
    Card(Card),
    /// The issuer asks the person to approve the creation in its own app first (strong customer
    /// authentication): call [`Issuer::resume`] with this token once they have.
    Approval {
        token: String,
    },
}

/// The values a checkout asks for. Wiped when dropped.
pub struct Details {
    pub number: Zeroizing<String>,
    pub cvc: Zeroizing<String>,
    pub exp_month: u8,
    pub exp_year: u16,
    /// The name on the card, when the issuer gives it.
    pub holder: Option<String>,
}

impl std::fmt::Debug for Details {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Details(..)")
    }
}

/// What the credentials were checked against: shown on the connection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Account {
    /// The account's or company's name at the issuer, when it says.
    pub name: Option<String>,
    /// The currencies cards may be made in, when the issuer says.
    pub currencies: Vec<String>,
}

/// Why an issuer could not be used. The codes are stable (API fields, statuses on screen).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// The issuer refuses the credentials: they are wrong, revoked or expired.
    #[error("unauthorized")]
    Unauthorized,
    /// The credentials work but lack a permission or a plan this needs.
    #[error("forbidden")]
    Forbidden,
    /// The issuer refuses the request as it is (its validation), in its own short words.
    #[error("rejected")]
    Rejected(String),
    /// The issuer has no such card.
    #[error("not_found")]
    NotFound,
    /// Too many requests: try again later.
    #[error("rate_limited")]
    RateLimited,
    /// The person refused, or let expire, the issuer's approval.
    #[error("denied")]
    Denied,
    /// The issuer cannot do this at all (see its capabilities).
    #[error("unsupported")]
    Unsupported,
    /// A credential the connection needs is missing or malformed.
    #[error("invalid_credentials")]
    InvalidCredentials(&'static str),
    /// The egress guard refused the address.
    #[error("not_allowed")]
    NotAllowed,
    #[error("unreachable")]
    Unreachable,
    /// The issuer answered something this connector does not understand.
    #[error("invalid_response")]
    InvalidResponse,
}

impl Failure {
    /// The stable code.
    pub fn code(&self) -> &'static str {
        match self {
            Failure::Unauthorized => "unauthorized",
            Failure::Forbidden => "forbidden",
            Failure::Rejected(_) => "rejected",
            Failure::NotFound => "not_found",
            Failure::RateLimited => "rate_limited",
            Failure::Denied => "denied",
            Failure::Unsupported => "unsupported",
            Failure::InvalidCredentials(_) => "invalid_credentials",
            Failure::NotAllowed => "not_allowed",
            Failure::Unreachable => "unreachable",
            Failure::InvalidResponse => "invalid_response",
        }
    }
}

/// A connection's credentials, as the person typed them (`fields` of its catalog entry), and the
/// state its connector keeps between calls (keys it made, tokens it got). Both are sealed by the
/// vault; values are wiped when dropped.
#[derive(Default, Clone)]
pub struct Secrets {
    pub credentials: Values,
    pub state: Values,
}

/// Named values wiped when dropped.
#[derive(Default, Clone)]
pub struct Values(pub BTreeMap<String, String>);

impl std::ops::Deref for Values {
    type Target = BTreeMap<String, String>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Values {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for Values {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        for v in self.0.values_mut() {
            v.zeroize();
        }
    }
}

impl FromIterator<(String, String)> for Values {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(iter: I) -> Self {
        Values(iter.into_iter().collect())
    }
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secrets(..)")
    }
}

impl Secrets {
    pub fn credential(&self, key: &'static str) -> Result<&str, Failure> {
        self.credentials
            .get(key)
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .ok_or(Failure::InvalidCredentials(key))
    }

    pub fn state(&self, key: &str) -> Option<&str> {
        self.state.get(key).map(String::as_str).filter(|v| !v.is_empty())
    }

    pub fn set_state(&mut self, key: &str, value: impl Into<String>) {
        self.state.insert(key.to_owned(), value.into());
    }

    /// The sealed form: one JSON object.
    pub fn to_json(&self) -> Zeroizing<String> {
        Zeroizing::new(
            serde_json::json!({ "credentials": &self.credentials.0, "state": &self.state.0 }).to_string(),
        )
    }

    pub fn from_json(s: &str) -> Option<Secrets> {
        let v: Value = serde_json::from_str(s).ok()?;
        let map = |m: Option<&Map<String, Value>>| -> BTreeMap<String, String> {
            m.into_iter()
                .flatten()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                .collect()
        };
        let secrets = Secrets {
            credentials: Values(map(v["credentials"].as_object())),
            state: Values(map(v["state"].as_object())),
        };
        let mut v = v;
        http::wipe(&mut v);
        Some(secrets)
    }
}

/// Where the issuers are. The catalog's addresses unless a test points one at a stand-in.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// An issuer's API at another address (a stand-in): the same for both environments.
    pub overrides: BTreeMap<Kind, String>,
    /// Origins on a private network that may be reached: only a stand-in's, in tests.
    pub private_origins: Arc<Vec<String>>,
    /// This instance's public address, for the issuers that send the person back (OAuth).
    pub public_url: String,
}

impl Settings {
    /// Every issuer at one stand-in (`{base}/{kind}`), which may be on this computer.
    pub fn stand_in(base: &str, public_url: &str) -> Settings {
        let base = base.trim_end_matches('/');
        let mut origins = Vec::new();
        if let Ok(u) = url::Url::parse(base) {
            origins.push(u.origin().ascii_serialization());
        }
        Settings {
            overrides: Kind::ALL
                .into_iter()
                .map(|k| (k, format!("{base}/{}", k.as_str())))
                .collect(),
            private_origins: Arc::new(origins),
            public_url: public_url.trim_end_matches('/').to_owned(),
        }
    }

    /// The base address of an issuer's API (no final slash).
    pub fn api(&self, kind: Kind, env: Environment) -> String {
        if let Some(o) = self.overrides.get(&kind) {
            return o.clone();
        }
        let entry = catalog::entry(kind);
        match env {
            Environment::Live => entry.api_live.to_owned(),
            Environment::Sandbox => entry.api_sandbox.unwrap_or(entry.api_live).to_owned(),
        }
    }

    /// The base address of an issuer's sign-in pages (OAuth), when it has some.
    pub fn web(&self, kind: Kind, env: Environment) -> Option<String> {
        if let Some(o) = self.overrides.get(&kind) {
            return Some(format!("{o}/web"));
        }
        let entry = catalog::entry(kind);
        match env {
            Environment::Live => entry.web_live.map(str::to_owned),
            Environment::Sandbox => entry.web_sandbox.or(entry.web_live).map(str::to_owned),
        }
    }

    /// Where an issuer sends the person back after they allowed Bragnan (OAuth).
    pub fn callback_url(&self) -> String {
        format!("{}{CALLBACK_PATH}", self.public_url)
    }
}

/// Where an issuer's sign-in sends the browser back, under the public address.
pub const CALLBACK_PATH: &str = "/api/v1/card-issuers/callback";

/// One issuer, for one connection. Calls may renew the connection's tokens: after any call,
/// [`Issuer::secrets`] is what to seal again when [`Issuer::changed`] says so.
pub trait Issuer: Send + Sync {
    fn kind(&self) -> Kind;

    /// Where to send the person to allow Bragnan, for the issuers that sign in with OAuth
    /// (`state` comes back with the code).
    fn sign_in_url(&self, state: &str) -> Result<String, Failure> {
        let _ = state;
        Err(Failure::Unsupported)
    }

    /// Exchanges the code the issuer sent the person back with for the connection's tokens.
    fn signed_in<'a>(&'a mut self, code: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        let _ = code;
        Box::pin(async { Err(Failure::Unsupported) })
    }

    /// Checks the credentials, and finishes setting the connection up where the issuer needs it
    /// (bunq registers this server as a device).
    fn check(&mut self) -> BoxFuture<'_, Result<Account, Failure>>;

    /// Makes a card that can spend at most `spec.amount`, as tightly as the issuer allows.
    fn create<'a>(&'a mut self, spec: &'a Spec) -> BoxFuture<'a, Result<Created, Failure>>;

    /// Carries on a creation the person had to approve: the card, or still
    /// [`Created::Approval`] while they have not answered.
    fn resume<'a>(&'a mut self, spec: &'a Spec, token: &'a str) -> BoxFuture<'a, Result<Created, Failure>> {
        let _ = (spec, token);
        Box::pin(async { Err(Failure::Unsupported) })
    }

    /// The card's number, code and expiry, read now. [`Failure::Unsupported`] for the issuers
    /// that never give them to a server.
    fn details<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Details, Failure>>;

    fn get<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Card, Failure>>;

    /// Stops the card for now.
    fn freeze<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>>;

    /// Closes the card for good.
    fn close<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>>;

    /// The connection's credentials and state, as they are now.
    fn secrets(&self) -> &Secrets;

    /// Whether a call changed the state (a new token, a new session).
    fn changed(&self) -> bool;
}

/// The connector of an issuer.
pub fn issuer(settings: &Settings, kind: Kind, env: Environment, secrets: Secrets) -> Box<dyn Issuer> {
    let api = settings.api(kind, env);
    let ctx = http::Ctx::new(settings, api);
    match kind {
        Kind::Bunq => Box::new(bunq::Bunq::new(ctx, env, secrets)),
        Kind::Privacy => Box::new(privacy::Privacy::new(ctx, secrets)),
        Kind::RevolutBusiness => Box::new(revolut::Revolut::new(ctx, settings, env, secrets)),
        Kind::Qonto => Box::new(qonto::Qonto::new(ctx, settings, env, secrets)),
        Kind::StripeIssuing => Box::new(stripe::Stripe::new(ctx, secrets)),
        Kind::Airwallex => Box::new(airwallex::Airwallex::new(ctx, secrets)),
        Kind::Lithic => Box::new(lithic::Lithic::new(ctx, secrets)),
    }
}

/// Hundredths as the issuer's decimal string: `1234` → `"12.34"`.
pub(crate) fn decimal(amount: i64) -> String {
    format!("{}.{:02}", amount / 100, amount % 100)
}

/// Hundredths rounded up to whole units, for issuers that only take whole units.
pub(crate) fn whole_units_up(amount: i64) -> i64 {
    (amount + 99) / 100
}

/// The last four digits of a card number or a masked one (`511768******7662`).
pub(crate) fn last4(s: &str) -> String {
    let digits: Vec<char> = s.chars().filter(char::is_ascii_digit).collect();
    digits[digits.len().saturating_sub(4)..].iter().collect()
}
