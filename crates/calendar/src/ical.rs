//! iCalendar (RFC 5545) as far as calendars need it: content lines (§3.1, folding, parameters,
//! escaped text), components, the VEVENTs of a resource, and writing an event back.
//!
//! Everything read here is untrusted: sizes are bounded, unknown properties are kept as they are
//! (so an edited CalDAV event keeps its attendees and alarms) and nothing is interpreted beyond
//! dates, text and recurrence.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use time::OffsetDateTime;

use crate::{EventTime, RemoteEvent, Status};

/// A resource or feed larger than this is refused.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Events read from one resource or feed.
pub const MAX_EVENTS: usize = 20_000;
const MAX_DEPTH: usize = 8;
const MAX_TEXT: usize = 8_000;

/// A property: name (upper case), parameters and raw value (still escaped).
#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub value: String,
}

impl Prop {
    pub fn new(name: &str, value: impl Into<String>) -> Self {
        Prop {
            name: name.to_owned(),
            params: Vec::new(),
            value: value.into(),
        }
    }

    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A component (`VCALENDAR`, `VEVENT`, `VTIMEZONE`, `VALARM`…).
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub name: String,
    pub props: Vec<Prop>,
    pub children: Vec<Component>,
}

impl Component {
    pub fn new(name: &str) -> Self {
        Component {
            name: name.to_owned(),
            props: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn prop(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == name)
    }

    pub fn props_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Prop> {
        self.props.iter().filter(move |p| p.name == name)
    }

    /// Replaces every property `name` with `prop` (or removes them with `None`).
    pub fn set(&mut self, name: &str, prop: Option<Prop>) {
        let at = self.props.iter().position(|p| p.name == name);
        self.props.retain(|p| p.name != name);
        if let Some(p) = prop {
            let at = at.unwrap_or(self.props.len()).min(self.props.len());
            self.props.insert(at, p);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    TooLarge,
    Malformed,
}

/// Unfolds lines (§3.1): a line starting with a space or a tab continues the previous one.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix([' ', '\t'])
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        if !line.is_empty() {
            lines.push(line.to_owned());
        }
    }
    lines
}

/// `NAME;P1=v;P2="a,b":value`.
pub fn content_line(line: &str) -> Option<Prop> {
    let mut in_quotes = false;
    let mut split = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                split = Some(i);
                break;
            }
            _ => {}
        }
    }
    let i = split?;
    let (head, value) = (&line[..i], &line[i + 1..]);
    let mut parts = Vec::new();
    let mut cur = String::new();
    in_quotes = false;
    for c in head.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                cur.push(c);
            }
            ';' if !in_quotes => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    parts.push(cur);
    let mut it = parts.into_iter();
    let name = it.next()?.trim().to_ascii_uppercase();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let params = it
        .filter_map(|p| {
            let (k, v) = p.split_once('=')?;
            Some((
                k.trim().to_ascii_uppercase(),
                v.trim().trim_matches('"').to_owned(),
            ))
        })
        .collect();
    Some(Prop {
        name,
        params,
        value: value.to_owned(),
    })
}

/// Parses a whole iCalendar object (one or more `VCALENDAR`s, as a feed may hold).
pub fn parse(text: &str) -> Result<Vec<Component>, ParseError> {
    if text.len() > MAX_BYTES {
        return Err(ParseError::TooLarge);
    }
    let mut stack: Vec<Component> = Vec::new();
    let mut done = Vec::new();
    let mut count = 0usize;
    for line in unfold(text) {
        let Some(p) = content_line(&line) else {
            continue;
        };
        match p.name.as_str() {
            "BEGIN" => {
                if stack.len() >= MAX_DEPTH {
                    return Err(ParseError::Malformed);
                }
                count += 1;
                if count > MAX_EVENTS * 4 {
                    return Err(ParseError::TooLarge);
                }
                stack.push(Component::new(&p.value.trim().to_ascii_uppercase()));
            }
            "END" => {
                let c = stack.pop().ok_or(ParseError::Malformed)?;
                if !c.name.eq_ignore_ascii_case(p.value.trim()) {
                    return Err(ParseError::Malformed);
                }
                match stack.last_mut() {
                    Some(parent) => parent.children.push(c),
                    None => done.push(c),
                }
            }
            _ => {
                if let Some(c) = stack.last_mut() {
                    c.props.push(p);
                }
            }
        }
    }
    if !stack.is_empty() || done.is_empty() {
        return Err(ParseError::Malformed);
    }
    Ok(done)
}

