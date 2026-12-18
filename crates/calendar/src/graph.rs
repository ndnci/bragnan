//! Microsoft Graph (Outlook calendars): the calendar list, events synced with the delta function
//! of a calendar view, and events written.
//!
//! A calendar view is a fixed range (here from 90 days ago to 400 days ahead) whose events come
//! already expanded (single events, occurrences and exceptions of series); its delta link gives
//! what changed since. When the range has moved too far, or Graph no longer knows the link
//! (`410 Gone`, `syncStateNotFound`), the view is read again from scratch. Times are asked in UTC
//! (`Prefer: outlook.timezone="UTC"`), so Windows zone names never need translating.
//!
//! <https://learn.microsoft.com/en-us/graph/delta-query-events>,
//! <https://learn.microsoft.com/en-us/graph/api/event-delta?view=graph-rest-1.0>.

use bragnan_net::reqwest::Method;
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::http::{self, Request};
use crate::ical::Fields;
use crate::{EventTime, Failure, RemoteCalendar, RemoteEvent, Settings, Status};

/// Scopes asked for calendars: read and write the person's calendars (delegated).
pub const SCOPES: &[&str] = &["https://graph.microsoft.com/Calendars.ReadWrite"];

const MAX_EVENTS: usize = 20_000;
const BEHIND: time::Duration = time::Duration::days(90);
const AHEAD: time::Duration = time::Duration::days(400);
/// A view is read again once it covers less than this ahead.
const REFRESH_AHEAD: time::Duration = time::Duration::days(300);

fn base(s: &Settings) -> String {
    format!("{}/v1.0", s.graph_api)
}

fn enc(id: &str) -> String {
    url::form_urlencoded::byte_serialize(id.as_bytes()).collect()
}

fn status_failure(status: u16) -> Failure {
    match status {
        401 => Failure::NeedsSignIn,
        403 | 404 | 409 | 412 => Failure::Refused,
        _ => Failure::Unreachable,
    }
}

fn utc_prefer() -> String {
    "outlook.timezone=\"UTC\", odata.maxpagesize=200".into()
}

/// A next or delta link must stay on the configured Graph address.
fn same_service(s: &Settings, link: &str) -> bool {
    link.starts_with(&format!("{}/", s.graph_api))
}

async fn get(s: &Settings, token: &str, url: &str) -> Result<Value, Failure> {
    let res = http::send(
        s,
        Request::new(Method::GET, url)
            .header("authorization", format!("Bearer {token}"))
            .header("prefer", utc_prefer()),
    )
    .await?;
    if res.status == 410 {
        return Err(Failure::Protocol);
    }
    if !res.ok() {
        // An expired delta token is a 40x with `syncStateNotFound`.
        let gone = res.json().ok().is_some_and(|v| {
            v["error"]["code"].as_str().is_some_and(|c| {
                c.eq_ignore_ascii_case("syncStateNotFound") || c.eq_ignore_ascii_case("resyncRequired")
            })
        });
        return Err(if gone {
            Failure::Protocol
        } else {
            status_failure(res.status)
        });
    }
    res.json()
}

pub async fn calendars(s: &Settings, token: &str) -> Result<Vec<RemoteCalendar>, Failure> {
    let mut out = Vec::new();
    let mut url = format!("{}/me/calendars?$top=100", base(s));
    for _ in 0..10 {
        let v = get(s, token, &url).await?;
        for c in v["value"].as_array().into_iter().flatten() {
            let Some(id) = c["id"].as_str() else { continue };
            out.push(RemoteCalendar {
                remote_id: id.to_owned(),
                name: c["name"].as_str().unwrap_or("Calendar").to_owned(),
                color: c["hexColor"]
                    .as_str()
                    .filter(|h| !h.is_empty())
                    .map(str::to_owned),
                writable: c["canEdit"].as_bool().unwrap_or(false),
                time_zone: None,
                primary: c["isDefaultCalendar"].as_bool() == Some(true),
            });
        }
        match v["@odata.nextLink"].as_str() {
            Some(next) if same_service(s, next) => url = next.to_owned(),
            _ => break,
        }
    }
    Ok(out)
}

