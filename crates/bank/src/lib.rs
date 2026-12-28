//! Bank accounts (ADR-0216): what people's banks say of their accounts, so that Bragnan answers questions about them. It
//! only reads: nothing here can move money, and no sign-in of a bank is ever asked for or kept.
//!
//! - [`simplefin`]: SimpleFIN Bridge, for the banks of North America; the person pastes a token made there.
//! - [`enable`]: Enable Banking, for those of the European Economic Area; the person brings their own key.
//! - [`files`]: a statement saved from the bank's site (CSV, OFX, CAMT.053), for every other bank.
//! - [`store`]: sources, accounts and lines (row-level security: the person's own only).
//! - [`sync`]: one source brought up to date, and when it is tried again.

pub mod amount;
pub mod enable;
pub mod files;
mod http;
pub mod simplefin;
pub mod store;
pub mod sync;
#[cfg(feature = "testing")]
pub mod testing;

use std::collections::HashMap;
use std::sync::Arc;

use bragnan_core::config::Config;
use bragnan_core::error::Error;
use sha2::{Digest, Sha256};
use time::Date;

pub use amount::Amount;

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "bank_accounts";
/// AAD purposes of what is sealed (also listed for key rotation): the address of a SimpleFIN source, the key of Enable Banking.
pub const ACCESS_PURPOSE: &str = "bank.access";
pub const KEY_PURPOSE: &str = "bank.key";
/// Banks one person can connect, files included.
pub const MAX_SOURCES: i64 = 15;
/// Accounts read in one source.
pub const MAX_ACCOUNTS: usize = 50;
/// Lines read for one account in one go.
pub const MAX_LINES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Simplefin,
    Enable,
    /// A statement, read once.
    File,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Simplefin => "simplefin",
            Kind::Enable => "enable",
            Kind::File => "file",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "simplefin" => Kind::Simplefin,
            "enable" => Kind::Enable,
            "file" => Kind::File,
            _ => return None,
        })
    }
}

/// Where the services are, and who may be on a private network.
#[derive(Debug, Clone)]
pub struct Settings {
    /// `https://api.enablebanking.com` (overridable for tests).
    pub enable_api: String,
    /// Hosts that a SimpleFIN token may name: a token is an address that somebody pastes.
    pub simplefin_hosts: Arc<Vec<String>>,
    /// Loopback stand-ins of the configured APIs.
    pub private_origins: Arc<Vec<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enable_api: "https://api.enablebanking.com".into(),
            simplefin_hosts: Arc::new(vec![
                "bridge.simplefin.org".into(),
                "beta-bridge.simplefin.org".into(),
            ]),
            private_origins: Arc::new(Vec::new()),
        }
    }
}

impl Settings {
    pub fn from_config(cfg: &Config) -> Self {
        let enable_api = cfg.bank_enable_api.trim_end_matches('/').to_owned();
        let private = url::Url::parse(&enable_api)
            .ok()
            .filter(|u| u.scheme() == "http")
            .map(|u| u.origin().ascii_serialization());
        Settings {
            enable_api,
            private_origins: Arc::new(private.into_iter().collect()),
            ..Settings::default()
        }
    }
}

/// Why a bank could not be read. The code is on the source, and the screens say it in words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The address is not allowed by the egress guard, or is not one of the service.
    NotAllowed,
    Unreachable,
    /// The service refused the key or the token.
    AuthFailed,
    /// A SimpleFIN token that was already used, or that is none.
    TokenUsed,
    /// The key of Enable Banking is not active yet: no account was linked to it on their site.
    NotActive,
    /// Its application does not know the address of this instance.
    RedirectMissing,
    /// The permission given at the bank is over: the person gives it again.
    NeedsSignIn,
    /// The person must do something on the site of their bank.
    ActionNeeded,
    /// The subscription at SimpleFIN is not paid.
    Unpaid,
    /// Too many looks for today.
    Busy,
    /// The bank gave no account.
    NoAccounts,
    /// The person said no at their bank.
    Refused,
    TooLarge,
    Protocol,
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Failure::NotAllowed => "not_allowed",
            Failure::Unreachable => "unreachable",
            Failure::AuthFailed => "auth_failed",
            Failure::TokenUsed => "token_used",
            Failure::NotActive => "not_active",
            Failure::RedirectMissing => "redirect_missing",
            Failure::NeedsSignIn => "needs_sign_in",
            Failure::ActionNeeded => "action_needed",
            Failure::Unpaid => "unpaid",
            Failure::Busy => "busy",
            Failure::NoAccounts => "no_accounts",
            Failure::Refused => "refused",
            Failure::TooLarge => "too_large",
            Failure::Protocol => "protocol",
        }
    }

    pub fn into_field(self, field: &str) -> Error {
        Error::field(field, self.code())
    }
}

