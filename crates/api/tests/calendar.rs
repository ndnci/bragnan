//! Calendars (ADR-0071) through the API, against stand-in services on this computer: Google and
//! Outlook signed in through the browser (calendar scopes only), CalDAV with an app password, an
//! ICS link read only; sync (incremental, and again from the start when a token is forgotten),
//! events written at the service first, repeating events expanded, and nobody reaching another
//! person's accounts, calendars or events. Passwords, ICS links and tokens are never returned.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_calendar::testing::{self as standin, Standin};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_oauth::testing::{self as auth, FakeAuth};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

#[derive(Clone)]
struct Who {
    session: String,
    csrf: String,
}

fn who(h: &HeaderMap) -> Who {
    Who {
        session: cookie(h, "bragnan_session").unwrap(),
        csrf: cookie(h, "bragnan_csrf").unwrap(),
    }
}

struct Instance {
    app: Router,
    db: bragnan_db::Db,
    ada: Who,
    bob: Who,
}

impl Instance {
    fn req(&self, w: &Who, method: &str, uri: &str, body: Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", w.session, w.csrf),
            )
            .header("x-csrf-token", &w.csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap()
    }

    async fn ada(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let (s, _, v) = call(&self.app, self.req(&self.ada, method, uri, body)).await;
        (s, v)
    }

    async fn bob(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let (s, _, v) = call(&self.app, self.req(&self.bob, method, uri, body)).await;
        (s, v)
    }

    /// The browser coming back from the service with what it sent.
    async fn come_back(&self, query: &std::collections::HashMap<String, String>) -> String {
        let mut url = url::Url::parse("http://localhost/api/v1/oauth/callback").unwrap();
        url.query_pairs_mut().extend_pairs(query.iter());
        let uri = format!("{}?{}", url.path(), url.query().unwrap());
        let (s, h, _) = call(&self.app, self.req(&self.ada, "GET", &uri, Value::Null)).await;
        assert_eq!(s, StatusCode::SEE_OTHER);
        h[header::LOCATION].to_str().unwrap().to_owned()
    }

    async fn events(&self, from: OffsetDateTime, to: OffsetDateTime) -> Vec<Value> {
        let (s, v) = self
            .ada(
                "GET",
                &format!("/api/v1/calendar/events?from={}&to={}", rfc(from), rfc(to)),
                Value::Null,
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["occurrences"].as_array().unwrap().clone()
    }
}

fn rfc(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap().replace('+', "%2B")
}

fn iso(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap()
}

/// Two people; Google and Microsoft sign-in through `fake` when given; the calendar APIs at the
/// stand-in, which is also the only private origin calendars may use.
async fn instance(calendars: &Standin, fake: Option<&FakeAuth>) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-calendar-{}", uuid::Uuid::now_v7()));
    let issuer = fake.map(|f| f.issuer.clone());
    let api = calendars.url.clone();
    let cfg = Config::from_lookup(move |k| {
        let oauth = |suffix: &str| {
            issuer.as_ref().map(|i| match suffix {
                "id" => auth::CLIENT_ID.to_owned(),
                "secret" => auth::CLIENT_SECRET.to_owned(),
                "auth" => format!("{i}/authorize"),
                "token" => format!("{i}/token"),
                _ => format!("{i}/revoke"),
            })
        };
        match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_CALENDAR_PRIVATE" => Some(api.clone()),
            "BRAGNAN_CALENDAR_GOOGLE_API_URL" | "BRAGNAN_CALENDAR_GRAPH_API_URL" => Some(api.clone()),
            "BRAGNAN_OAUTH_GOOGLE_CLIENT_ID" | "BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID" => oauth("id"),
            "BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET" | "BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET" => oauth("secret"),
            "BRAGNAN_OAUTH_GOOGLE_AUTH_URL" | "BRAGNAN_OAUTH_MICROSOFT_AUTH_URL" => oauth("auth"),
            "BRAGNAN_OAUTH_GOOGLE_TOKEN_URL" | "BRAGNAN_OAUTH_MICROSOFT_TOKEN_URL" => oauth("token"),
            "BRAGNAN_OAUTH_GOOGLE_REVOKE_URL" | "BRAGNAN_OAUTH_MICROSOFT_REVOKE_URL" => oauth("revoke"),
            _ => None,
        }
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [7u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let public = |uri: &str, body: Value| {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "Europe/Paris" }),
        ),
    )
    .await;
    let ada = who(&h);
    let partial = Instance {
        app: app.clone(),
        db: db.clone(),
        ada: ada.clone(),
        bob: ada.clone(),
    };
    // Bob joins a workspace Ada shares with him: sharing a workspace gives no access to
    // someone's calendars.
    let (_, home) = partial
        .ada(
            "POST",
            "/api/v1/workspaces",
            json!({ "kind": "family", "name": "Home" }),
        )
        .await;
    let (_, inv) = partial
        .ada(
            "POST",
            "/api/v1/invitations",
            json!({ "email": "bob@example.test", "workspace_id": home["id"], "role": "member" }),
        )
        .await;
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    Instance {
        app,
        db,
        ada,
        bob: who(&h),
    }
}

