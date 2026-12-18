//! Google Calendar API v3: the calendar list, events synced with sync tokens (a full read, then
//! only what changed; `410 Gone` starts over), and events written. Recurring events stay series
//! (`singleEvents` off): their rules are expanded here like CalDAV ones, and an instance Google
//! changed or cancelled is an override of its series (same iCalUID, `originalStartTime`).
//!
//! <https://developers.google.com/workspace/calendar/api/guides/sync>,
//! <https://developers.google.com/workspace/calendar/api/v3/reference/events/list>.

use bragnan_net::reqwest::Method;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::http::{self, Request};
use crate::ical::{self, Fields};
use crate::{EventTime, Failure, RemoteCalendar, RemoteEvent, Settings, Status};

/// Events read from one calendar at most.
const MAX_EVENTS: usize = 20_000;
const PAGE: &str = "2500";

/// Scopes asked for calendars: the calendar list (read) and events (read and write). Neither
/// lets Bragnan share or delete calendars.
pub const SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
    "https://www.googleapis.com/auth/calendar.events",
];

fn base(s: &Settings) -> String {
    format!("{}/calendar/v3", s.google_api)
}

fn enc(id: &str) -> String {
    url::form_urlencoded::byte_serialize(id.as_bytes()).collect()
}

fn status_failure(status: u16) -> Failure {
    match status {
        401 => Failure::NeedsSignIn,
        403 | 404 | 409 | 412 => Failure::Refused,
        413 => Failure::TooLarge,
        _ => Failure::Unreachable,
    }
}

async fn get(s: &Settings, token: &str, url: &str) -> Result<Value, Failure> {
    let res = http::send(
        s,
        Request::new(Method::GET, url).header("authorization", format!("Bearer {token}")),
    )
    .await?;
    if !res.ok() {
        return Err(if res.status == 410 {
            Failure::Protocol
        } else {
            status_failure(res.status)
        });
    }
    res.json()
}

/// The person's calendars (hidden ones included: they choose in Bragnan what is shown).
pub async fn calendars(s: &Settings, token: &str) -> Result<Vec<RemoteCalendar>, Failure> {
    let mut out = Vec::new();
    let mut page: Option<String> = None;
    for _ in 0..20 {
        let mut url = format!("{}/users/me/calendarList?maxResults=250&showHidden=true", base(s));
        if let Some(p) = &page {
            url.push_str(&format!("&pageToken={}", enc(p)));
        }
        let v = get(s, token, &url).await?;
        for c in v["items"].as_array().into_iter().flatten() {
            let Some(id) = c["id"].as_str() else { continue };
            if c["deleted"].as_bool() == Some(true) {
                continue;
            }
            let role = c["accessRole"].as_str().unwrap_or("reader");
            if role == "freeBusyReader" {
                continue;
            }
            out.push(RemoteCalendar {
                remote_id: id.to_owned(),
                name: c["summaryOverride"]
                    .as_str()
                    .or(c["summary"].as_str())
                    .unwrap_or(id)
                    .to_owned(),
                color: c["backgroundColor"].as_str().map(str::to_owned),
                writable: matches!(role, "owner" | "writer"),
                time_zone: c["timeZone"].as_str().map(str::to_owned),
                primary: c["primary"].as_bool() == Some(true),
            });
        }
        page = v["nextPageToken"].as_str().map(str::to_owned);
        if page.is_none() {
            break;
        }
    }
    Ok(out)
}

/// What changed in a calendar since `state`.
#[derive(Debug, Default)]
pub struct Delta {
    /// Everything was read again: events not in `upserts` are gone.
    pub full: bool,
    pub upserts: Vec<RemoteEvent>,
    pub deletes: Vec<String>,
    pub state: Option<String>,
}

fn parse_time(v: &Value, fallback_zone: Option<&str>) -> Option<(EventTime, Option<String>)> {
    if let Some(d) = v["date"].as_str() {
        let d: jiff::civil::Date = d.parse().ok()?;
        return Some((EventTime::Date(d), None));
    }
    let t = OffsetDateTime::parse(v["dateTime"].as_str()?, &Rfc3339).ok()?;
    let zone = v["timeZone"]
        .as_str()
        .or(fallback_zone)
        .and_then(ical::zone)
        .map(|(n, _)| n);
    Some((EventTime::At(t), zone))
}