/// Folds at 75 octets (§3.1), never inside a UTF-8 character.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for c in line.chars() {
        let n = c.len_utf8();
        if width + n > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += n;
    }
    out.push_str("\r\n");
}

fn write_component(c: &Component, out: &mut String) {
    fold(&format!("BEGIN:{}", c.name), out);
    for p in &c.props {
        let mut line = p.name.clone();
        for (k, v) in &p.params {
            line.push(';');
            line.push_str(k);
            line.push('=');
            if v.contains([':', ';', ',']) {
                line.push('"');
                line.push_str(&v.replace('"', ""));
                line.push('"');
            } else {
                line.push_str(v);
            }
        }
        line.push(':');
        line.push_str(&p.value);
        fold(&line, out);
    }
    for child in &c.children {
        write_component(child, out);
    }
    fold(&format!("END:{}", c.name), out);
}

/// Writes components back as iCalendar text (CRLF, folded).
pub fn write(components: &[Component]) -> String {
    let mut out = String::new();
    for c in components {
        write_component(c, &mut out);
    }
    out
}

/// Reads TEXT (§3.3.11): `\n`, `\,`, `\;`, `\\`. Bounded.
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(MAX_TEXT));
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if out.len() >= MAX_TEXT {
            break;
        }
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            o => out.push(o),
        }
    }
    out
}