/// Midnight UTC, `days` from today.
fn day(days: i64) -> OffsetDateTime {
    let now = OffsetDateTime::now_utc();
    now.replace_time(time::Time::MIDNIGHT) + time::Duration::days(days)
}

fn google_time(t: OffsetDateTime) -> Value {
    json!({ "dateTime": iso(t), "timeZone": "UTC" })
}

fn graph_time(t: OffsetDateTime) -> Value {
    let s = t
        .format(&time::macros::format_description!(
            "[year]-[month]-[day]T[hour]:[minute]:[second]"
        ))
        .unwrap();
    json!({ "dateTime": format!("{s}.0000000"), "timeZone": "UTC" })
}

fn find<'a>(list: &'a [Value], title: &str) -> Vec<&'a Value> {
    list.iter().filter(|o| o["title"] == title).collect()
}

#[tokio::test]
async fn google_and_outlook_sign_in_sync_and_write() {
    let fake = auth::start(auth::Options::default()).await;
    let checker = fake.clone();
    let cals = standin::start(Arc::new(move |t: &str| checker.accepts(t))).await;
    let start = day(3) + time::Duration::hours(9);
    cals.google_put(
        standin::GOOGLE_PRIMARY,
        json!({ "id": "weekly1", "status": "confirmed", "summary": "Team sync", "iCalUID": "weekly1@google",
                "start": { "dateTime": iso(start), "timeZone": "UTC" },
                "end": { "dateTime": iso(start + time::Duration::minutes(30)), "timeZone": "UTC" },
                "recurrence": ["RRULE:FREQ=WEEKLY;COUNT=3"] }),
    );
    cals.google_put(
        standin::GOOGLE_SHARED,
        json!({ "id": "off1", "status": "confirmed", "summary": "Office closed",
                "start": { "date": day(4).date().to_string() }, "end": { "date": day(5).date().to_string() } }),
    );
    cals.graph_put(
        standin::GRAPH_CALENDAR,
        json!({ "id": "g1", "subject": "Lunch with Bob", "isAllDay": false, "showAs": "busy",
                "start": graph_time(day(2) + time::Duration::hours(12)),
                "end": graph_time(day(2) + time::Duration::hours(13)),
                "location": { "displayName": "Cafe" } }),
    );
    let i = instance(&cals, Some(&fake)).await;

    let (s, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["providers"], json!({ "google": true, "microsoft": true }));
    assert_eq!(v["accounts"][0]["kind"], "local");
    assert_eq!(
        v["calendars"].as_array().unwrap().len(),
        1,
        "your own calendar exists"
    );

    // Google: a connection of its own, with the calendar scopes only.
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/accounts/oauth",
            json!({ "provider": "google" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let url = v["url"].as_str().unwrap().to_owned();
    let scope = url::Url::parse(&url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "scope")
        .map(|(_, v)| v.into_owned())
        .unwrap();
    assert!(
        scope.contains("https://www.googleapis.com/auth/calendar.events"),
        "{scope}"
    );
    assert!(!scope.contains("mail.google.com"), "{scope}");
    let back = fake.consent(&url).await;
    assert_eq!(
        i.come_back(&back).await,
        "http://localhost:3000/#oauth=connected&section=calendars"
    );
    let (_, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    let google = v["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "google")
        .unwrap()
        .clone();
    assert_eq!(
        (google["status"].as_str(), google["oauth_account"].as_str()),
        (Some("ok"), Some("ada@example.org"))
    );
    let gid = google["id"].as_str().unwrap().to_owned();
    let calendar = |name: &str| {
        v["calendars"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .cloned()
            .unwrap()
    };
    let primary = calendar("Ada");
    assert_eq!(primary["writable"], true);
    assert_eq!(calendar("Team")["writable"], false);
    let primary_id = primary["id"].as_str().unwrap().to_owned();

    // The repeating event is expanded; the all-day one keeps its day.
    let list = i.events(day(0), day(30)).await;
    let sync = find(&list, "Team sync");
    assert_eq!(sync.len(), 3, "{list:?}");
    assert_eq!(
        sync[1]["start"].as_str().unwrap(),
        iso(start + time::Duration::days(7)).replace("+00:00", "Z")
    );
    assert!(sync.iter().all(|o| o["recurring"] == true));
    let closed = find(&list, "Office closed");
    assert_eq!(closed[0]["all_day"], true);
    assert_eq!(closed[0]["start_date"], day(4).date().to_string());

    // Written at Google first, then here.
    let at = day(6) + time::Duration::hours(15);
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": primary_id, "title": "Dentist", "start": iso(at),
                    "end": iso(at + time::Duration::hours(1)), "time_zone": "Europe/Paris" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let event_id = v["id"].as_str().unwrap().to_owned();
    assert_eq!(
        cals.log()
            .iter()
            .filter(|l| l.starts_with("POST /calendar/v3/calendars/"))
            .count(),
        1
    );
    let (s, v) = i
        .ada(
            "PATCH",
            &format!("/api/v1/calendar/events/{event_id}"),
            json!({ "title": "Dentist", "start": iso(at + time::Duration::hours(1)),
                    "end": iso(at + time::Duration::hours(2)), "time_zone": "Europe/Paris" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v["start"].as_str().unwrap(),
        iso(at + time::Duration::hours(1)).replace("+00:00", "Z")
    );
    // A shared calendar Ada may only read refuses.
    let shared_id = calendar("Team")["id"].as_str().unwrap().to_owned();
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": shared_id, "title": "Nope", "start": iso(at), "end": iso(at + time::Duration::hours(1)) }),
        )
        .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("read_only"))
    );

    // Incremental sync picks up a change; a forgotten token starts again from the start.
    cals.google_put(
        standin::GOOGLE_PRIMARY,
        json!({ "id": "late1", "status": "confirmed", "summary": "Late addition",
                "start": google_time(day(8) + time::Duration::hours(10)),
                "end": google_time(day(8) + time::Duration::hours(11)) }),
    );
    let (s, v) = i
        .ada(
            "POST",
            &format!("/api/v1/calendar/accounts/{gid}/sync"),
            Value::Null,
        )
        .await;
    assert_eq!((s, v["status"].as_str()), (StatusCode::OK, Some("ok")), "{v}");
    assert_eq!(find(&i.events(day(0), day(30)).await, "Late addition").len(), 1);
    cals.google_delete(standin::GOOGLE_PRIMARY, "late1");
    cals.google_forget_tokens();
    let (_, v) = i
        .ada(
            "POST",
            &format!("/api/v1/calendar/accounts/{gid}/sync"),
            Value::Null,
        )
        .await;
    assert_eq!(v["status"], "ok", "{v}");
    let list = i.events(day(0), day(30)).await;
    assert!(find(&list, "Late addition").is_empty());
    assert_eq!(find(&list, "Dentist").len(), 1, "kept after the full read");
    let (s, _) = i
        .ada(
            "DELETE",
            &format!("/api/v1/calendar/events/{event_id}"),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(find(&i.events(day(0), day(30)).await, "Dentist").is_empty());

    // Hiding a calendar takes its events out of the views.
    let (s, _) = i
        .ada(
            "PATCH",
            &format!("/api/v1/calendar/calendars/{shared_id}"),
            json!({ "shown": false }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(find(&i.events(day(0), day(30)).await, "Office closed").is_empty());

    // Outlook, through Microsoft Graph.
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/accounts/oauth",
            json!({ "provider": "microsoft", "label": "Work" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let url = v["url"].as_str().unwrap().to_owned();
    assert!(url.contains("Calendars.ReadWrite"), "{url}");
    assert!(!url.contains("IMAP"), "{url}");
    let back = fake.consent(&url).await;
    assert_eq!(
        i.come_back(&back).await,
        "http://localhost:3000/#oauth=connected&section=calendars"
    );
    let (_, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    let outlook = v["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "microsoft")
        .unwrap()
        .clone();
    assert_eq!(
        (outlook["label"].as_str(), outlook["status"].as_str()),
        (Some("Work"), Some("ok"))
    );
    let lunch = find(&i.events(day(0), day(30)).await, "Lunch with Bob")
        .first()
        .map(|v| (*v).clone())
        .unwrap();
    assert_eq!(lunch["location"], "Cafe");
    let graph_cal = lunch["calendar_id"].as_str().unwrap().to_owned();
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": graph_cal, "title": "Every day", "start": iso(at),
                    "end": iso(at + time::Duration::hours(1)), "repeat": "daily" }),
        )
        .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("unsupported"))
    );
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": graph_cal, "title": "Review", "start": iso(at), "end": iso(at + time::Duration::hours(1)) }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");

    // The sign-ins are listed with what uses them; removing an account revokes its sign-in.
    let (_, conns) = i.ada("GET", "/api/v1/oauth/connections", Value::Null).await;
    assert_eq!(conns.as_array().unwrap().len(), 2, "{conns}");
    assert!(
        conns.as_array().unwrap().iter().any(|c| c["used_by"] == "Work"),
        "{conns}"
    );
    let before = fake.revoked().len();
    let (s, _) = i
        .ada("DELETE", &format!("/api/v1/calendar/accounts/{gid}"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(fake.revoked().len() > before);
    assert!(find(&i.events(day(0), day(30)).await, "Team sync").is_empty());
    let (_, conns) = i.ada("GET", "/api/v1/oauth/connections", Value::Null).await;
    assert_eq!(conns.as_array().unwrap().len(), 1, "{conns}");

    // Removing the Outlook sign-in asks for a new one; nothing is returned that holds a token.
    let conn = conns[0]["id"].as_str().unwrap().to_owned();
    i.ada(
        "DELETE",
        &format!("/api/v1/oauth/connections/{conn}"),
        Value::Null,
    )
    .await;
    let (_, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    let outlook = v["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "microsoft")
        .unwrap()
        .clone();
    assert_eq!(outlook["status"], "needs_sign_in");
    assert!(outlook.get("oauth_connection_id").is_none());
}

#[tokio::test]
async fn a_sign_in_without_the_calendar_scopes_is_refused() {
    let fake = auth::start(auth::Options {
        granted: Some("openid email".into()),
        ..auth::Options::default()
    })
    .await;
    let checker = fake.clone();
    let cals = standin::start(Arc::new(move |t: &str| checker.accepts(t))).await;
    let i = instance(&cals, Some(&fake)).await;
    let (_, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/accounts/oauth",
            json!({ "provider": "google" }),
        )
        .await;
    let back = fake.consent(v["url"].as_str().unwrap()).await;
    assert_eq!(
        i.come_back(&back).await,
        "http://localhost:3000/#oauth=missing_scopes&section=connections"
    );
    let (_, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    assert_eq!(v["accounts"].as_array().unwrap().len(), 1, "{v}");
}

#[tokio::test]
async fn without_an_app_google_and_outlook_say_why() {
    let cals = standin::start(Arc::new(|_: &str| false)).await;
    let i = instance(&cals, None).await;
    let (_, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    assert_eq!(v["providers"], json!({ "google": false, "microsoft": false }));
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/accounts/oauth",
            json!({ "provider": "microsoft" }),
        )
        .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("not_configured"))
    );
}

const WORK_EVENT: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\nBEGIN:VEVENT\r\nUID:standup@dav\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=Europe/Paris:{start}\r\nDTEND;TZID=Europe/Paris:{end}\r\nRRULE:FREQ=DAILY;COUNT=4\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

fn local(t: OffsetDateTime) -> String {
    t.format(&time::macros::format_description!(
        "[year][month][day]T[hour][minute][second]"
    ))
    .unwrap()
}

#[tokio::test]
async fn caldav_and_ics_accounts_and_nobody_else_reaches_them() {
    let cals = standin::start(Arc::new(|_: &str| false)).await;
    let s0 = day(2) + time::Duration::hours(9);
    cals.dav_put(
        &format!("{}standup.ics", standin::DAV_WORK),
        &WORK_EVENT
            .replace("{start}", &local(s0))
            .replace("{end}", &local(s0 + time::Duration::minutes(15))),
    );
    let feed_day = day(5).date();
    let next_day = day(6).date();
    let ymd = |d: time::Date| {
        d.format(&time::macros::format_description!("[year][month][day]"))
            .unwrap()
    };
    cals.set_feed(&format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:School holidays\r\nBEGIN:VEVENT\r\nUID:h1@school\r\nDTSTART;VALUE=DATE:{}\r\nDTEND;VALUE=DATE:{}\r\nSUMMARY:Holiday\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        ymd(feed_day),
        ymd(next_day)
    ));
    let i = instance(&cals, None).await;

    // CalDAV: a wrong app password names the field; the server's root finds the calendars.
    let body = |password: &str| {
        json!({ "kind": "caldav", "label": "Nextcloud", "url": format!("{}/", cals.url),
                "username": standin::CALDAV_USER, "password": password })
    };
    let (s, v) = i.ada("POST", "/api/v1/calendar/accounts", body("wrong")).await;
    assert_eq!(
        (
            s,
            v["fields"][0]["field"].as_str(),
            v["fields"][0]["code"].as_str()
        ),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("password"),
            Some("auth_failed")
        ),
        "{v}"
    );
    let (s, dav) = i
        .ada(
            "POST",
            "/api/v1/calendar/accounts",
            body(standin::CALDAV_PASSWORD),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{dav}");
    assert_eq!(dav["status"], "ok", "{dav}");
    assert!(!dav.to_string().contains(standin::CALDAV_PASSWORD));
    let dav_id = dav["id"].as_str().unwrap().to_owned();

    let (_, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    let by_name = |name: &str| {
        v["calendars"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .cloned()
            .unwrap()
    };
    let (work, holidays) = (by_name("Work"), by_name("Holidays"));
    assert_eq!(
        (work["writable"].as_bool(), holidays["writable"].as_bool()),
        (Some(true), Some(false))
    );
    let work_id = work["id"].as_str().unwrap().to_owned();

    // The daily standup keeps 09:00 in Paris.
    let list = i.events(day(0), day(14)).await;
    let standups = find(&list, "Standup");
    assert_eq!(standups.len(), 4, "{list:?}");
    assert!(standups.iter().all(|o| o["time_zone"] == "Europe/Paris"));

    // Written to the server with a new resource, changed with its ETag, deleted.
    let at = day(3) + time::Duration::hours(14);
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": work_id, "title": "Review", "location": "Room 2", "start": iso(at),
                    "end": iso(at + time::Duration::hours(1)), "time_zone": "Europe/Paris", "repeat": "weekly" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["rrule"], "FREQ=WEEKLY");
    let review = v["id"].as_str().unwrap().to_owned();
    let puts: Vec<String> = cals.log().into_iter().filter(|l| l.starts_with("PUT ")).collect();
    assert_eq!(puts.len(), 1, "{puts:?}");
    let href = puts[0].trim_start_matches("PUT ").to_owned();
    assert!(cals.dav_resource(&href).unwrap().contains("SUMMARY:Review"));
    let (s, v) = i
        .ada(
            "PATCH",
            &format!("/api/v1/calendar/events/{review}"),
            json!({ "title": "Design review", "location": "Room 2", "start": iso(at),
                    "end": iso(at + time::Duration::hours(1)), "time_zone": "Europe/Paris" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let text = cals.dav_resource(&href).unwrap();
    assert!(
        text.contains("SUMMARY:Design review") && text.contains("RRULE:FREQ=WEEKLY"),
        "{text}"
    );
    assert_eq!(
        find(&i.events(day(0), day(14)).await, "Design review").len(),
        2,
        "weekly, two weeks"
    );

    // An edit made elsewhere arrives with the next sync.
    cals.dav_delete(&format!("{}standup.ics", standin::DAV_WORK));
    let (_, v) = i
        .ada(
            "POST",
            &format!("/api/v1/calendar/accounts/{dav_id}/sync"),
            Value::Null,
        )
        .await;
    assert_eq!(v["status"], "ok", "{v}");
    assert!(find(&i.events(day(0), day(14)).await, "Standup").is_empty());

    // A calendar Ada may only read refuses a new event.
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": holidays["id"], "title": "x", "start": iso(at), "end": iso(at + time::Duration::hours(1)) }),
        )
        .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("read_only"))
    );

    // ICS: read only, its link kept secret.
    let (s, ics) = i
        .ada(
            "POST",
            "/api/v1/calendar/accounts",
            json!({ "kind": "ics", "url": cals.feed_url() }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{ics}");
    assert_eq!(
        (ics["label"].as_str(), ics["url"].as_str()),
        (Some("School holidays"), None)
    );
    let list = i.events(day(0), day(14)).await;
    let holiday = find(&list, "Holiday");
    assert_eq!(
        (holiday.len(), holiday[0]["writable"].as_bool()),
        (1, Some(false))
    );
    assert_eq!(holiday[0]["start_date"], feed_day.to_string());
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": holiday[0]["calendar_id"], "title": "x", "all_day": true,
                    "start": feed_day.to_string(), "end": next_day.to_string() }),
        )
        .await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("read_only"))
    );
    let (_, all) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    assert!(!all.to_string().contains(standin::FEED_TOKEN));
    assert!(!all.to_string().contains(standin::CALDAV_PASSWORD));
    // Sealed in the database, not written in the clear.
    let leaked: i64 = bragnan_db::sqlx::query_scalar(
        "SELECT count(*) FROM calendar_accounts WHERE coalesce(url, '') LIKE '%' || $1 || '%'
            OR position(convert_to($1, 'UTF8') IN coalesce(ciphertext, ''::bytea)) > 0",
    )
    .bind(standin::FEED_TOKEN)
    .fetch_one(i.db.system())
    .await
    .unwrap();
    assert_eq!(leaked, 0);

    // Addresses on private networks the administrator did not list are refused.
    for url in [
        "http://169.254.169.254/latest/meta-data",
        "http://10.1.2.3/cal.ics",
    ] {
        let (s, v) = i
            .ada(
                "POST",
                "/api/v1/calendar/accounts",
                json!({ "kind": "ics", "url": url }),
            )
            .await;
        assert_eq!(
            (s, v["fields"][0]["code"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("not_allowed")),
            "{url}"
        );
    }

    // Bob, in a workspace with Ada, sees none of it and cannot touch any of it.
    let (_, me) = i.bob("GET", "/api/v1/me", Value::Null).await;
    assert!(
        me["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["name"] == "Home"),
        "{me}"
    );
    let (_, mine) = i.bob("GET", "/api/v1/calendar/accounts", Value::Null).await;
    assert_eq!(
        mine["accounts"].as_array().unwrap().len(),
        1,
        "only his own calendar: {mine}"
    );
    let (s, v) = i
        .bob(
            "GET",
            &format!("/api/v1/calendar/events?from={}&to={}", rfc(day(0)), rfc(day(14))),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["occurrences"].as_array().unwrap().is_empty(), "{v}");
    let (s, v) = i
        .bob(
            "GET",
            &format!(
                "/api/v1/calendar/events?from={}&to={}&calendars={work_id}",
                rfc(day(0)),
                rfc(day(14))
            ),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["occurrences"].as_array().unwrap().is_empty(), "{v}");
    for (method, uri, body) in [
        ("GET", format!("/api/v1/calendar/events/{review}"), Value::Null),
        (
            "PATCH",
            format!("/api/v1/calendar/events/{review}"),
            json!({ "title": "Mine", "start": iso(at), "end": iso(at + time::Duration::hours(1)) }),
        ),
        ("DELETE", format!("/api/v1/calendar/events/{review}"), Value::Null),
        (
            "PATCH",
            format!("/api/v1/calendar/calendars/{work_id}"),
            json!({ "shown": false }),
        ),
        (
            "PATCH",
            format!("/api/v1/calendar/accounts/{dav_id}"),
            json!({ "label": "Mine" }),
        ),
        (
            "POST",
            format!("/api/v1/calendar/accounts/{dav_id}/sync"),
            Value::Null,
        ),
        (
            "DELETE",
            format!("/api/v1/calendar/accounts/{dav_id}"),
            Value::Null,
        ),
    ] {
        let (s, _) = i.bob(method, &uri, body).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    let (s, _) = i
        .bob(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": work_id, "title": "Mine", "start": iso(at), "end": iso(at + time::Duration::hours(1)) }),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = i
        .bob(
            "POST",
            "/api/v1/calendar/accounts/oauth",
            json!({ "provider": "google", "account_id": dav_id }),
        )
        .await;
    assert!(
        s == StatusCode::NOT_FOUND || s == StatusCode::UNPROCESSABLE_ENTITY,
        "{s}"
    );

    // Still all there for Ada; her own calendar cannot be removed.
    let (_, v) = i
        .ada("GET", &format!("/api/v1/calendar/events/{review}"), Value::Null)
        .await;
    assert_eq!(v["title"], "Design review");
    let (_, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    let own = v["accounts"][0]["id"].as_str().unwrap().to_owned();
    let (s, _) = i
        .ada("DELETE", &format!("/api/v1/calendar/accounts/{own}"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let (s, _) = i
        .ada(
            "DELETE",
            &format!("/api/v1/calendar/events/{review}"),
            Value::Null,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(cals.dav_resource(&href).is_none());
}

#[tokio::test]
async fn the_own_calendar_takes_events_and_checks_them() {
    let cals = standin::start(Arc::new(|_: &str| false)).await;
    let i = instance(&cals, None).await;
    let (_, v) = i.ada("GET", "/api/v1/calendar/accounts", Value::Null).await;
    let own = v["calendars"][0]["id"].as_str().unwrap().to_owned();
    let d = day(1).date();
    let (s, v) = i
        .ada(
            "POST",
            "/api/v1/calendar/events",
            json!({ "calendar_id": own, "title": "Birthday", "all_day": true, "start": d.to_string(),
                    "end": d.next_day().unwrap().to_string(), "repeat": "yearly" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let list = i.events(day(0), day(400)).await;
    assert_eq!(find(&list, "Birthday").len(), 2, "this year and next");
    for (body, field, code) in [
        (
            json!({ "calendar_id": own, "title": " ", "start": iso(day(1)), "end": iso(day(2)) }),
            "title",
            "required",
        ),
        (
            json!({ "calendar_id": own, "title": "x", "start": iso(day(2)), "end": iso(day(1)) }),
            "end",
            "before_start",
        ),
        (
            json!({ "calendar_id": own, "title": "x", "start": "tomorrow", "end": iso(day(1)) }),
            "start",
            "invalid",
        ),
        (
            json!({ "calendar_id": own, "title": "x", "start": iso(day(1)), "end": iso(day(2)), "time_zone": "Mars/Base" }),
            "time_zone",
            "invalid",
        ),
    ] {
        let (s, v) = i.ada("POST", "/api/v1/calendar/events", body).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert_eq!(
            (v["fields"][0]["field"].as_str(), v["fields"][0]["code"].as_str()),
            (Some(field), Some(code))
        );
    }
    let (s, v) = i
        .ada(
            "GET",
            &format!(
                "/api/v1/calendar/events?from={}&to={}",
                rfc(day(0)),
                rfc(day(900))
            ),
            Value::Null,
        )
        .await;
    assert_eq!(
        (s, v["fields"][0]["field"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("to"))
    );
}