/// An event of the API as stored here.
pub fn event(v: &Value, calendar_zone: Option<&str>) -> Option<RemoteEvent> {
    let id = v["id"].as_str()?.to_owned();
    let status = match v["status"].as_str() {
        Some("cancelled") => Status::Cancelled,
        Some("tentative") => Status::Tentative,
        _ => Status::Confirmed,
    };
    let recurrence_id = parse_time(&v["originalStartTime"], calendar_zone).map(|(t, _)| t.instant());
    // A cancelled instance carries little more than its id and original start.
    let (start, zone) = match parse_time(&v["start"], calendar_zone) {
        Some(s) => s,
        None => (EventTime::At(recurrence_id?), None),
    };
    let end = parse_time(&v["end"], calendar_zone)
        .map(|(t, _)| t)
        .unwrap_or(start);
    let mut rrule = None;
    let (mut rdates, mut exdates) = (Vec::new(), Vec::new());
    let fallback = zone
        .as_deref()
        .and_then(ical::zone)
        .map(|(_, z)| z)
        .unwrap_or(jiff::tz::TimeZone::UTC);
    for line in v["recurrence"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(100)
    {
        let Some(p) = ical::content_line(line) else {
            continue;
        };
        match p.name.as_str() {
            "RRULE" if rrule.is_none() => rrule = Some(p.value.clone()),
            "EXDATE" | "RDATE" => {
                let target = if p.name == "EXDATE" {
                    &mut exdates
                } else {
                    &mut rdates
                };
                for value in p.value.split(',').take(1000) {
                    let one = ical::Prop {
                        name: p.name.clone(),
                        params: p.params.clone(),
                        value: value.to_owned(),
                    };
                    if let Some((t, _)) = ical::read_time(&one, &fallback) {
                        target.push(t.instant());
                    }
                }
            }
            _ => {}
        }
    }
    let text = |k: &str| {
        v[k].as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    Some(RemoteEvent {
        remote_id: id,
        resource: None,
        uid: v["iCalUID"].as_str().map(str::to_owned),
        etag: v["etag"].as_str().map(str::to_owned),
        title: text("summary").unwrap_or_default(),
        description: text("description"),
        location: text("location"),
        start,
        end,
        time_zone: zone,
        rrule,
        rdates,
        exdates,
        recurrence_id: if v["recurringEventId"].is_string() {
            recurrence_id
        } else {
            None
        },
        status,
        raw: None,
    })
}

/// Reads what changed since `state` (a sync token), or everything without one. A token Google
/// no longer accepts (`410 Gone`) starts a full read.
pub async fn sync(
    s: &Settings,
    token: &str,
    calendar: &str,
    calendar_zone: Option<&str>,
    state: Option<&str>,
) -> Result<Delta, Failure> {
    match read(s, token, calendar, calendar_zone, state).await {
        Err(Failure::Protocol) if state.is_some() => read(s, token, calendar, calendar_zone, None).await,
        other => other,
    }
}

async fn read(
    s: &Settings,
    token: &str,
    calendar: &str,
    calendar_zone: Option<&str>,
    state: Option<&str>,
) -> Result<Delta, Failure> {
    let mut delta = Delta {
        full: state.is_none(),
        ..Delta::default()
    };
    let mut page: Option<String> = None;
    let mut seen = 0usize;
    loop {
        // Deleted events are always part of an incremental answer, so the full read asks for them
        // too (the parameters of both must match).
        let mut url = format!(
            "{}/calendars/{}/events?maxResults={PAGE}&showDeleted=true",
            base(s),
            enc(calendar)
        );
        if let Some(t) = state {
            url.push_str(&format!("&syncToken={}", enc(t)));
        }
        if let Some(p) = &page {
            url.push_str(&format!("&pageToken={}", enc(p)));
        }
        let v = get(s, token, &url).await?;
        for item in v["items"].as_array().into_iter().flatten() {
            seen += 1;
            if seen > MAX_EVENTS {
                return Err(Failure::TooLarge);
            }
            let Some(e) = event(item, calendar_zone) else {
                continue;
            };
            // A cancelled event is gone; a cancelled instance hides its occurrence.
            if e.status == Status::Cancelled && e.recurrence_id.is_none() {
                delta.deletes.push(e.remote_id);
            } else {
                delta.upserts.push(e);
            }
        }
        page = v["nextPageToken"].as_str().map(str::to_owned);
        if page.is_none() {
            delta.state = v["nextSyncToken"].as_str().map(str::to_owned);
            return Ok(delta);
        }
    }
}

fn body(f: &Fields<'_>, repeat: Option<&str>) -> Value {
    let zone = f.time_zone.unwrap_or("UTC");
    let at = |t: &EventTime| match t {
        EventTime::Date(d) => json!({ "date": d.to_string() }),
        EventTime::At(t) => json!({
            "dateTime": t.format(&Rfc3339).unwrap_or_default(),
            "timeZone": zone,
        }),
    };
    let mut b = json!({
        "summary": f.title,
        "description": f.description,
        "location": f.location,
        "start": at(&f.start),
        "end": at(&f.end),
    });
    if let Some(r) = repeat {
        b["recurrence"] = json!([format!("RRULE:{r}")]);
    }
    b
}

/// A Google event id from a stable key (lowercase base32hex, as the API accepts): a retried
/// creation finds the event made the first time instead of making a second one.
pub fn event_id(key: &str) -> String {
    use std::fmt::Write;
    const ALPHABET: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
    let digest = <sha2::Sha256 as sha2::Digest>::digest(key.as_bytes());
    let mut out = String::from("bg");
    let mut bits: u32 = 0;
    let mut n = 0;
    for b in digest.iter() {
        bits = (bits << 8) | u32::from(*b);
        n += 8;
        while n >= 5 {
            n -= 5;
            let _ = out.write_char(char::from(ALPHABET[((bits >> n) & 31) as usize]));
        }
    }
    out
}

pub async fn create(
    s: &Settings,
    token: &str,
    calendar: &str,
    f: &Fields<'_>,
    repeat: Option<&str>,
    id: Option<&str>,
) -> Result<RemoteEvent, Failure> {
    let mut b = body(f, repeat);
    if let Some(id) = id {
        b["id"] = json!(id);
    }
    let url = format!("{}/calendars/{}/events?sendUpdates=none", base(s), enc(calendar));
    let res = http::send(
        s,
        Request::new(Method::POST, &url)
            .header("authorization", format!("Bearer {token}"))
            .body("application/json", b.to_string()),
    )
    .await?;
    if res.status == 409
        && let Some(id) = id
    {
        // Made by an earlier attempt of the same call.
        let url = format!("{}/calendars/{}/events/{}", base(s), enc(calendar), enc(id));
        let v = get(s, token, &url).await?;
        return event(&v, f.time_zone).ok_or(Failure::Protocol);
    }
    if !res.ok() {
        return Err(status_failure(res.status));
    }
    event(&res.json()?, f.time_zone).ok_or(Failure::Protocol)
}

pub async fn update(
    s: &Settings,
    token: &str,
    calendar: &str,
    id: &str,
    f: &Fields<'_>,
) -> Result<RemoteEvent, Failure> {
    let url = format!(
        "{}/calendars/{}/events/{}?sendUpdates=none",
        base(s),
        enc(calendar),
        enc(id)
    );
    let res = http::send(
        s,
        Request::new(Method::PATCH, &url)
            .header("authorization", format!("Bearer {token}"))
            .body("application/json", body(f, None).to_string()),
    )
    .await?;
    if !res.ok() {
        return Err(status_failure(res.status));
    }
    event(&res.json()?, f.time_zone).ok_or(Failure::Protocol)
}

/// Deletes an event (already gone counts as deleted).
pub async fn delete(s: &Settings, token: &str, calendar: &str, id: &str) -> Result<(), Failure> {
    let url = format!(
        "{}/calendars/{}/events/{}?sendUpdates=none",
        base(s),
        enc(calendar),
        enc(id)
    );
    let res = http::send(
        s,
        Request::new(Method::DELETE, &url).header("authorization", format!("Bearer {token}")),
    )
    .await?;
    if res.ok() || res.status == 404 || res.status == 410 {
        Ok(())
    } else {
        Err(status_failure(res.status))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn events_series_and_cancelled_instances() {
        let master = json!({
            "id": "abc", "status": "confirmed", "summary": "Standup", "iCalUID": "abc@google.com",
            "start": { "dateTime": "2026-10-05T09:00:00+02:00", "timeZone": "Europe/Paris" },
            "end": { "dateTime": "2026-10-05T09:15:00+02:00", "timeZone": "Europe/Paris" },
            "recurrence": ["RRULE:FREQ=WEEKLY;BYDAY=MO", "EXDATE;TZID=Europe/Paris:20261012T090000"]
        });
        let e = event(&master, None).unwrap();
        assert_eq!(e.rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO"));
        assert_eq!(e.exdates.len(), 1);
        assert_eq!(e.exdates[0].hour(), 7);
        assert_eq!(e.time_zone.as_deref(), Some("Europe/Paris"));
        let cancelled = json!({
            "id": "abc_20261019T070000Z", "status": "cancelled", "recurringEventId": "abc",
            "iCalUID": "abc@google.com",
            "originalStartTime": { "dateTime": "2026-10-19T09:00:00+02:00", "timeZone": "Europe/Paris" }
        });
        let c = event(&cancelled, None).unwrap();
        assert_eq!(c.status, Status::Cancelled);
        assert!(c.recurrence_id.is_some());
        let day = json!({ "id": "d", "summary": "Trip", "start": { "date": "2026-12-24" }, "end": { "date": "2026-12-27" } });
        let d = event(&day, None).unwrap();
        assert!(d.start.is_date() && d.end.is_date());
    }

    #[test]
    fn event_ids_are_stable_and_valid() {
        let a = event_id("run:call-1");
        assert_eq!(a, event_id("run:call-1"));
        assert_ne!(a, event_id("run:call-2"));
        assert!(a.len() >= 5 && a.len() <= 1024);
        assert!(a.chars().all(|c| matches!(c, 'a'..='v' | '0'..='9')));
    }
}