/// Windows time zone names some servers (Exchange) put in TZID, for the common ones.
const WINDOWS_ZONES: &[(&str, &str)] = &[
    ("UTC", "UTC"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Romance Standard Time", "Europe/Paris"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("FLE Standard Time", "Europe/Kiev"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("India Standard Time", "Asia/Kolkata"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("Eastern Standard Time", "America/New_York"),
    ("Central Standard Time", "America/Chicago"),
    ("Mountain Standard Time", "America/Denver"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("Central Standard Time (Mexico)", "America/Mexico_City"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("Egypt Standard Time", "Africa/Cairo"),
];

/// An IANA time zone for a TZID: an IANA name, a known Windows name, or a prefixed name ending
/// in an IANA one (`/mozilla.org/20050126_1/Europe/Berlin`).
pub fn zone(tzid: &str) -> Option<(String, TimeZone)> {
    let tzid = tzid.trim();
    if tzid.is_empty() || tzid.len() > 120 {
        return None;
    }
    let try_name = |n: &str| TimeZone::get(n).ok().map(|z| (n.to_owned(), z));
    if let Some(z) = try_name(tzid) {
        return Some(z);
    }
    if let Some((_, iana)) = WINDOWS_ZONES.iter().find(|(w, _)| w.eq_ignore_ascii_case(tzid)) {
        return try_name(iana);
    }
    let parts: Vec<&str> = tzid.split('/').filter(|p| !p.is_empty()).collect();
    for n in [3, 2] {
        if parts.len() >= n
            && let Some(z) = try_name(&parts[parts.len() - n..].join("/"))
        {
            return Some(z);
        }
    }
    None
}

pub(crate) fn civil_datetime(v: &str) -> Option<DateTime> {
    let v = v.trim();
    let (d, t) = v.split_once(['T', 't'])?;
    let date = civil_date(d)?;
    let t = t.trim_end_matches(['Z', 'z']);
    if t.len() < 6 || !t[..6].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let num = |a: usize| t[a..a + 2].parse::<i8>().ok();
    // A leap second (60) is read as 59.
    let time = jiff::civil::Time::new(num(0)?, num(2)?, num(4)?.min(59), 0).ok()?;
    Some(date.to_datetime(time))
}

pub fn civil_date(v: &str) -> Option<Date> {
    let v = v.trim();
    if v.len() != 8 || !v.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Date::new(v[..4].parse().ok()?, v[4..6].parse().ok()?, v[6..8].parse().ok()?).ok()
}

pub(crate) fn to_offset(ts: jiff::Timestamp) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(ts.as_second()).ok()
}

/// A wall-clock time in a zone as an instant (a time in a DST gap moves forward, as RFC 5545
/// §3.3.5 asks).
pub fn place(dt: DateTime, zone: &TimeZone) -> Option<OffsetDateTime> {
    zone.to_ambiguous_zoned_datetime(dt)
        .compatible()
        .ok()
        .and_then(|z| to_offset(z.timestamp()))
}

/// A DATE or DATE-TIME property value: `(value, zone name when the TZID was understood)`.
/// A floating time (no zone) is read in `fallback`.
pub fn read_time(p: &Prop, fallback: &TimeZone) -> Option<(EventTime, Option<String>)> {
    read_value(&p.value, p.param("VALUE"), p.param("TZID"), fallback)
}

fn read_value(
    value: &str,
    kind: Option<&str>,
    tzid: Option<&str>,
    fallback: &TimeZone,
) -> Option<(EventTime, Option<String>)> {
    let v = value.trim();
    if kind.is_some_and(|k| k.eq_ignore_ascii_case("DATE")) || (v.len() == 8 && !v.contains('T')) {
        return civil_date(v).map(|d| (EventTime::Date(d), None));
    }
    let dt = civil_datetime(v)?;
    if v.ends_with(['Z', 'z']) {
        return place(dt, &TimeZone::UTC).map(|t| (EventTime::At(t), Some("UTC".to_owned())));
    }
    match tzid.and_then(zone) {
        Some((name, z)) => place(dt, &z).map(|t| (EventTime::At(t), Some(name))),
        None => place(dt, fallback).map(|t| (EventTime::At(t), None)),
    }
}

/// Every value of the list properties `name` (EXDATE, RDATE: comma-separated), as instants
/// (dates at midnight UTC).
fn times_of(c: &Component, name: &str, fallback: &TimeZone) -> Vec<OffsetDateTime> {
    let mut out = Vec::new();
    for p in c.props_named(name) {
        if p.param("VALUE").is_some_and(|v| v.eq_ignore_ascii_case("PERIOD")) {
            continue;
        }
        for v in p.value.split(',').take(1000) {
            if let Some((t, _)) = read_value(v, p.param("VALUE"), p.param("TZID"), fallback) {
                out.push(t.instant());
            }
        }
    }
    out
}

/// A DURATION value (§3.3.6), in seconds.
fn duration(v: &str) -> Option<i64> {
    let v = v.trim();
    let (neg, v) = match v.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let v = v.strip_prefix('P')?;
    let mut total: i64 = 0;
    let mut num = String::new();
    let mut in_time = false;
    for c in v.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => num.push(c),
            unit => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += n * match (unit, in_time) {
                    ('W', false) => 604_800,
                    ('D', false) => 86_400,
                    ('H', true) => 3_600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
        }
    }
    Some(if neg { -total } else { total })
}

/// The events of one VCALENDAR's VEVENTs. `resource` is the CalDAV href (or a feed's name) the
/// rows are filed under; masters get `resource` as their remote id, overrides
/// `resource#<recurrence-id>`. `raw` keeps the whole resource on the master (CalDAV edits).
pub fn events(cal: &Component, resource: &str, raw: Option<&str>, fallback: &TimeZone) -> Vec<RemoteEvent> {
    let mut out = Vec::new();
    for c in cal
        .children
        .iter()
        .filter(|c| c.name == "VEVENT")
        .take(MAX_EVENTS)
    {
        let Some(start_prop) = c.prop("DTSTART") else {
            continue;
        };
        let Some((start, zone_name)) = read_time(start_prop, fallback) else {
            continue;
        };
        let end = match (
            c.prop("DTEND").and_then(|p| read_time(p, fallback)),
            c.prop("DURATION"),
        ) {
            (Some((e, _)), _) => e,
            (None, Some(d)) => match duration(&d.value) {
                Some(secs) => start.plus_seconds(secs),
                None => start.default_end(),
            },
            (None, None) => start.default_end(),
        };
        let end = if end.instant() < start.instant() {
            start.default_end()
        } else {
            end
        };
        let uid = c
            .prop("UID")
            .map(|p| p.value.trim().chars().take(500).collect::<String>())
            .filter(|u| !u.is_empty());
        let recurrence_id = c
            .prop("RECURRENCE-ID")
            .and_then(|p| read_time(p, fallback))
            .map(|(t, _)| t.instant());
        let text = |name: &str| {
            c.prop(name)
                .map(|p| unescape(&p.value))
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        };
        let status = match c.prop("STATUS").map(|p| p.value.trim().to_ascii_uppercase()) {
            Some(s) if s == "CANCELLED" => Status::Cancelled,
            Some(s) if s == "TENTATIVE" => Status::Tentative,
            _ => Status::Confirmed,
        };
        let rrule = if recurrence_id.is_none() {
            c.prop("RRULE")
                .map(|p| p.value.trim().to_owned())
                .filter(|r| !r.is_empty() && r.len() <= 1000)
        } else {
            None
        };
        let remote_id = match recurrence_id {
            Some(r) => format!("{resource}#{}", r.unix_timestamp()),
            None => resource.to_owned(),
        };
        out.push(RemoteEvent {
            remote_id,
            resource: Some(resource.to_owned()),
            uid,
            etag: None,
            title: text("SUMMARY").unwrap_or_default().chars().take(300).collect(),
            description: text("DESCRIPTION"),
            location: text("LOCATION").map(|l| l.chars().take(500).collect()),
            start,
            end,
            time_zone: zone_name,
            rrule,
            rdates: times_of(c, "RDATE", fallback),
            exdates: times_of(c, "EXDATE", fallback),
            recurrence_id,
            status,
            raw: if recurrence_id.is_none() {
                raw.map(str::to_owned)
            } else {
                None
            },
        });
    }
    out
}

/// What an event says, to write it.
#[derive(Debug, Clone)]
pub struct Fields<'a> {
    pub uid: &'a str,
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub location: Option<&'a str>,
    pub start: EventTime,
    pub end: EventTime,
    /// IANA zone for timed events (written as TZID; UTC otherwise).
    pub time_zone: Option<&'a str>,
}

