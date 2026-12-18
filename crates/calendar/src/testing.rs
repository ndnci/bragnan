//! Stand-in calendar services for tests (feature `testing`), on one loopback port:
//!
//! - Google Calendar API v3 under `/calendar/v3` (calendar list, events with sync tokens and
//!   pages, insert with a client id, patch, delete, `410 Gone` for a forgotten token);
//! - Microsoft Graph under `/v1.0` (calendars, calendar view delta with next and delta links,
//!   `@removed`, create with `transactionId`, patch, delete);
//! - a CalDAV server under `/dav` (well-known redirect, principal, home, two calendars of which
//!   one read only, PROPFIND, sync-collection, calendar-multiget, conditional PUT, DELETE);
//! - an ICS feed at `/feeds/<token>.ics` with ETags.
//!
//! Google and Graph accept the bearer tokens `accepts` approves (a `FakeAuth`); CalDAV accepts
//! [`CALDAV_USER`] / [`CALDAV_PASSWORD`]. Never use it outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

pub const CALDAV_USER: &str = "ada";
pub const CALDAV_PASSWORD: &str = "app-password-1";
pub const FEED_TOKEN: &str = "s3cr3t-feed-token";

type Accepts = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Default)]
struct Google {
    /// calendar id → events (id → (event, change number)).
    events: BTreeMap<String, BTreeMap<String, (Value, u64)>>,
    /// Sync tokens below this are forgotten (410).
    forgotten_below: u64,
}

#[derive(Default)]
struct Graph {
    events: BTreeMap<String, BTreeMap<String, (Value, u64, bool)>>,
    transactions: BTreeMap<String, String>,
}

#[derive(Default)]
struct Dav {
    /// href → (calendar text, etag, change number, deleted).
    resources: BTreeMap<String, (String, String, u64, bool)>,
}

#[derive(Default)]
struct Shared {
    seq: u64,
    google: Google,
    graph: Graph,
    dav: Dav,
    feed: String,
    log: Vec<String>,
}

#[derive(Clone)]
pub struct Standin {
    /// `http://127.0.0.1:<port>`.
    pub url: String,
    shared: Arc<Mutex<Shared>>,
}

pub const GOOGLE_PRIMARY: &str = "ada@example.org";
pub const GOOGLE_SHARED: &str = "team@group.calendar.google.com";
pub const GRAPH_CALENDAR: &str = "AAMkCal1";
pub const DAV_WORK: &str = "/dav/calendars/ada/work/";
pub const DAV_HOLIDAYS: &str = "/dav/calendars/ada/holidays/";

impl Standin {
    fn next(&self) -> u64 {
        let mut s = self.shared.lock().unwrap();
        s.seq += 1;
        s.seq
    }

    /// Requests seen (`METHOD path`), for assertions.
    pub fn log(&self) -> Vec<String> {
        self.shared.lock().unwrap().log.clone()
    }

    /// Adds or replaces a Google event (as the API would return it).
    pub fn google_put(&self, calendar: &str, event: Value) {
        let n = self.next();
        let id = event["id"].as_str().unwrap().to_owned();
        let mut s = self.shared.lock().unwrap();
        s.google
            .events
            .entry(calendar.into())
            .or_default()
            .insert(id, (event, n));
    }

    pub fn google_delete(&self, calendar: &str, id: &str) {
        let n = self.next();
        let mut s = self.shared.lock().unwrap();
        if let Some((e, at)) = s.google.events.get_mut(calendar).and_then(|c| c.get_mut(id)) {
            e["status"] = json!("cancelled");
            *at = n;
        }
    }

    /// Forgets every sync token given so far (the next incremental read gets 410).
    pub fn google_forget_tokens(&self) {
        let mut s = self.shared.lock().unwrap();
        s.google.forgotten_below = s.seq + 1;
    }

    pub fn google_event(&self, calendar: &str, id: &str) -> Option<Value> {
        let s = self.shared.lock().unwrap();
        s.google.events.get(calendar)?.get(id).map(|(e, _)| e.clone())
    }

