//! CalDAV (RFC 4791) with WebDAV sync (RFC 6578): iCloud, Fastmail, Nextcloud and any server.
//!
//! Discovery: the address given (or its `/.well-known/caldav`, RFC 6764) → the signed-in
//! principal (`current-user-principal`, RFC 5397) → its `calendar-home-set` → the calendar
//! collections there that hold events. Redirects are followed by hand, a few times, every new
//! address checked by the egress guard (iCloud sends each person to their own host).
//!
//! Sync of one calendar: with a sync token, `sync-collection` gives the resources changed and
//! removed since; without one (or when the server forgets it), the ETags of every resource are
//! compared with the ones kept, gated by the collection's CTag. Changed resources are fetched with
//! `calendar-multiget`. Writes use `If-Match` / `If-None-Match` so another client's change is
//! never overwritten.

use std::collections::{HashMap, HashSet};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jiff::tz::TimeZone;
use url::Url;
use zeroize::Zeroizing;

use crate::http::{self, Request, Response, method};
use crate::{Failure, RemoteCalendar, RemoteEvent, Settings, ical};

const DAV: &str = "DAV:";
const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const CS: &str = "http://calendarserver.org/ns/";
const APPLE: &str = "http://apple.com/ns/ical/";
const MULTIGET_BATCH: usize = 50;
const MAX_RESOURCES: usize = 20_000;

/// Where and as whom.
pub struct Conn<'a> {
    pub settings: &'a Settings,
    pub username: &'a str,
    pub password: &'a str,
}

impl Conn<'_> {
    fn auth(&self) -> Zeroizing<String> {
        Zeroizing::new(format!(
            "Basic {}",
            STANDARD.encode(format!("{}:{}", self.username, self.password))
        ))
    }

    pub(crate) async fn request(
        &self,
        verb: &str,
        url: &str,
        depth: Option<&str>,
        body: Option<(&str, String)>,
        extra: &[(&'static str, String)],
    ) -> Result<Response, Failure> {
        let mut req = Request::new(method(verb), url)
            .header("authorization", self.auth().as_str())
            .limit(16 * 1024 * 1024);
        if let Some(d) = depth {
            req = req.header("depth", d);
        }
        for (k, v) in extra {
            req = req.header(k, v.clone());
        }
        if let Some((ct, b)) = body {
            req = req.body(ct, b.into_bytes());
        }
        let res = http::send(self.settings, req).await?;
        if res.status == 401 {
            return Err(Failure::AuthFailed);
        }
        Ok(res)
    }

    /// PROPFIND, following up to four redirects; returns the multistatus and the address that
    /// answered.
    pub(crate) async fn propfind(
        &self,
        url: &str,
        depth: &str,
        props: &str,
    ) -> Result<(Vec<Resp>, String), Failure> {
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="{CALDAV}" xmlns:cs="{CS}" xmlns:a="{APPLE}"><d:prop>{props}</d:prop></d:propfind>"#
        );
        let mut at = url.to_owned();
        for _ in 0..5 {
            let res = self
                .request(
                    "PROPFIND",
                    &at,
                    Some(depth),
                    Some(("application/xml; charset=utf-8", body.clone())),
                    &[],
                )
                .await?;
            if (300..400).contains(&res.status) {
                let next = res.header("location").ok_or(Failure::Protocol)?;
                at = join(&at, &next).ok_or(Failure::Protocol)?;
                continue;
            }
            if res.status != 207 {
                return Err(match res.status {
                    403 => Failure::AuthFailed,
                    404 | 405 => Failure::NotCalendar,
                    // It is there, and cannot answer for now.
                    429 | 500..=599 => Failure::Unreachable,
                    _ => Failure::Protocol,
                });
            }
            return Ok((multistatus(&res.text())?, at));
        }
        Err(Failure::Protocol)
    }
}

/// `href` (absolute, or a path) against `base`. The password goes with every request, so an
/// address on another origin (iCloud moves people to their own server) must use HTTPS.
pub(crate) fn join(base: &str, href: &str) -> Option<String> {
    let b = Url::parse(base).ok()?;
    let u = b.join(href.trim()).ok()?;
    if u.origin() != b.origin() && u.scheme() != "https" {
        return None;
    }
    Some(u.into())
}