/// `2026-10-05T07:00:00.0000000` in UTC.
fn utc_time(v: &str) -> Option<OffsetDateTime> {
    let v = v.trim().trim_end_matches('Z');
    let (date, rest) = v.split_once('T')?;
    let d: jiff::civil::Date = date.parse().ok()?;
    let hms: Vec<&str> = rest.split('.').next()?.split(':').collect();
    let num = |i: usize| hms.get(i).and_then(|x| x.parse::<u8>().ok());
    let t = time::Time::from_hms(num(0)?, num(1)?, num(2).unwrap_or(0)).ok()?;
    let date = time::Date::from_calendar_date(
        i32::from(d.year()),
        time::Month::try_from(d.month() as u8).ok()?,
        d.day() as u8,
    )
    .ok()?;
    Some(date.with_time(t).assume_utc())
}

pub fn event(v: &Value) -> Option<RemoteEvent> {
    let id = v["id"].as_str()?.to_owned();
    let all_day = v["isAllDay"].as_bool() == Some(true);
    let start = utc_time(v["start"]["dateTime"].as_str()?)?;
    let end = v["end"]["dateTime"].as_str().and_then(utc_time).unwrap_or(start);
    let (start, end) = if all_day {
        (
            EventTime::Date(crate::instant_date(start)),
            EventTime::Date(crate::instant_date(end)),
        )
    } else {
        (EventTime::At(start), EventTime::At(end))
    };
    let text = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    Some(RemoteEvent {
        remote_id: id,
        resource: None,
        uid: v["iCalUId"].as_str().map(str::to_owned),
        etag: v["@odata.etag"].as_str().map(str::to_owned),
        title: text(v["subject"].as_str()).unwrap_or_default(),
        // The preview is plain text; the body may be HTML.
        description: text(v["bodyPreview"].as_str()),
        location: text(v["location"]["displayName"].as_str()),
        start,
        end,
        time_zone: None,
        rrule: None,
        rdates: Vec::new(),
        exdates: Vec::new(),
        recurrence_id: None,
        status: if v["isCancelled"].as_bool() == Some(true) {
            Status::Cancelled
        } else if v["showAs"].as_str() == Some("tentative") {
            Status::Tentative
        } else {
            Status::Confirmed
        },
        raw: None,
    })
}

/// What changed in a calendar view.
#[derive(Debug, Default)]
pub struct Delta {
    pub full: bool,
    pub upserts: Vec<RemoteEvent>,
    pub deletes: Vec<String>,
    /// The delta link for next time, and the range it covers.
    pub state: Option<String>,
    pub window: Option<(OffsetDateTime, OffsetDateTime)>,
}