    pub fn graph_put(&self, calendar: &str, event: Value) {
        let n = self.next();
        let id = event["id"].as_str().unwrap().to_owned();
        let mut s = self.shared.lock().unwrap();
        s.graph
            .events
            .entry(calendar.into())
            .or_default()
            .insert(id, (event, n, false));
    }

    pub fn graph_delete(&self, id: &str) {
        let n = self.next();
        let mut s = self.shared.lock().unwrap();
        for cal in s.graph.events.values_mut() {
            if let Some(e) = cal.get_mut(id) {
                e.1 = n;
                e.2 = true;
            }
        }
    }

    pub fn graph_event(&self, id: &str) -> Option<Value> {
        let s = self.shared.lock().unwrap();
        s.graph
            .events
            .values()
            .find_map(|c| c.get(id).filter(|e| !e.2).map(|e| e.0.clone()))
    }

    /// Adds or replaces a CalDAV resource (`href` under a calendar).
    pub fn dav_put(&self, href: &str, ics: &str) {
        let n = self.next();
        let mut s = self.shared.lock().unwrap();
        s.dav
            .resources
            .insert(href.into(), (ics.into(), format!("\"e{n}\""), n, false));
    }

    pub fn dav_delete(&self, href: &str) {
        let n = self.next();
        let mut s = self.shared.lock().unwrap();
        if let Some(r) = s.dav.resources.get_mut(href) {
            r.2 = n;
            r.3 = true;
        }
    }

    pub fn dav_resource(&self, href: &str) -> Option<String> {
        let s = self.shared.lock().unwrap();
        s.dav.resources.get(href).filter(|r| !r.3).map(|r| r.0.clone())
    }

    pub fn set_feed(&self, ics: &str) {
        self.shared.lock().unwrap().feed = ics.into();
    }

    pub fn feed_url(&self) -> String {
        format!("{}/feeds/{FEED_TOKEN}.ics", self.url)
    }
}

/// Starts the stand-in; `accepts` checks Google and Graph bearer tokens.
pub async fn start(accepts: Accepts) -> Standin {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let shared = Arc::new(Mutex::new(Shared::default()));
    let standin = Standin {
        url: url.clone(),
        shared: shared.clone(),
    };
    let app = Router::new()
        .fallback(handle)
        .with_state((standin.clone(), accepts));
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    standin
}

type St = (Standin, Accepts);

fn json_res(status: StatusCode, v: Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        v.to_string(),
    )
        .into_response()
}

fn bearer_ok(h: &HeaderMap, accepts: &Accepts) -> bool {
    h.get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| accepts(t))
}

fn query(uri: &Uri) -> BTreeMap<String, String> {
    url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
        .into_owned()
        .collect()
}

fn decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

async fn handle(
    State((st, accepts)): State<St>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().to_owned();
    st.shared.lock().unwrap().log.push(format!("{method} {path}"));
    if path.starts_with("/calendar/v3/") {
        if !bearer_ok(&headers, &accepts) {
            return json_res(StatusCode::UNAUTHORIZED, json!({"error": {"code": 401}}));
        }
        return google(&st, &method, &uri, &body);
    }
    if path.starts_with("/v1.0/") {
        if !bearer_ok(&headers, &accepts) {
            return json_res(
                StatusCode::UNAUTHORIZED,
                json!({"error": {"code": "InvalidAuthenticationToken"}}),
            );
        }
        return graph(&st, &method, &uri, &body);
    }
    if path.starts_with("/feeds/") {
        if path != format!("/feeds/{FEED_TOKEN}.ics") {
            return StatusCode::NOT_FOUND.into_response();
        }
        let feed = st.shared.lock().unwrap().feed.clone();
        let etag = format!("\"f{}\"", feed.len());
        if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str()) {
            return StatusCode::NOT_MODIFIED.into_response();
        }
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/calendar"),
                (header::ETAG, etag.as_str()),
            ],
            feed,
        )
            .into_response();
    }
    if path == "/.well-known/caldav" {
        return (StatusCode::MOVED_PERMANENTLY, [(header::LOCATION, "/dav/")]).into_response();
    }
    if path.starts_with("/dav") {
        let expected = format!(
            "Basic {}",
            base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                format!("{CALDAV_USER}:{CALDAV_PASSWORD}")
            )
        );
        if headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) != Some(expected.as_str()) {
            return (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Basic realm=\"dav\"")],
            )
                .into_response();
        }
        return dav(&st, &method, &path, &headers, &body);
    }
    StatusCode::NOT_FOUND.into_response()
}

