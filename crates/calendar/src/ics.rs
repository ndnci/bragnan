//! ICS links (read only): a published calendar read again from time to time, with
//! `If-None-Match` so an unchanged one costs nothing. The address often carries a private token:
//! it is sealed in the account, never shown, logged or put anywhere else.

use bragnan_net::reqwest::Method;
use jiff::tz::TimeZone;
use url::Url;

use crate::http::{self, Request};
use crate::{Failure, RemoteCalendar, RemoteEvent, Settings, ical};

/// A feed as read now.
pub struct Feed {
    pub calendar: RemoteCalendar,
    pub events: Vec<RemoteEvent>,
    pub etag: Option<String>,
}

/// `webcal://` is HTTPS.
pub fn normalise(url: &str) -> Result<String, Failure> {
    let url = url.trim();
    let url = match url.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_owned(),
    };
    let parsed = Url::parse(&url).map_err(|_| Failure::NotAllowed)?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(Failure::NotAllowed);
    }
    Ok(parsed.into())
}

/// The calendar id of a feed: a hash of its address (the address itself is secret).
pub fn remote_id(url: &str) -> String {
    use sha2::Digest;
    let d = sha2::Sha256::digest(url.as_bytes());
    d.iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// Reads the feed; `Ok(None)` when it did not change since `etag`.
pub async fn fetch(s: &Settings, url: &str, etag: Option<&str>) -> Result<Option<Feed>, Failure> {
    let mut at = normalise(url)?;
    for _ in 0..4 {
        let mut req = Request::new(Method::GET, &at)
            .header("accept", "text/calendar, */*;q=0.5")
            .limit(ical::MAX_BYTES);
        if let Some(e) = etag {
            req = req.header("if-none-match", e);
        }
        let res = http::send(s, req).await?;
        if (300..400).contains(&res.status) && res.status != 304 {
            let next = res.header("location").ok_or(Failure::Protocol)?;
            at = Url::parse(&at)
                .ok()
                .and_then(|b| b.join(&next).ok())
                .map(String::from)
                .ok_or(Failure::Protocol)?;
            continue;
        }
        if res.status == 304 {
            return Ok(None);
        }
        if res.status == 401 || res.status == 403 {
            return Err(Failure::AuthFailed);
        }
        if !res.ok() {
            return Err(Failure::Unreachable);
        }
        let text = res.text();
        let cals = ical::parse(&text).map_err(|e| match e {
            ical::ParseError::TooLarge => Failure::TooLarge,
            ical::ParseError::Malformed => Failure::NotCalendar,
        })?;
        let first = cals
            .iter()
            .find(|c| c.name == "VCALENDAR")
            .ok_or(Failure::NotCalendar)?;
        let zone = first
            .prop("X-WR-TIMEZONE")
            .and_then(|p| ical::zone(&p.value))
            .map(|(_, z)| z)
            .unwrap_or(TimeZone::UTC);
        let mut events = Vec::new();
        for cal in cals.iter().filter(|c| c.name == "VCALENDAR") {
            // Every event of a feed is filed under its UID: a series and its overrides share it.
            for c in cal.children.iter().filter(|c| c.name == "VEVENT") {
                let uid = c
                    .prop("UID")
                    .map(|p| p.value.trim().to_owned())
                    .filter(|u| !u.is_empty())
                    .unwrap_or_else(|| format!("event-{}", events.len()));
                let one = ical::Component {
                    name: cal.name.clone(),
                    props: Vec::new(),
                    children: vec![c.clone()],
                };
                events.extend(ical::events(&one, &uid, None, &zone).into_iter().map(|mut e| {
                    e.resource = None;
                    e
                }));
                if events.len() > ical::MAX_EVENTS {
                    return Err(Failure::TooLarge);
                }
            }
        }
        let name = first
            .prop("X-WR-CALNAME")
            .map(|p| ical::unescape(&p.value))
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "ICS".into());
        return Ok(Some(Feed {
            calendar: RemoteCalendar {
                remote_id: remote_id(url),
                name,
                color: first.prop("X-APPLE-CALENDAR-COLOR").map(|p| p.value.clone()),
                writable: false,
                time_zone: first
                    .prop("X-WR-TIMEZONE")
                    .and_then(|p| ical::zone(&p.value))
                    .map(|(n, _)| n),
                primary: true,
            },
            events,
            etag: res.header("etag"),
        }));
    }
    Err(Failure::Protocol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webcal_is_https_and_ids_hide_the_address() {
        assert_eq!(
            normalise("webcal://example.org/cal.ics?token=x").ok().as_deref(),
            Some("https://example.org/cal.ics?token=x")
        );
        assert!(normalise("file:///etc/passwd").is_err());
        let id = remote_id("https://example.org/cal.ics?token=secret");
        assert!(!id.contains("secret"));
        assert_eq!(id.len(), 24);
    }
}