/// One `response` of a multistatus: what its successful propstats hold.
#[derive(Debug, Default, Clone)]
pub(crate) struct Resp {
    pub href: String,
    /// The response's own status (a removed member in sync-collection: 404).
    pub status: Option<u16>,
    /// Property (local name) → text.
    pub text: HashMap<String, String>,
    /// Property → the hrefs inside it.
    pub hrefs: HashMap<String, Vec<String>>,
    /// Property → the local names of every element inside it (resourcetype, privileges).
    pub inner: HashMap<String, HashSet<String>>,
    /// `supported-calendar-component-set` names.
    pub comps: Vec<String>,
    /// Top-level `sync-token` of the multistatus (on the first response only).
    pub sync_token: Option<String>,
    /// The request was cut short (507 on the request-URI).
    pub truncated: bool,
}

fn status_code(s: &str) -> Option<u16> {
    s.split_whitespace().nth(1)?.parse().ok()
}

pub(crate) fn multistatus(xml: &str) -> Result<Vec<Resp>, Failure> {
    let opts = roxmltree::ParsingOptions {
        allow_dtd: false,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(xml, opts).map_err(|_| Failure::Protocol)?;
    let root = doc.root_element();
    if !root.has_tag_name((DAV, "multistatus")) {
        return Err(Failure::Protocol);
    }
    let mut out = Vec::new();
    for r in root.children().filter(|n| n.has_tag_name((DAV, "response"))) {
        let mut resp = Resp::default();
        for c in r.children().filter(roxmltree::Node::is_element) {
            match c.tag_name().name() {
                "href" if c.tag_name().namespace() == Some(DAV) => {
                    resp.href = c.text().unwrap_or_default().trim().to_owned();
                }
                "status" => resp.status = status_code(c.text().unwrap_or_default()),
                "propstat" => {
                    let ok = c
                        .children()
                        .find(|n| n.has_tag_name((DAV, "status")))
                        .and_then(|n| status_code(n.text().unwrap_or_default()))
                        .is_some_and(|s| (200..300).contains(&s));
                    if !ok {
                        continue;
                    }
                    for prop in c.children().filter(|n| n.has_tag_name((DAV, "prop"))) {
                        for p in prop.children().filter(roxmltree::Node::is_element) {
                            let name = p.tag_name().name().to_owned();
                            let text: String = p
                                .descendants()
                                .filter(roxmltree::Node::is_text)
                                .filter_map(|t| t.text())
                                .collect();
                            resp.text.insert(name.clone(), text.trim().to_owned());
                            let hrefs: Vec<String> = p
                                .descendants()
                                .filter(|n| n.has_tag_name((DAV, "href")))
                                .filter_map(|n| n.text())
                                .map(|t| t.trim().to_owned())
                                .collect();
                            resp.hrefs.insert(name.clone(), hrefs);
                            let inner: HashSet<String> = p
                                .descendants()
                                .skip(1)
                                .filter(roxmltree::Node::is_element)
                                .map(|n| n.tag_name().name().to_owned())
                                .collect();
                            resp.inner.insert(name.clone(), inner);
                            if name == "supported-calendar-component-set" {
                                resp.comps = p
                                    .children()
                                    .filter(|n| n.has_tag_name((CALDAV, "comp")))
                                    .filter_map(|n| n.attribute("name"))
                                    .map(str::to_ascii_uppercase)
                                    .collect();
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if resp.status == Some(507) {
            resp.truncated = true;
        }
        out.push(resp);
    }
    let token = root
        .children()
        .find(|n| n.has_tag_name((DAV, "sync-token")))
        .and_then(|n| n.text())
        .map(|t| t.trim().to_owned());
    if let Some(first) = out.first_mut() {
        first.sync_token = token;
    } else if let Some(t) = token {
        out.push(Resp {
            sync_token: Some(t),
            ..Resp::default()
        });
    }
    Ok(out)
}

fn is_calendar(r: &Resp) -> bool {
    r.inner
        .get("resourcetype")
        .is_some_and(|t| t.contains("calendar"))
}

fn calendar_of(r: &Resp, url: String) -> Option<RemoteCalendar> {
    if !is_calendar(r) || !(r.comps.is_empty() || r.comps.iter().any(|c| c == "VEVENT")) {
        return None;
    }
    let privileges = r.inner.get("current-user-privilege-set");
    // Without the property, a server is taken as writable: a refused write says so.
    let writable = privileges.is_none_or(|p| {
        p.contains("write") || p.contains("write-content") || p.contains("all") || p.contains("bind")
    });
    let name = r
        .text
        .get("displayname")
        .filter(|n| !n.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            url.trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("Calendar")
                .to_owned()
        });
    let time_zone = r.text.get("calendar-timezone").and_then(|tz| {
        ical::parse(tz)
            .ok()?
            .first()?
            .children
            .iter()
            .find(|c| c.name == "VTIMEZONE")?
            .prop("TZID")
            .and_then(|p| ical::zone(&p.value))
            .map(|(n, _)| n)
    });
    Some(RemoteCalendar {
        remote_id: url,
        name,
        color: r.text.get("calendar-color").cloned(),
        writable,
        time_zone,
        primary: false,
    })
}

const CALENDAR_PROPS: &str = "<d:resourcetype/><d:displayname/><a:calendar-color/><c:supported-calendar-component-set/><d:current-user-privilege-set/><c:calendar-timezone/>";

/// Finds the person's calendars from an address (the server, the principal, the home or a
/// calendar itself). The first one is marked as the main one.
pub async fn discover(conn: &Conn<'_>, url: &str) -> Result<Vec<RemoteCalendar>, Failure> {
    let mut tries = vec![url.to_owned()];
    if let Ok(u) = Url::parse(url)
        && (u.path() == "/" || u.path().is_empty())
    {
        tries.push(format!("{}/.well-known/caldav", u.origin().ascii_serialization()));
    }
    let mut last = Failure::NotCalendar;
    for start in tries {
        match discover_from(conn, &start).await {
            Ok(c) if !c.is_empty() => return Ok(c),
            Ok(_) => last = Failure::NotCalendar,
            Err(Failure::AuthFailed) => return Err(Failure::AuthFailed),
            Err(f) => last = f,
        }
    }
    Err(last)
}

async fn discover_from(conn: &Conn<'_>, url: &str) -> Result<Vec<RemoteCalendar>, Failure> {
    let (found, at) = conn
        .propfind(
            url,
            "0",
            &format!("<d:current-user-principal/><c:calendar-home-set/>{CALENDAR_PROPS}"),
        )
        .await?;
    let me = found.into_iter().next().ok_or(Failure::Protocol)?;
    // The address is a calendar.
    if let Some(c) = calendar_of(&me, at.clone()) {
        return Ok(vec![RemoteCalendar { primary: true, ..c }]);
    }
    let home = match me.hrefs.get("calendar-home-set").and_then(|h| h.first()) {
        Some(h) => join(&at, h),
        None => {
            let principal = me
                .hrefs
                .get("current-user-principal")
                .and_then(|h| h.first())
                .and_then(|h| join(&at, h));
            match principal {
                Some(p) => {
                    let (found, pat) = conn.propfind(&p, "0", "<c:calendar-home-set/>").await?;
                    found
                        .first()
                        .and_then(|r| r.hrefs.get("calendar-home-set"))
                        .and_then(|h| h.first())
                        .and_then(|h| join(&pat, h))
                }
                // No principal: the address may be a home already.
                None => Some(at.clone()),
            }
        }
    }
    .ok_or(Failure::NotCalendar)?;
    let (found, hat) = conn.propfind(&home, "1", CALENDAR_PROPS).await?;
    let mut out: Vec<RemoteCalendar> = found
        .iter()
        .filter_map(|r| calendar_of(r, join(&hat, &r.href)?))
        .take(crate::MAX_CALENDARS)
        .collect();
    if let Some(first) = out.first_mut() {
        first.primary = true;
    }
    Ok(out)
}

/// The collection's sync token (RFC 6578) and CTag (CalendarServer), when it has them.
pub async fn tokens(conn: &Conn<'_>, calendar: &str) -> Result<(Option<String>, Option<String>), Failure> {
    let (found, _) = conn
        .propfind(calendar, "0", "<d:sync-token/><cs:getctag/>")
        .await?;
    let r = found.into_iter().next().unwrap_or_default();
    let pick = |k: &str| r.text.get(k).filter(|v| !v.is_empty()).cloned();
    Ok((pick("sync-token"), pick("getctag")))
}

/// Every event resource of a calendar and its ETag.
pub async fn etags(conn: &Conn<'_>, calendar: &str) -> Result<HashMap<String, Option<String>>, Failure> {
    let (found, at) = conn
        .propfind(calendar, "1", "<d:getetag/><d:resourcetype/>")
        .await?;
    let mut out = HashMap::new();
    for r in found {
        if r.inner
            .get("resourcetype")
            .is_some_and(|t| t.contains("collection"))
        {
            continue;
        }
        let Some(url) = join(&at, &r.href) else { continue };
        if url.trim_end_matches('/') == at.trim_end_matches('/') {
            continue;
        }
        out.insert(url, r.text.get("getetag").cloned());
        if out.len() > MAX_RESOURCES {
            return Err(Failure::TooLarge);
        }
    }
    Ok(out)
}

/// What `sync-collection` reports since a token.
pub struct Changes {
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub token: Option<String>,
    /// The server cut the answer: ask again from `token`.
    pub more: bool,
}

/// `Ok(None)`: the server no longer accepts the token (a full sync is needed).
pub async fn changes(conn: &Conn<'_>, calendar: &str, token: &str) -> Result<Option<Changes>, Failure> {
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><d:sync-collection xmlns:d="DAV:"><d:sync-token>{}</d:sync-token><d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>"#,
        xml_escape(token)
    );
    let res = conn
        .request(
            "REPORT",
            calendar,
            Some("0"),
            Some(("application/xml; charset=utf-8", body)),
            &[],
        )
        .await?;
    // RFC 6578 §3.2: an unknown token fails the `DAV:valid-sync-token` precondition (403 or 409;
    // some servers answer 400). A full sync follows.
    if matches!(res.status, 403 | 409) || (res.status == 400 && res.text().contains("valid-sync-token")) {
        return Ok(None);
    }
    if res.status != 207 {
        return Err(Failure::Protocol);
    }
    let found = multistatus(&res.text())?;
    let mut c = Changes {
        changed: Vec::new(),
        removed: Vec::new(),
        token: found.first().and_then(|r| r.sync_token.clone()),
        more: false,
    };
    for r in &found {
        if r.href.is_empty() {
            continue;
        }
        if r.truncated {
            c.more = true;
            continue;
        }
        let Some(url) = join(calendar, &r.href) else {
            continue;
        };
        if url.trim_end_matches('/') == calendar.trim_end_matches('/') {
            continue;
        }
        if r.status == Some(404) {
            c.removed.push(url);
        } else {
            c.changed.push(url);
        }
    }
    Ok(Some(c))
}

pub(crate) fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The events of the resources `urls` (absolute), read in batches.
pub async fn fetch(
    conn: &Conn<'_>,
    calendar: &str,
    urls: &[String],
    zone: &TimeZone,
) -> Result<Vec<RemoteEvent>, Failure> {
    let mut out = Vec::new();
    for batch in urls.chunks(MULTIGET_BATCH) {
        let hrefs: String = batch
            .iter()
            .filter_map(|u| Url::parse(u).ok())
            .map(|u| format!("<d:href>{}</d:href>", xml_escape(u.path())))
            .collect();
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><c:calendar-multiget xmlns:d="DAV:" xmlns:c="{CALDAV}"><d:prop><d:getetag/><c:calendar-data/></d:prop>{hrefs}</c:calendar-multiget>"#
        );
        let res = conn
            .request(
                "REPORT",
                calendar,
                Some("1"),
                Some(("application/xml; charset=utf-8", body)),
                &[],
            )
            .await?;
        if res.status != 207 {
            return Err(Failure::Protocol);
        }
        for r in multistatus(&res.text())? {
            let (Some(data), Some(url)) = (r.text.get("calendar-data"), join(calendar, &r.href)) else {
                continue;
            };
            let Ok(cals) = ical::parse(data) else { continue };
            for cal in cals.iter().filter(|c| c.name == "VCALENDAR") {
                for mut e in ical::events(cal, &url, Some(data), zone) {
                    e.etag = r.text.get("getetag").cloned();
                    out.push(e);
                }
            }
        }
    }
    Ok(out)
}

/// Writes a resource: a new one (`etag` None: refused if it exists) or a change of the one with
/// that ETag (refused if someone changed it since). Returns its new ETag when the server says.
pub async fn put(
    conn: &Conn<'_>,
    url: &str,
    ics: String,
    etag: Option<&str>,
) -> Result<Option<String>, Failure> {
    let cond = match etag {
        Some(e) => ("if-match", e.to_owned()),
        None => ("if-none-match", "*".to_owned()),
    };
    let res = conn
        .request(
            "PUT",
            url,
            None,
            Some(("text/calendar; charset=utf-8", ics)),
            &[cond],
        )
        .await?;
    match res.status {
        200..=299 => Ok(res.header("etag")),
        412 if etag.is_none() => Err(Failure::Refused),
        403 | 405 | 409 | 412 => Err(Failure::Refused),
        413 => Err(Failure::TooLarge),
        _ => Err(Failure::Protocol),
    }
}

/// Reads one resource back (its events and ETag).
pub async fn get(conn: &Conn<'_>, url: &str, zone: &TimeZone) -> Result<Vec<RemoteEvent>, Failure> {
    let res = conn.request("GET", url, None, None, &[]).await?;
    if !res.ok() {
        return Err(if res.status == 404 {
            Failure::Refused
        } else {
            Failure::Protocol
        });
    }
    let text = res.text();
    let etag = res.header("etag");
    let cals = ical::parse(&text).map_err(|_| Failure::Protocol)?;
    let mut out = Vec::new();
    for cal in cals.iter().filter(|c| c.name == "VCALENDAR") {
        for mut e in ical::events(cal, url, Some(&text), zone) {
            e.etag = etag.clone();
            out.push(e);
        }
    }
    Ok(out)
}

pub async fn delete(conn: &Conn<'_>, url: &str, etag: Option<&str>) -> Result<(), Failure> {
    let extra: Vec<(&'static str, String)> = etag.map(|e| ("if-match", e.to_owned())).into_iter().collect();
    let res = conn.request("DELETE", url, None, None, &extra).await?;
    match res.status {
        200..=299 | 404 => Ok(()),
        _ => Err(Failure::Refused),
    }
}

/// The address of a new resource in a calendar.
pub fn resource_url(calendar: &str, uid: &str) -> Option<String> {
    let safe: String = uid
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let base = if calendar.ends_with('/') {
        calendar.to_owned()
    } else {
        format!("{calendar}/")
    };
    join(&base, &format!("{safe}.ics"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn multistatus_answers_are_read() {
        let xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/">
 <d:response><d:href>/dav/calendars/ada/work/</d:href>
  <d:propstat><d:prop>
   <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
   <d:displayname>Work</d:displayname><a:calendar-color>#3366FFFF</a:calendar-color>
   <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
   <d:current-user-privilege-set><d:privilege><d:read/></d:privilege></d:current-user-privilege-set>
  </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><c:calendar-timezone/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
 </d:response>
 <d:response><d:href>/dav/calendars/ada/gone.ics</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>
 <d:sync-token>http://example.org/sync/42</d:sync-token>
</d:multistatus>"#;
        let r = multistatus(xml).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].sync_token.as_deref(), Some("http://example.org/sync/42"));
        assert_eq!(r[1].status, Some(404));
        let c = calendar_of(&r[0], "https://dav.example.org/dav/calendars/ada/work/".into()).unwrap();
        assert_eq!(c.name, "Work");
        assert!(!c.writable, "read privilege only");
        assert!(
            !r[0].text.contains_key("calendar-timezone"),
            "a 404 propstat is ignored"
        );
        assert!(multistatus("<!DOCTYPE x [<!ENTITY a 'b'>]><d:multistatus xmlns:d=\"DAV:\"/>").is_err());
    }

    #[test]
    fn resources_and_addresses() {
        assert_eq!(
            resource_url("https://dav.example.org/cal/work", "a b@c").unwrap(),
            "https://dav.example.org/cal/work/a_b_c.ics"
        );
        assert_eq!(
            join("https://p01-caldav.icloud.com/123/principal/", "/123/calendars/").unwrap(),
            "https://p01-caldav.icloud.com/123/calendars/"
        );
        // iCloud sends people to their own server: allowed over HTTPS only.
        assert_eq!(
            join("https://caldav.icloud.com/", "https://p01-caldav.icloud.com/123/").unwrap(),
            "https://p01-caldav.icloud.com/123/"
        );
        assert_eq!(join("http://10.0.0.5:5232/dav/", "http://evil.example/x"), None);
        assert_eq!(
            join("http://10.0.0.5:5232/dav/", "/dav/ada/").unwrap(),
            "http://10.0.0.5:5232/dav/ada/"
        );
    }
}