// ---- Google -------------------------------------------------------------------------------

fn google(st: &Standin, method: &Method, uri: &Uri, body: &Bytes) -> Response {
    let path = uri.path().trim_start_matches("/calendar/v3");
    let q = query(uri);
    if path == "/users/me/calendarList" {
        return json_res(
            StatusCode::OK,
            json!({ "items": [
                { "id": GOOGLE_PRIMARY, "summary": "Ada", "accessRole": "owner", "primary": true,
                  "backgroundColor": "#9fe1e7", "timeZone": "Europe/Paris" },
                { "id": GOOGLE_SHARED, "summary": "Team", "accessRole": "reader", "timeZone": "UTC" }
            ]}),
        );
    }
    let parts: Vec<String> = path.trim_start_matches('/').split('/').map(decode).collect();
    // calendars/{cal}/events[/{id}]
    if parts.len() < 3 || parts[0] != "calendars" || parts[2] != "events" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let cal = parts[1].clone();
    let id = parts.get(3).cloned();
    match (method.as_str(), id) {
        ("GET", None) => {
            let s = st.shared.lock().unwrap();
            let since = match q.get("syncToken") {
                Some(t) => {
                    let n: u64 = t.trim_start_matches('s').parse().unwrap_or(0);
                    if n < s.google.forgotten_below {
                        return json_res(StatusCode::GONE, json!({"error": {"code": 410}}));
                    }
                    Some(n)
                }
                None => None,
            };
            let all: Vec<Value> = s
                .google
                .events
                .get(&cal)
                .into_iter()
                .flatten()
                .filter(|(_, (_, at))| since.is_none_or(|n| *at > n))
                .map(|(_, (e, _))| e.clone())
                .collect();
            // Pages of two, to exercise paging.
            let start: usize = q.get("pageToken").and_then(|p| p.parse().ok()).unwrap_or(0);
            let page: Vec<Value> = all.iter().skip(start).take(2).cloned().collect();
            let mut out = json!({ "items": page, "timeZone": "Europe/Paris" });
            if start + 2 < all.len() {
                out["nextPageToken"] = json!((start + 2).to_string());
            } else {
                out["nextSyncToken"] = json!(format!("s{}", s.seq));
            }
            json_res(StatusCode::OK, out)
        }
        ("GET", Some(id)) => match st.google_event(&cal, &id) {
            Some(e) => json_res(StatusCode::OK, e),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        ("POST", None) => {
            if cal == GOOGLE_SHARED {
                return json_res(StatusCode::FORBIDDEN, json!({"error": {"code": 403}}));
            }
            let mut e: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
            let id = e["id"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("g{}", st.next()));
            if st.google_event(&cal, &id).is_some() {
                return json_res(StatusCode::CONFLICT, json!({"error": {"code": 409}}));
            }
            e["id"] = json!(id);
            e["status"] = json!("confirmed");
            e["iCalUID"] = json!(format!("{id}@google.com"));
            e["etag"] = json!(format!("\"{id}\""));
            st.google_put(&cal, e.clone());
            json_res(StatusCode::OK, e)
        }
        ("PATCH", Some(id)) => {
            let Some(mut e) = st.google_event(&cal, &id) else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let patch: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
            for (k, v) in patch.as_object().into_iter().flatten() {
                e[k] = v.clone();
            }
            st.google_put(&cal, e.clone());
            json_res(StatusCode::OK, e)
        }
        ("DELETE", Some(id)) => {
            if st.google_event(&cal, &id).is_none() {
                return StatusCode::GONE.into_response();
            }
            st.google_delete(&cal, &id);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

// ---- Graph --------------------------------------------------------------------------------

fn graph(st: &Standin, method: &Method, uri: &Uri, body: &Bytes) -> Response {
    let path = uri.path().trim_start_matches("/v1.0");
    let q = query(uri);
    if path == "/me/calendars" {
        return json_res(
            StatusCode::OK,
            json!({ "value": [
                { "id": GRAPH_CALENDAR, "name": "Calendar", "hexColor": "#ff8c00", "canEdit": true, "isDefaultCalendar": true }
            ]}),
        );
    }
    let parts: Vec<String> = path.trim_start_matches('/').split('/').map(decode).collect();
    // me/calendars/{id}/calendarView/delta
    if parts.len() == 5
        && parts[0] == "me"
        && parts[1] == "calendars"
        && parts[3] == "calendarView"
        && parts[4] == "delta"
    {
        let cal = parts[2].clone();
        let s = st.shared.lock().unwrap();
        let (since, skip): (u64, usize) = if let Some(t) = q.get("$deltatoken") {
            (t.parse().unwrap_or(0), 0)
        } else if let Some(t) = q.get("$skiptoken") {
            let (a, b) = t.split_once('-').unwrap_or(("0", "0"));
            (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
        } else {
            if !q.contains_key("startDateTime") || !q.contains_key("endDateTime") {
                return json_res(
                    StatusCode::BAD_REQUEST,
                    json!({"error": {"code": "ErrorInvalidParameter"}}),
                );
            }
            (0, 0)
        };
        let all: Vec<Value> = s
            .graph
            .events
            .get(&cal)
            .into_iter()
            .flatten()
            .filter(|(_, (_, at, removed))| *at > since && !(since == 0 && *removed))
            .map(|(id, (e, _, removed))| {
                if *removed {
                    json!({ "id": id, "@removed": { "reason": "deleted" } })
                } else {
                    e.clone()
                }
            })
            .collect();
        let page: Vec<Value> = all.iter().skip(skip).take(2).cloned().collect();
        let base = format!("{}/v1.0/me/calendars/{}/calendarView/delta", st.url, cal);
        let mut out = json!({ "value": page });
        if skip + 2 < all.len() {
            out["@odata.nextLink"] = json!(format!("{base}?$skiptoken={since}-{}", skip + 2));
        } else {
            out["@odata.deltaLink"] = json!(format!("{base}?$deltatoken={}", s.seq));
        }
        return json_res(StatusCode::OK, out);
    }
    // me/calendars/{id}/events
    if parts.len() == 4 && parts[1] == "calendars" && parts[3] == "events" && method == Method::POST {
        let cal = parts[2].clone();
        let mut e: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
        if let Some(t) = e["transactionId"].as_str() {
            let known = st.shared.lock().unwrap().graph.transactions.get(t).cloned();
            if let Some(id) = known
                && let Some(ev) = st.graph_event(&id)
            {
                return json_res(StatusCode::CREATED, ev);
            }
        }
        let id = format!("AAMk{}", st.next());
        e["id"] = json!(id);
        e["bodyPreview"] = e["body"]["content"].clone();
        e["@odata.etag"] = json!(format!("W/\"{id}\""));
        if let Some(t) = e["transactionId"].as_str() {
            st.shared
                .lock()
                .unwrap()
                .graph
                .transactions
                .insert(t.to_owned(), id.clone());
        }
        st.graph_put(&cal, e.clone());
        return json_res(StatusCode::CREATED, e);
    }
    // me/events/{id}
    if parts.len() == 3 && parts[1] == "events" {
        let id = parts[2].clone();
        let cal = {
            let s = st.shared.lock().unwrap();
            s.graph
                .events
                .iter()
                .find(|(_, evs)| evs.get(&id).is_some_and(|e| !e.2))
                .map(|(c, _)| c.clone())
        };
        let Some(cal) = cal else {
            return StatusCode::NOT_FOUND.into_response();
        };
        return match method.as_str() {
            "PATCH" => {
                let mut e = st.graph_event(&id).unwrap();
                let patch: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
                for (k, v) in patch.as_object().into_iter().flatten() {
                    e[k] = v.clone();
                }
                e["bodyPreview"] = e["body"]["content"].clone();
                st.graph_put(&cal, e.clone());
                json_res(StatusCode::OK, e)
            }
            "DELETE" => {
                st.graph_delete(&id);
                StatusCode::NO_CONTENT.into_response()
            }
            _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
        };
    }
    StatusCode::NOT_FOUND.into_response()
}

// ---- CalDAV -------------------------------------------------------------------------------

fn multistatus(inner: &str, token: Option<u64>) -> Response {
    let token = token
        .map(|t| format!("<d:sync-token>urn:standin:sync:{t}</d:sync-token>"))
        .unwrap_or_default();
    (
        StatusCode::MULTI_STATUS,
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:a="http://apple.com/ns/ical/">{inner}{token}</d:multistatus>"#
        ),
    )
        .into_response()
}

fn ok_prop(href: &str, props: &str) -> String {
    format!(
        "<d:response><d:href>{href}</d:href><d:propstat><d:prop>{props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
    )
}

fn calendar_props(st: &Standin, href: &str) -> String {
    let (name, color, privilege) = if href == DAV_WORK {
        (
            "Work",
            "#3366FFFF",
            "<d:privilege><d:read/></d:privilege><d:privilege><d:write/></d:privilege>",
        )
    } else {
        ("Holidays", "#22AA44FF", "<d:privilege><d:read/></d:privilege>")
    };
    let seq = st.shared.lock().unwrap().seq;
    format!(
        "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype><d:displayname>{name}</d:displayname>\
         <a:calendar-color>{color}</a:calendar-color><c:supported-calendar-component-set><c:comp name=\"VEVENT\"/></c:supported-calendar-component-set>\
         <d:current-user-privilege-set>{privilege}</d:current-user-privilege-set>\
         <d:sync-token>urn:standin:sync:{seq}</d:sync-token><cs:getctag>{seq}</cs:getctag>"
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn dav(st: &Standin, method: &Method, path: &str, headers: &HeaderMap, body: &Bytes) -> Response {
    let body_text = String::from_utf8_lossy(body).into_owned();
    let calendars = [DAV_WORK, DAV_HOLIDAYS];
    let calendar_of = |p: &str| {
        calendars
            .iter()
            .find(|c| p.starts_with(**c) && p.len() > c.len())
            .copied()
    };
    match method.as_str() {
        "PROPFIND" => {
            let depth = headers.get("depth").and_then(|v| v.to_str().ok()).unwrap_or("0");
            match path {
                "/dav/" | "/dav" => multistatus(
                    &ok_prop(
                        path,
                        "<d:current-user-principal><d:href>/dav/principals/ada/</d:href></d:current-user-principal>",
                    ),
                    None,
                ),
                "/dav/principals/ada/" => multistatus(
                    &ok_prop(
                        path,
                        "<c:calendar-home-set><d:href>/dav/calendars/ada/</d:href></c:calendar-home-set>",
                    ),
                    None,
                ),
                "/dav/calendars/ada/" => {
                    let mut inner = ok_prop(path, "<d:resourcetype><d:collection/></d:resourcetype>");
                    if depth == "1" {
                        for c in calendars {
                            inner.push_str(&ok_prop(c, &calendar_props(st, c)));
                        }
                    }
                    multistatus(&inner, None)
                }
                p if calendars.contains(&p) => {
                    let mut inner = ok_prop(p, &calendar_props(st, p));
                    if depth == "1" {
                        let s = st.shared.lock().unwrap();
                        for (href, (_, etag, _, deleted)) in s.dav.resources.iter() {
                            if !deleted && href.starts_with(p) {
                                inner.push_str(&ok_prop(
                                    href,
                                    &format!("<d:getetag>{etag}</d:getetag><d:resourcetype/>"),
                                ));
                            }
                        }
                    }
                    multistatus(&inner, None)
                }
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        }
        "REPORT" if calendars.contains(&path) => {
            let s = st.shared.lock().unwrap();
            if body_text.contains("sync-collection") {
                let token = body_text
                    .split("<d:sync-token>")
                    .nth(1)
                    .and_then(|r| r.split("</d:sync-token>").next())
                    .unwrap_or("");
                let Some(since) = token
                    .strip_prefix("urn:standin:sync:")
                    .and_then(|n| n.parse::<u64>().ok())
                else {
                    return (
                        StatusCode::FORBIDDEN,
                        "<d:error xmlns:d=\"DAV:\"><d:valid-sync-token/></d:error>",
                    )
                        .into_response();
                };
                let mut inner = String::new();
                for (href, (_, etag, at, deleted)) in s.dav.resources.iter() {
                    if !href.starts_with(path) || *at <= since {
                        continue;
                    }
                    if *deleted {
                        inner.push_str(&format!(
                            "<d:response><d:href>{href}</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>"
                        ));
                    } else {
                        inner.push_str(&ok_prop(href, &format!("<d:getetag>{etag}</d:getetag>")));
                    }
                }
                return multistatus(&inner, Some(s.seq));
            }
            // calendar-multiget
            let mut inner = String::new();
            for part in body_text.split("<d:href>").skip(1) {
                let href = part.split("</d:href>").next().unwrap_or("");
                if let Some((ics, etag, _, false)) = s.dav.resources.get(href) {
                    inner.push_str(&ok_prop(
                        href,
                        &format!(
                            "<d:getetag>{etag}</d:getetag><c:calendar-data>{}</c:calendar-data>",
                            xml_escape(ics)
                        ),
                    ));
                }
            }
            multistatus(&inner, None)
        }
        "PUT" => {
            let Some(cal) = calendar_of(path) else {
                return StatusCode::FORBIDDEN.into_response();
            };
            if cal == DAV_HOLIDAYS {
                return StatusCode::FORBIDDEN.into_response();
            }
            let current = st
                .shared
                .lock()
                .unwrap()
                .dav
                .resources
                .get(path)
                .filter(|r| !r.3)
                .cloned();
            let if_match = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok());
            let none_match = headers.get(header::IF_NONE_MATCH).is_some();
            match (&current, if_match, none_match) {
                (Some(_), _, true) => return StatusCode::PRECONDITION_FAILED.into_response(),
                (Some((_, etag, _, _)), Some(m), _) if m != etag => {
                    return StatusCode::PRECONDITION_FAILED.into_response();
                }
                (None, Some(_), _) => return StatusCode::PRECONDITION_FAILED.into_response(),
                _ => {}
            }
            st.dav_put(path, &body_text);
            let etag = st.shared.lock().unwrap().dav.resources[path].1.clone();
            (
                if current.is_some() {
                    StatusCode::NO_CONTENT
                } else {
                    StatusCode::CREATED
                },
                [(header::ETAG, etag)],
            )
                .into_response()
        }
        "GET" => match st.shared.lock().unwrap().dav.resources.get(path).filter(|r| !r.3) {
            Some((ics, etag, _, _)) => (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "text/calendar".to_owned()),
                    (header::ETAG, etag.clone()),
                ],
                ics.clone(),
            )
                .into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "DELETE" => {
            if calendar_of(path) == Some(DAV_HOLIDAYS) {
                return StatusCode::FORBIDDEN.into_response();
            }
            let current = st
                .shared
                .lock()
                .unwrap()
                .dav
                .resources
                .get(path)
                .filter(|r| !r.3)
                .cloned();
            let Some((_, etag, _, _)) = current else {
                return StatusCode::NOT_FOUND.into_response();
            };
            if headers
                .get(header::IF_MATCH)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|m| m != etag)
            {
                return StatusCode::PRECONDITION_FAILED.into_response();
            }
            st.dav_delete(path);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}