fn iso(t: OffsetDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

/// Reads what changed since `state` (a delta link), or the whole view without one.
pub async fn sync(
    s: &Settings,
    token: &str,
    calendar: &str,
    state: Option<&str>,
    window: Option<(OffsetDateTime, OffsetDateTime)>,
) -> Result<Delta, Failure> {
    let now = OffsetDateTime::now_utc();
    let usable = match (state, window) {
        (Some(link), Some((_, end))) => same_service(s, link) && end - now > REFRESH_AHEAD,
        _ => false,
    };
    if usable {
        match read(s, token, state.unwrap_or_default(), false, window).await {
            Err(Failure::Protocol) => {}
            other => return other,
        }
    }
    let day = |t: OffsetDateTime| t.replace_time(time::Time::MIDNIGHT);
    let w = (day(now - BEHIND), day(now + AHEAD));
    let first = format!(
        "{}/me/calendars/{}/calendarView/delta?startDateTime={}&endDateTime={}",
        base(s),
        enc(calendar),
        iso(w.0),
        iso(w.1)
    );
    read(s, token, &first, true, Some(w)).await
}

async fn read(
    s: &Settings,
    token: &str,
    first: &str,
    full: bool,
    window: Option<(OffsetDateTime, OffsetDateTime)>,
) -> Result<Delta, Failure> {
    let mut delta = Delta {
        full,
        window,
        ..Delta::default()
    };
    let mut url = first.to_owned();
    let mut seen = 0usize;
    for _ in 0..500 {
        let v = get(s, token, &url).await?;
        for item in v["value"].as_array().into_iter().flatten() {
            seen += 1;
            if seen > MAX_EVENTS {
                return Err(Failure::TooLarge);
            }
            if !item["@removed"].is_null() {
                if let Some(id) = item["id"].as_str() {
                    delta.deletes.push(id.to_owned());
                }
                continue;
            }
            match event(item) {
                Some(e) if e.status == Status::Cancelled => delta.deletes.push(e.remote_id),
                Some(e) => delta.upserts.push(e),
                None => {}
            }
        }
        if let Some(link) = v["@odata.deltaLink"].as_str() {
            if !same_service(s, link) {
                return Err(Failure::Protocol);
            }
            delta.state = Some(link.to_owned());
            return Ok(delta);
        }
        match v["@odata.nextLink"].as_str() {
            Some(next) if same_service(s, next) => url = next.to_owned(),
            _ => return Err(Failure::Protocol),
        }
    }
    Err(Failure::TooLarge)
}

fn body(f: &Fields<'_>) -> Value {
    let at = |t: &EventTime| {
        let t = match t {
            EventTime::Date(d) => crate::date_instant(*d),
            EventTime::At(t) => *t,
        };
        json!({ "dateTime": iso(t).trim_end_matches('Z'), "timeZone": "UTC" })
    };
    json!({
        "subject": f.title,
        "body": { "contentType": "text", "content": f.description.unwrap_or_default() },
        "location": { "displayName": f.location.unwrap_or_default() },
        "isAllDay": f.start.is_date(),
        "start": at(&f.start),
        "end": at(&f.end),
    })
}

async fn send_json(
    s: &Settings,
    token: &str,
    method: Method,
    url: &str,
    b: &Value,
) -> Result<RemoteEvent, Failure> {
    let res = http::send(
        s,
        Request::new(method, url)
            .header("authorization", format!("Bearer {token}"))
            .header("prefer", utc_prefer())
            .body("application/json", b.to_string()),
    )
    .await?;
    if !res.ok() {
        return Err(status_failure(res.status));
    }
    event(&res.json()?).ok_or(Failure::Protocol)
}

/// Creates an event; `transaction_id` lets Graph recognise a retried creation.
pub async fn create(
    s: &Settings,
    token: &str,
    calendar: &str,
    f: &Fields<'_>,
    transaction_id: Option<&str>,
) -> Result<RemoteEvent, Failure> {
    let mut b = body(f);
    if let Some(t) = transaction_id {
        b["transactionId"] = json!(t);
    }
    let url = format!("{}/me/calendars/{}/events", base(s), enc(calendar));
    send_json(s, token, Method::POST, &url, &b).await
}

pub async fn update(s: &Settings, token: &str, id: &str, f: &Fields<'_>) -> Result<RemoteEvent, Failure> {
    let url = format!("{}/me/events/{}", base(s), enc(id));
    send_json(s, token, Method::PATCH, &url, &body(f)).await
}

pub async fn delete(s: &Settings, token: &str, id: &str) -> Result<(), Failure> {
    let url = format!("{}/me/events/{}", base(s), enc(id));
    let res = http::send(
        s,
        Request::new(Method::DELETE, &url).header("authorization", format!("Bearer {token}")),
    )
    .await?;
    if res.ok() || res.status == 404 {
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
    fn events_are_read_in_utc() {
        let v = json!({
            "id": "AAMk1", "subject": "Lunch", "bodyPreview": "Bring the notes",
            "start": { "dateTime": "2026-10-05T11:30:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-10-05T12:30:00.0000000", "timeZone": "UTC" },
            "location": { "displayName": "Cafe" }, "isAllDay": false, "showAs": "busy"
        });
        let e = event(&v).unwrap();
        assert_eq!(e.start.instant().hour(), 11);
        assert_eq!(e.location.as_deref(), Some("Cafe"));
        let day = json!({
            "id": "AAMk2", "subject": "Holiday", "isAllDay": true,
            "start": { "dateTime": "2026-12-24T00:00:00.0000000", "timeZone": "UTC" },
            "end": { "dateTime": "2026-12-25T00:00:00.0000000", "timeZone": "UTC" }
        });
        assert!(event(&day).unwrap().start.is_date());
        assert!(utc_time("not a time").is_none());
    }
}
