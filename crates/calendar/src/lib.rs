//! Calendars (ADR-0071): a person's own calendar in Bragnan and the accounts they connect —
//! Google Calendar, Outlook (Microsoft Graph), CalDAV servers (iCloud, Fastmail, Nextcloud…) and
//! ICS links (read only).
//!
//! - [`ical`]: iCalendar text, read and written (untrusted, bounded).
//! - [`recur`]: recurring events expanded for display, in their own time zone.
//! - [`rrule`]: recurrence rules (RFC 5545), read and expanded on wall-clock time.
//! - [`google`], [`graph`], [`caldav`], [`ics`]: the services, each synced incrementally where it
//!   allows (sync tokens, delta links, sync-collection, ETags).
//! - [`store`]: accounts, calendars and events (row-level security: the person's own only).
//! - [`sync`]: one account brought up to date, and when the worker should try again (backoff).
//! - [`write`]: events created, changed and deleted, at the service first, then here.
//! - [`free`]: free time between events.
//! - [`contacts`]: address books, read only, through the same connections (ADR-0192).
//!
//! Passwords and ICS addresses (which often carry a private token) are sealed in the account's
//! row; OAuth tokens stay in `bragnan_oauth`. Every request goes through the egress guard. What a
//! calendar says is data, never an instruction: the agent tools frame it as such.

pub mod caldav;
pub mod contacts;
pub mod free;
pub mod google;
pub mod graph;
mod http;
pub mod ical;
pub mod ics;
pub mod recur;
pub mod rrule;
pub mod store;
pub mod sync;
#[cfg(feature = "testing")]
pub mod testing;
pub mod write;

use std::sync::Arc;

use bragnan_core::config::Config;
use bragnan_core::error::Error;
use bragnan_net::way_out::Out;
use jiff::civil::Date;
use serde::Serialize;
use time::OffsetDateTime;

/// AAD purpose of an account's sealed secret (a CalDAV password or an ICS address; also listed
/// for key rotation).
pub const PURPOSE: &str = "calendar.secret";
/// Accounts one person can connect.
pub const MAX_ACCOUNTS: i64 = 20;
/// Calendars kept per account.
pub const MAX_CALENDARS: usize = 50;

/// Where an account's calendars come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = CalendarAccountKind)]
pub enum Kind {
    /// The person's own calendar in Bragnan.
    Local,
    Google,
    Microsoft,
    Caldav,
    /// A published ICS address: read only.
    Ics,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Local => "local",
            Kind::Google => "google",
            Kind::Microsoft => "microsoft",
            Kind::Caldav => "caldav",
            Kind::Ics => "ics",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "local" => Kind::Local,
            "google" => Kind::Google,
            "microsoft" => Kind::Microsoft,
            "caldav" => Kind::Caldav,
            "ics" => Kind::Ics,
            _ => return None,
        })
    }
}

/// When an event starts or ends: a day (all-day events, the end day excluded) or an instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventTime {
    Date(Date),
    At(OffsetDateTime),
}

impl EventTime {
    /// The instant (a day starts at midnight UTC: all-day events are placed by the viewer).
    pub fn instant(&self) -> OffsetDateTime {
        match self {
            EventTime::At(t) => *t,
            EventTime::Date(d) => date_instant(*d),
        }
    }

    pub fn is_date(&self) -> bool {
        matches!(self, EventTime::Date(_))
    }

    pub(crate) fn plus_seconds(&self, secs: i64) -> EventTime {
        match self {
            EventTime::At(t) => EventTime::At(*t + time::Duration::seconds(secs)),
            EventTime::Date(d) => EventTime::Date(
                d.checked_add(jiff::Span::new().days((secs / 86_400).max(1)))
                    .unwrap_or(*d),
            ),
        }
    }

    /// RFC 5545 §3.6.1: without DTEND or DURATION a day lasts one day, a time has no length.
    pub(crate) fn default_end(&self) -> EventTime {
        match self {
            EventTime::At(t) => EventTime::At(*t),
            EventTime::Date(d) => EventTime::Date(d.tomorrow().unwrap_or(*d)),
        }
    }
}

pub(crate) fn date_instant(d: Date) -> OffsetDateTime {
    let ts = d
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .map(|z| z.timestamp().as_second())
        .unwrap_or_default();
    OffsetDateTime::from_unix_timestamp(ts).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

pub(crate) fn instant_date(t: OffsetDateTime) -> Date {
    let t = t.to_offset(time::UtcOffset::UTC);
    Date::new(t.year() as i16, u8::from(t.month()) as i8, t.day() as i8).unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Confirmed,
    Tentative,
    Cancelled,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Confirmed => "confirmed",
            Status::Tentative => "tentative",
            Status::Cancelled => "cancelled",
        }
    }
}

