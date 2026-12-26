//! Contacts (ADR-0192): the address books a person already has, at Google, Outlook or a CardDAV server (iCloud,
//! Fastmail, Nextcloud…), or in a file, read so that Bragnan finds an address or a number. Nothing is ever written
//! there. They use the connections and the egress guard of the calendars.
//!
//! - [`vcard`]: vCard text, read (untrusted, bounded).
//! - [`google`], [`microsoft`], [`carddav`]: the services.
//! - [`store`]: accounts and contacts (row-level security: the person's own only).
//! - [`sync`]: one account brought up to date, and when it is tried again.

pub mod carddav;
pub mod google;
pub mod microsoft;
pub mod store;
pub mod sync;
#[cfg(feature = "testing")]
pub mod testing;
pub mod vcard;

use serde::{Deserialize, Serialize};

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "contacts";
/// AAD purpose of an account's sealed password (also listed for key rotation).
pub const PURPOSE: &str = "contacts.secret";
/// Accounts one person can connect, files included.
pub const MAX_ACCOUNTS: i64 = 10;
/// Contacts kept for each account.
pub const MAX_CONTACTS: usize = 10_000;
/// Email addresses, and phone numbers, kept for each contact.
const MAX_WAYS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Google,
    Microsoft,
    Carddav,
    /// A vCard file, read once.
    File,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Google => "google",
            Kind::Microsoft => "microsoft",
            Kind::Carddav => "carddav",
            Kind::File => "file",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "google" => Kind::Google,
            "microsoft" => Kind::Microsoft,
            "carddav" => Kind::Carddav,
            "file" => Kind::File,
            _ => return None,
        })
    }
}

/// An email address or a phone number, and what it is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ContactWay)]
pub struct Way {
    pub value: String,
    /// `home`, `work`, `mobile`, or the person's own word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Birthday {
    pub day: i16,
    pub month: i16,
    /// Often left out.
    pub year: Option<i16>,
}

impl Birthday {
    /// `None` when it is no day. A year before 1880 is the mark some services put for "unknown" (1604).
    pub fn new(day: i16, month: i16, year: Option<i16>) -> Option<Self> {
        let year = year.filter(|y| (1880..=2200).contains(y));
        let (m, d) = (i8::try_from(month).ok()?, i8::try_from(day).ok()?);
        jiff::civil::Date::new(year.unwrap_or(2000), m, d).ok()?;
        Some(Birthday { day, month, year })
    }
}

/// A contact as a service gives it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contact {
    /// Unique in its account.
    pub remote_id: String,
    pub etag: Option<String>,
    pub name: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub nickname: Option<String>,
    pub organization: Option<String>,
    pub job: Option<String>,
    pub emails: Vec<Way>,
    pub phones: Vec<Way>,
    pub birthday: Option<Birthday>,
    pub address: Option<String>,
}

/// A text of a service on one line, cut to `max` characters; `None` when nothing is left.
pub(crate) fn line(s: &str, max: usize) -> Option<String> {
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

impl Contact {
    /// Bounded and cleaned; `None` when nothing says who it is, or how to reach them.
    pub(crate) fn clean(mut self) -> Option<Self> {
        for (field, max) in [
            (&mut self.first_name, 100),
            (&mut self.last_name, 100),
            (&mut self.nickname, 100),
            (&mut self.organization, 200),
            (&mut self.job, 200),
            (&mut self.address, 500),
        ] {
            *field = field.as_deref().and_then(|s| line(s, max));
        }
        self.emails = ways(self.emails, |v| v.contains('@') && !v.contains(' '));
        self.phones = ways(self.phones, |v| v.chars().any(|c| c.is_ascii_digit()));
        let full = [self.first_name.as_deref(), self.last_name.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        self.name = line(&self.name, 200)
            .or_else(|| line(&full, 200))
            .or_else(|| self.nickname.clone())
            .or_else(|| self.organization.clone())
            .or_else(|| self.emails.first().map(|e| e.value.clone()))
            .or_else(|| self.phones.first().map(|p| p.value.clone()))?;
        (!self.remote_id.is_empty() && self.remote_id.len() <= 2000).then_some(self)
    }
}

/// Each value once, the ones that are no address or number left out.
fn ways(all: Vec<Way>, valid: impl Fn(&str) -> bool) -> Vec<Way> {
    let mut out: Vec<Way> = Vec::new();
    for w in all {
        let Some(value) = line(&w.value, 254).filter(|v| valid(v)) else {
            continue;
        };
        if out.iter().any(|o| o.value.eq_ignore_ascii_case(&value)) {
            continue;
        }
        let label = w.label.as_deref().and_then(|l| line(l, 40));
        out.push(Way { value, label });
        if out.len() == MAX_WAYS {
            break;
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_birthday_is_a_day_that_exists() {
        assert_eq!(Birthday::new(29, 2, None).unwrap().year, None);
        assert_eq!(Birthday::new(3, 4, Some(1604)).unwrap().year, None);
        assert_eq!(Birthday::new(3, 4, Some(1985)).unwrap().year, Some(1985));
        assert!(Birthday::new(31, 2, None).is_none());
        assert!(Birthday::new(0, 13, None).is_none());
        assert!(Birthday::new(29, 2, Some(1985)).is_none());
    }

    #[test]
    fn a_contact_is_named_by_what_it_has() {
        let way = |v: &str| Way {
            value: v.into(),
            label: None,
        };
        let c = Contact {
            remote_id: "1".into(),
            emails: vec![
                way("not an address"),
                way("Zoe@example.test"),
                way("zoe@example.test"),
            ],
            phones: vec![way("ext."), way("+33 1 23 45 67 89")],
            ..Contact::default()
        };
        let c = c.clean().unwrap();
        assert_eq!(c.name, "Zoe@example.test");
        assert_eq!((c.emails.len(), c.phones.len()), (1, 1));
        assert!(
            Contact {
                remote_id: "2".into(),
                ..Contact::default()
            }
            .clean()
            .is_none()
        );
        let named = Contact {
            remote_id: "3".into(),
            first_name: Some(" Zoé\n".into()),
            last_name: Some("Moreau".into()),
            ..Contact::default()
        };
        assert_eq!(named.clean().unwrap().name, "Zoé Moreau");
    }
}