/// An account as a service or a file gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenAccount {
    /// Unique in its source, and the same after the person signs in again.
    pub remote_id: String,
    /// What the service calls it for as long as the permission lasts.
    pub handle: Option<String>,
    /// The bank, when a source has several.
    pub bank: Option<String>,
    pub name: String,
    /// The last characters of its number: never the number.
    pub ending: Option<String>,
    pub currency: String,
    pub balance: Option<Amount>,
    pub balance_on: Option<Date>,
    pub lines: Vec<Line>,
}

/// A line of a statement. Less than zero: money that went out.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Unique in its account.
    pub remote_id: String,
    pub day: Date,
    pub amount: Amount,
    /// Not counted yet by the bank: it may change or go away.
    pub pending: bool,
    pub who: Option<String>,
    pub what: Option<String>,
}

/// What a source has now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    pub accounts: Vec<SeenAccount>,
    /// One of its banks wants the person to sign in there again; the others were read.
    pub one_needs_sign_in: bool,
}

/// A text of a service on one line, cut to `max` characters; `None` when nothing is left.
pub(crate) fn text(s: &str, max: usize) -> Option<String> {
    let s: String = s
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect();
    (!s.is_empty()).then_some(s)
}

/// The last four characters of a number or of an IBAN.
pub(crate) fn ending(number: &str) -> Option<String> {
    let all: Vec<char> = number.chars().filter(char::is_ascii_alphanumeric).collect();
    (all.len() > 4).then(|| all[all.len() - 4..].iter().collect())
}

/// A day written `2026-05-04`, as banks, files and people's requests give it; what follows it is left out.
pub fn day(s: &str) -> Option<Date> {
    Date::parse(
        s.trim().get(..10)?,
        &time::format_description::well_known::Iso8601::DATE,
    )
    .ok()
}

/// A currency as three capitals; a service may give an address in its place.
pub(crate) fn currency(s: &str) -> Option<String> {
    bragnan_core::reference::currency(s.trim())
}

/// Gives a name to the lines that have none (`remote_id` empty), made from what they say. Two that say the same on the same day
/// are the first and the second of that day, so whole days must be read.
pub(crate) fn name_lines(lines: &mut [Line]) {
    let mut seen: HashMap<String, u32> = HashMap::new();
    for l in lines.iter_mut().filter(|l| l.remote_id.is_empty()) {
        let said = format!(
            "{}|{}|{}|{}",
            l.day,
            l.amount,
            l.who.as_deref().unwrap_or_default(),
            l.what.as_deref().unwrap_or_default()
        );
        let nth = seen.entry(said.clone()).or_default();
        *nth += 1;
        let hash = Sha256::digest(format!("{said}|{nth}"));
        l.remote_id = hash.iter().take(16).fold(String::from("~"), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn line(day: u8, amount: &str, what: &str) -> Line {
        Line {
            remote_id: String::new(),
            day: Date::from_calendar_date(2026, time::Month::May, day).unwrap(),
            amount: Amount::parse(amount).unwrap(),
            pending: false,
            who: None,
            what: Some(what.into()),
        }
    }

    #[test]
    fn a_line_without_a_name_gets_the_same_one_each_time() {
        // The same coffee twice in a day is two lines, and the file read again adds none.
        let mut first = vec![
            line(4, "-2.5", "Coffee"),
            line(4, "-2.5", "Coffee"),
            line(5, "-2.5", "Coffee"),
        ];
        name_lines(&mut first);
        let names: std::collections::HashSet<_> = first.iter().map(|l| l.remote_id.clone()).collect();
        assert_eq!(names.len(), 3);
        // A later statement that begins at the same day.
        let mut later = vec![
            line(3, "-9", "Book"),
            line(4, "-2.5", "Coffee"),
            line(4, "-2.5", "Coffee"),
        ];
        name_lines(&mut later);
        assert_eq!(later[1].remote_id, first[0].remote_id);
        assert_eq!(later[2].remote_id, first[1].remote_id);
    }

    #[test]
    fn only_the_end_of_a_number_is_kept() {
        assert_eq!(ending("FI04 1234 5600 0007 85").as_deref(), Some("0785"));
        assert_eq!(ending("12"), None);
        assert_eq!(
            day("2026-05-04T10:00:00Z").map(|d| d.to_string()).as_deref(),
            Some("2026-05-04")
        );
        assert_eq!(day("04/05/2026"), None);
        assert_eq!(currency("eur").as_deref(), Some("EUR"));
        assert_eq!(currency("https://example.test/points"), None);
    }
}