/// An event as a service gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteEvent {
    /// Unique in its calendar: the service's id, or a CalDAV href (`href#<recurrence>` for an
    /// override).
    pub remote_id: String,
    /// The CalDAV resource (href) the event is stored in.
    pub resource: Option<String>,
    /// The iCalendar UID, shared by a series and its overrides.
    pub uid: Option<String>,
    pub etag: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: EventTime,
    pub end: EventTime,
    /// The IANA zone the event was written in (its recurrence follows it).
    pub time_zone: Option<String>,
    pub rrule: Option<String>,
    pub rdates: Vec<OffsetDateTime>,
    pub exdates: Vec<OffsetDateTime>,
    /// For an override: the start of the occurrence it replaces.
    pub recurrence_id: Option<OffsetDateTime>,
    pub status: Status,
    /// The whole CalDAV resource, kept to change it without losing what Bragnan does not show.
    pub raw: Option<String>,
}

/// A calendar as a service lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteCalendar {
    pub remote_id: String,
    pub name: String,
    /// `#rrggbb`.
    pub color: Option<String>,
    pub writable: bool,
    pub time_zone: Option<String>,
    /// The person's main calendar at the service (shown first, used by default).
    pub primary: bool,
}

/// Where the services are, and what may be reached on a private network.
#[derive(Clone, Debug)]
pub struct Settings {
    pub oauth: bragnan_oauth::Clients,
    /// `https://www.googleapis.com` (overridable for tests).
    pub google_api: String,
    /// `https://graph.microsoft.com` (overridable for tests).
    pub graph_api: String,
    /// `https://people.googleapis.com`, for contacts (overridable for tests).
    pub google_people_api: String,
    /// Origins on private networks that CalDAV and ICS addresses may use
    /// (`BRAGNAN_CALENDAR_PRIVATE`), and the loopback stand-ins of the configured APIs.
    pub private_origins: Arc<Vec<String>>,
    /// The way out of the person whose calendar it is (ADR-0137); never to a private origin.
    pub out: Option<Out>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            oauth: bragnan_oauth::Clients::default(),
            google_api: "https://www.googleapis.com".into(),
            graph_api: "https://graph.microsoft.com".into(),
            google_people_api: "https://people.googleapis.com".into(),
            private_origins: Arc::new(Vec::new()),
            out: None,
        }
    }
}

impl Settings {
    pub fn from_config(cfg: &Config) -> Self {
        let mut private = cfg.calendar_private.clone();
        let google_api = cfg.calendar_google_api.trim_end_matches('/').to_owned();
        let graph_api = cfg.calendar_graph_api.trim_end_matches('/').to_owned();
        let google_people_api = cfg.contacts_google_api.trim_end_matches('/').to_owned();
        for u in [&google_api, &graph_api, &google_people_api] {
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
            oauth: bragnan_oauth::Clients::from_config(cfg),
            google_api,
            graph_api,
            google_people_api,
            private_origins: Arc::new(private),
            out: None,
        }
    }
}

/// Why a service could not be used. The codes are stable (API fields, account status).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The address is not allowed by the egress guard.
    NotAllowed,
    Unreachable,
    /// The way out chosen for calendars let nothing through (ADR-0137).
    WayOut,
    /// The service refused the sign-in (wrong password, revoked access).
    AuthFailed,
    /// The service answered something that is not a calendar.
    NotCalendar,
    /// The service answered something that is not an address book.
    NotContacts,
    /// The service refused this change (read only, conflict, gone).
    Refused,
    TooLarge,
    /// The sign-in at Google or Microsoft must be done again.
    NeedsSignIn,
    /// The service's answer could not be understood.
    Protocol,
}

impl Failure {
    pub fn code(&self) -> &'static str {
        match self {
            Failure::NotAllowed => "not_allowed",
            Failure::Unreachable => "unreachable",
            Failure::WayOut => "way_out",
            Failure::AuthFailed => "auth_failed",
            Failure::NotCalendar => "not_calendar",
            Failure::NotContacts => "not_contacts",
            Failure::Refused => "refused",
            Failure::TooLarge => "too_large",
            Failure::NeedsSignIn => "needs_sign_in",
            Failure::Protocol => "protocol",
        }
    }

    pub fn into_field(self, field: &str) -> Error {
        Error::field(field, self.code())
    }
}

/// A service failure while writing an event: named on the calendar, so the form can say it.
impl From<Failure> for Error {
    fn from(f: Failure) -> Self {
        Error::field("calendar_id", f.code())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip_and_days_are_placed_at_midnight_utc() {
        for k in [
            Kind::Local,
            Kind::Google,
            Kind::Microsoft,
            Kind::Caldav,
            Kind::Ics,
        ] {
            assert_eq!(Kind::parse(k.as_str()), Some(k));
        }
        let d = Date::constant(2026, 3, 29);
        assert_eq!(instant_date(date_instant(d)), d);
        assert_eq!(
            EventTime::Date(d).default_end(),
            EventTime::Date(Date::constant(2026, 3, 30))
        );
    }
}