fn stamp(t: OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

fn time_prop(name: &str, t: &EventTime, zone_name: Option<&str>) -> Prop {
    match t {
        EventTime::Date(d) => Prop {
            name: name.to_owned(),
            params: vec![("VALUE".into(), "DATE".into())],
            value: format!("{:04}{:02}{:02}", d.year(), d.month(), d.day()),
        },
        EventTime::At(at) => match zone_name.and_then(zone).filter(|(n, _)| n != "UTC") {
            Some((name_z, z)) => {
                let ts = jiff::Timestamp::from_second(at.unix_timestamp()).unwrap_or_default();
                let local = ts.to_zoned_datetime(z).datetime();
                Prop {
                    name: name.to_owned(),
                    params: vec![("TZID".into(), name_z)],
                    value: format!(
                        "{:04}{:02}{:02}T{:02}{:02}{:02}",
                        local.year(),
                        local.month(),
                        local.day(),
                        local.hour(),
                        local.minute(),
                        local.second()
                    ),
                }
            }
            None => Prop::new(name, stamp(*at)),
        },
    }
}

fn apply(ev: &mut Component, f: &Fields<'_>) {
    ev.set("SUMMARY", Some(Prop::new("SUMMARY", escape(f.title))));
    ev.set(
        "DESCRIPTION",
        f.description.map(|d| Prop::new("DESCRIPTION", escape(d))),
    );
    ev.set("LOCATION", f.location.map(|l| Prop::new("LOCATION", escape(l))));
    ev.set("DTSTART", Some(time_prop("DTSTART", &f.start, f.time_zone)));
    ev.set("DTEND", Some(time_prop("DTEND", &f.end, f.time_zone)));
    ev.set("DURATION", None);
    ev.set(
        "DTSTAMP",
        Some(Prop::new("DTSTAMP", stamp(OffsetDateTime::now_utc()))),
    );
    let seq = ev
        .prop("SEQUENCE")
        .and_then(|p| p.value.trim().parse::<u32>().ok())
        .map(|n| n.saturating_add(1));
    if let Some(n) = seq {
        ev.set("SEQUENCE", Some(Prop::new("SEQUENCE", n.to_string())));
    }
}

/// A new VCALENDAR holding one VEVENT (time zones are named by TZID: servers know IANA names;
/// RFC 7809 lets a client leave VTIMEZONE out when the server announces it, and the major ones
/// accept IANA TZIDs).
pub fn new_event(f: &Fields<'_>) -> String {
    let mut cal = Component::new("VCALENDAR");
    cal.props.push(Prop::new("VERSION", "2.0"));
    cal.props.push(Prop::new("PRODID", "-//Bragnan//Calendar//EN"));
    let mut ev = Component::new("VEVENT");
    ev.props.push(Prop::new("UID", f.uid));
    apply(&mut ev, f);
    cal.children.push(ev);
    write(&[cal])
}

/// The resource `raw` with its master VEVENT changed; every other property and component is kept.
pub fn patch_event(raw: &str, f: &Fields<'_>) -> Option<String> {
    let mut cals = parse(raw).ok()?;
    let cal = cals.iter_mut().find(|c| c.name == "VCALENDAR")?;
    let master = cal
        .children
        .iter_mut()
        .find(|c| c.name == "VEVENT" && c.prop("RECURRENCE-ID").is_none())?;
    apply(master, f);
    Some(write(&cals))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:VEVENT\r\nUID:abc@example.org\r\n\
DTSTART;TZID=Europe/Paris:20261005T090000\r\nDTEND;TZID=Europe/Paris:20261005T100000\r\nSUMMARY:Team \r\n meeting\\, weekly\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nEXDATE;TZID=Europe/Paris:20261012T090000\r\nATTENDEE;CN=\"Bob, B\":mailto:bob@example.org\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:abc@example.org\r\n\
RECURRENCE-ID;TZID=Europe/Paris:20261019T090000\r\nDTSTART;TZID=Europe/Paris:20261019T110000\r\nDURATION:PT30M\r\n\
SUMMARY:Moved\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_folded_lines_zones_overrides_and_durations() {
        let cals = parse(SAMPLE).unwrap();
        let evs = events(&cals[0], "/cal/abc.ics", Some(SAMPLE), &TimeZone::UTC);
        assert_eq!(evs.len(), 2);
        let m = &evs[0];
        assert_eq!(m.title, "Team meeting, weekly");
        assert_eq!(m.time_zone.as_deref(), Some("Europe/Paris"));
        // 09:00 in Paris in October (CEST, +02:00) is 07:00 UTC.
        assert_eq!(m.start.instant().hour(), 7);
        assert_eq!(m.rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO"));
        assert_eq!(m.exdates.len(), 1);
        assert!(m.raw.is_some());
        let o = &evs[1];
        assert_eq!(
            o.remote_id,
            format!("/cal/abc.ics#{}", o.recurrence_id.unwrap().unix_timestamp())
        );
        assert_eq!((o.end.instant() - o.start.instant()).whole_minutes(), 30);
        assert!(o.rrule.is_none());
    }

    #[test]
    fn writing_keeps_what_it_does_not_change() {
        let at = |h| {
            EventTime::At(
                place(
                    DateTime::constant(2026, 10, 5, h, 0, 0, 0),
                    &TimeZone::get("Europe/Paris").unwrap(),
                )
                .unwrap(),
            )
        };
        let f = Fields {
            uid: "abc@example.org",
            title: "Planning; with Bob",
            description: None,
            location: Some("Room 2"),
            start: at(14),
            end: at(15),
            time_zone: Some("Europe/Paris"),
        };
        let patched = patch_event(SAMPLE, &f).unwrap();
        assert!(patched.contains("ATTENDEE;CN=\"Bob, B\":mailto:bob@example.org"));
        assert!(patched.contains("BEGIN:VALARM"));
        assert!(patched.contains("SUMMARY:Planning\\; with Bob"));
        assert!(patched.contains("DTSTART;TZID=Europe/Paris:20261005T140000"));
        assert!(patched.contains("SUMMARY:Moved"), "the override stays");
        let again = parse(&patched).unwrap();
        assert_eq!(events(&again[0], "/x", None, &TimeZone::UTC).len(), 2);

        let new = new_event(&f);
        let evs = events(&parse(&new).unwrap()[0], "/y", None, &TimeZone::UTC);
        assert_eq!(evs[0].location.as_deref(), Some("Room 2"));
        assert_eq!(evs[0].start, f.start);
        for line in new.split("\r\n") {
            assert!(line.len() <= 75, "{line}");
        }
    }

    #[test]
    fn dates_windows_zones_and_bad_input() {
        let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:d\nDTSTART;VALUE=DATE:20261224\nSUMMARY:Holiday\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:w\nDTSTART;TZID=W. Europe Standard Time:20260105T100000\nSUMMARY:Exchange\nEND:VEVENT\nEND:VCALENDAR\n";
        let evs = events(&parse(ics).unwrap()[0], "feed", None, &TimeZone::UTC);
        assert_eq!(evs[0].start, EventTime::Date(Date::constant(2026, 12, 24)));
        assert_eq!(evs[0].end, EventTime::Date(Date::constant(2026, 12, 25)));
        assert_eq!(evs[1].time_zone.as_deref(), Some("Europe/Berlin"));
        assert_eq!(evs[1].start.instant().hour(), 9);
        assert_eq!(
            zone("/mozilla.org/20050126_1/America/New_York").unwrap().0,
            "America/New_York"
        );
        assert!(parse("BEGIN:VCALENDAR\nBEGIN:VEVENT\nEND:VCALENDAR\n").is_err());
        assert!(parse("").is_err());
        assert_eq!(duration("P1DT2H"), Some(93_600));
        assert_eq!(duration("-PT15M"), Some(-900));
    }
}
