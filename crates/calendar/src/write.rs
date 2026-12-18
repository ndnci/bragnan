//! Events created, changed and deleted: at the service first (so Bragnan never shows a change the
//! service refused), then here. Changing or deleting one occurrence of a series changes or deletes
//! the series (Outlook gives each occurrence its own event: there it is the occurrence).

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err};
use bragnan_vault::Envelope;
use jiff::tz::TimeZone;
use serde::Deserialize;
use uuid::Uuid;

use crate::caldav::{self, Conn};
use crate::ical::{self, Fields};
use crate::store::{self, Account, Calendar, Event};
use crate::sync::{access_token, caldav_login};
use crate::{EventTime, Failure, Kind, RemoteEvent, Settings, Status, google, graph};

/// How a new event repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = CalendarRepeat)]
pub enum Repeat {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Repeat {
    pub fn rule(self) -> &'static str {
        match self {
            Repeat::Daily => "FREQ=DAILY",
            Repeat::Weekly => "FREQ=WEEKLY",
            Repeat::Monthly => "FREQ=MONTHLY",
            Repeat::Yearly => "FREQ=YEARLY",
        }
    }
}

/// What an event says.
#[derive(Debug, Clone)]
pub struct Change {
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: EventTime,
    pub end: EventTime,
    /// IANA zone of a timed event (its wall clock; UTC when absent).
    pub time_zone: Option<String>,
    /// New events only.
    pub repeat: Option<Repeat>,
}

fn clean(s: Option<&str>, max: usize, field: &str) -> Result<Option<String>, Error> {
    let Some(s) = s.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if s.chars().count() > max {
        return Err(Error::field(field, "too_long"));
    }
    Ok(Some(s.to_owned()))
}

impl Change {
    /// Checks what a person or the agent typed.
    pub fn validate(mut self) -> Result<Self, Error> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err(Error::field("title", "required"));
        }
        if title.chars().count() > 300 {
            return Err(Error::field("title", "too_long"));
        }
        self.title = title.chars().filter(|c| !c.is_control()).collect();
        self.description = clean(self.description.as_deref(), 8000, "description")?;
        self.location = clean(self.location.as_deref(), 500, "location")?;
        if self.start.is_date() != self.end.is_date() {
            return Err(Error::field("end", "invalid"));
        }
        let (s, e) = (self.start.instant(), self.end.instant());
        if e < s || (self.start.is_date() && e == s) {
            return Err(Error::field("end", "before_start"));
        }
        if e - s > time::Duration::days(366) {
            return Err(Error::field("end", "too_long"));
        }
        if let Some(z) = self.time_zone.as_deref().map(str::trim).filter(|z| !z.is_empty()) {
            let (name, _) = ical::zone(z).ok_or_else(|| Error::field("time_zone", "invalid"))?;
            self.time_zone = Some(name);
        } else {
            self.time_zone = None;
        }
        Ok(self)
    }

    fn fields<'a>(&'a self, uid: &'a str) -> Fields<'a> {
        Fields {
            uid,
            title: &self.title,
            description: self.description.as_deref(),
            location: self.location.as_deref(),
            start: self.start,
            end: self.end,
            time_zone: if self.start.is_date() {
                None
            } else {
                self.time_zone.as_deref()
            },
        }
    }

    fn local_event(&self, remote_id: String, uid: String) -> RemoteEvent {
        RemoteEvent {
            remote_id,
            resource: None,
            uid: Some(uid),
            etag: None,
            title: self.title.clone(),
            description: self.description.clone(),
            location: self.location.clone(),
            start: self.start,
            end: self.end,
            time_zone: if self.start.is_date() {
                None
            } else {
                self.time_zone.clone()
            },
            rrule: self.repeat.map(|r| r.rule().to_owned()),
            rdates: Vec::new(),
            exdates: Vec::new(),
            recurrence_id: None,
            status: Status::Confirmed,
            raw: None,
        }
    }
}

async fn context(db: &Db, scope: Scope, calendar: Uuid) -> Result<(Calendar, Account), Error> {
    let mut tx = db.scoped(scope).await?;
    let cal = store::get_calendar(&mut tx, calendar).await?;
    let acc = store::get_account(&mut tx, cal.account_id).await?;
    tx.commit().await.map_err(db_err)?;
    if !cal.writable || acc.kind() == Kind::Ics {
        return Err(Error::new(ErrorKind::Conflict, "This calendar is read only."));
    }
    Ok((cal, acc))
}

/// Keeps what the service returned (or the local event) and returns the stored row.
async fn save(
    db: &Db,
    scope: Scope,
    cal: &Calendar,
    e: &RemoteEvent,
    replace_resource: Option<&str>,
) -> Result<Event, Error> {
    let mut tx = db.scoped(scope).await?;
    if let Some(r) = replace_resource {
        store::delete_resources(
            &mut tx,
            cal.id,
            &[r.to_owned()],
            std::slice::from_ref(&e.remote_id),
        )
        .await?;
    }
    store::upsert_events(&mut tx, scope, cal.id, std::slice::from_ref(e)).await?;
    let id: Uuid = bragnan_db::sqlx::query_scalar(
        "SELECT id FROM calendar_events WHERE calendar_id = $1 AND remote_id = $2",
    )
    .bind(cal.id)
    .bind(&e.remote_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let row = store::get_event(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(row)
}

fn zone_of(cal: &Calendar) -> TimeZone {
    cal.time_zone
        .as_deref()
        .and_then(ical::zone)
        .map(|(_, z)| z)
        .unwrap_or(TimeZone::UTC)
}

/// A UID for a new event: from the caller's stable key (a retried agent call), or new.
fn new_uid(key: Option<&str>) -> String {
    match key {
        Some(k) => format!("{}@bragnan", google::event_id(k)),
        None => format!("{}@bragnan", Uuid::now_v7()),
    }
}

/// Creates an event in a calendar that allows writing. `key` makes a retried call find the event
/// its first attempt made instead of making a second one.
pub async fn create(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    calendar: Uuid,
    change: Change,
    key: Option<&str>,
) -> Result<Event, Error> {
    let change = change.validate()?;
    let (cal, acc) = context(db, scope, calendar).await?;
    let uid = new_uid(key);
    let remote = match acc.kind() {
        Kind::Local | Kind::Ics => change.local_event(uid.clone(), uid.clone()),
        Kind::Google => {
            let token = access_token(db, env, settings, scope, &acc).await?;
            let id = key.map(google::event_id);
            google::create(
                settings,
                &token,
                &cal.remote_id,
                &change.fields(&uid),
                change.repeat.map(Repeat::rule),
                id.as_deref(),
            )
            .await?
        }
        Kind::Microsoft => {
            if change.repeat.is_some() {
                return Err(Error::field("repeat", "unsupported"));
            }
            let token = access_token(db, env, settings, scope, &acc).await?;
            graph::create(settings, &token, &cal.remote_id, &change.fields(&uid), key).await?
        }
        Kind::Caldav => {
            let (user, password) = caldav_login(db, env, scope, &acc).await?;
            let conn = Conn {
                settings,
                username: &user,
                password: &password,
            };
            let url = caldav::resource_url(&cal.remote_id, &uid).ok_or(Failure::Protocol)?;
            let mut text = ical::new_event(&change.fields(&uid));
            if let Some(r) = change.repeat {
                text = text.replacen(
                    "BEGIN:VEVENT\r\n",
                    &format!("BEGIN:VEVENT\r\nRRULE:{}\r\n", r.rule()),
                    1,
                );
            }
            match caldav::put(&conn, &url, text, None).await {
                Ok(_) => {}
                // Made by an earlier attempt of the same call.
                Err(Failure::Refused) if key.is_some() => {}
                Err(f) => return Err(f.into()),
            }
            caldav::get(&conn, &url, &zone_of(&cal))
                .await?
                .into_iter()
                .find(|e| e.recurrence_id.is_none())
                .ok_or(Failure::Protocol)?
        }
    };
    save(db, scope, &cal, &remote, None).await
}

/// Changes an event (for a series: the whole series moves with its first occurrence).
pub async fn update(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    event: Uuid,
    change: Change,
) -> Result<Event, Error> {
    let change = change.validate()?;
    let mut tx = db.scoped(scope).await?;
    let current = store::get_event(&mut tx, event).await?;
    tx.commit().await.map_err(db_err)?;
    let (cal, acc) = context(db, scope, current.calendar_id).await?;
    let uid = current.uid.clone().unwrap_or_else(|| new_uid(None));
    let (remote, replace) = match acc.kind() {
        Kind::Local | Kind::Ics => {
            let mut e = change.local_event(current.remote_id.clone(), uid.clone());
            e.rrule = current.rrule.clone();
            e.rdates = current.rdates.clone();
            e.exdates = current.exdates.clone();
            (e, None)
        }
        Kind::Google => {
            let token = access_token(db, env, settings, scope, &acc).await?;
            let e = google::update(
                settings,
                &token,
                &cal.remote_id,
                &current.remote_id,
                &change.fields(&uid),
            )
            .await?;
            (e, None)
        }
        Kind::Microsoft => {
            let token = access_token(db, env, settings, scope, &acc).await?;
            (
                graph::update(settings, &token, &current.remote_id, &change.fields(&uid)).await?,
                None,
            )
        }
        Kind::Caldav => {
            let (user, password) = caldav_login(db, env, scope, &acc).await?;
            let conn = Conn {
                settings,
                username: &user,
                password: &password,
            };
            let resource = current.resource.clone().ok_or(Failure::Refused)?;
            let raw = current.raw.clone().ok_or(Failure::Refused)?;
            let text = ical::patch_event(&raw, &change.fields(&uid)).ok_or(Failure::Protocol)?;
            caldav::put(&conn, &resource, text, current.etag.as_deref()).await?;
            let events = caldav::get(&conn, &resource, &zone_of(&cal)).await?;
            let master = events
                .iter()
                .find(|e| e.recurrence_id.is_none())
                .cloned()
                .ok_or(Failure::Protocol)?;
            // Overrides of the resource are saved again with it.
            let mut tx = db.scoped(scope).await?;
            let keep: Vec<String> = events.iter().map(|e| e.remote_id.clone()).collect();
            store::delete_resources(&mut tx, cal.id, std::slice::from_ref(&resource), &keep).await?;
            store::upsert_events(&mut tx, scope, cal.id, &events).await?;
            tx.commit().await.map_err(db_err)?;
            (master, None)
        }
    };
    save(db, scope, &cal, &remote, replace).await
}

/// Deletes an event (a whole series for a series).
pub async fn delete(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    event: Uuid,
) -> Result<Event, Error> {
    let mut tx = db.scoped(scope).await?;
    let current = store::get_event(&mut tx, event).await?;
    tx.commit().await.map_err(db_err)?;
    let (cal, acc) = context(db, scope, current.calendar_id).await?;
    match acc.kind() {
        Kind::Local | Kind::Ics => {}
        Kind::Google => {
            let token = access_token(db, env, settings, scope, &acc).await?;
            google::delete(settings, &token, &cal.remote_id, &current.remote_id).await?;
        }
        Kind::Microsoft => {
            let token = access_token(db, env, settings, scope, &acc).await?;
            graph::delete(settings, &token, &current.remote_id).await?;
        }
        Kind::Caldav => {
            let (user, password) = caldav_login(db, env, scope, &acc).await?;
            let conn = Conn {
                settings,
                username: &user,
                password: &password,
            };
            let resource = current.resource.clone().ok_or(Failure::Refused)?;
            caldav::delete(&conn, &resource, current.etag.as_deref()).await?;
        }
    }
    let mut tx = db.scoped(scope).await?;
    match (&current.resource, acc.kind()) {
        (Some(r), Kind::Caldav) => {
            store::delete_resources(&mut tx, cal.id, std::slice::from_ref(r), &[]).await?
        }
        _ => {
            // A series goes with its overrides.
            bragnan_db::sqlx::query(
                "DELETE FROM calendar_events WHERE calendar_id = $1 AND (id = $2 OR ($3::text IS NOT NULL
                   AND uid = $3 AND recurrence_id IS NOT NULL AND $4))",
            )
            .bind(cal.id)
            .bind(current.id)
            .bind(&current.uid)
            .bind(current.rrule.is_some())
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
    }
    tx.commit().await.map_err(db_err)?;
    Ok(current)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn at(h: u8) -> EventTime {
        EventTime::At(time::macros::datetime!(2026-10-05 00:00 UTC) + time::Duration::hours(i64::from(h)))
    }

    fn change(start: EventTime, end: EventTime) -> Change {
        Change {
            title: "  Dentist ".into(),
            description: Some(" ".into()),
            location: None,
            start,
            end,
            time_zone: Some("Europe/Paris".into()),
            repeat: None,
        }
    }

    #[test]
    fn changes_are_checked() {
        let ok = change(at(9), at(10)).validate().unwrap();
        assert_eq!(ok.title, "Dentist");
        assert_eq!(ok.description, None);
        assert_eq!(ok.time_zone.as_deref(), Some("Europe/Paris"));
        let field = |c: Change| c.validate().unwrap_err().fields[0].code.clone();
        assert_eq!(field(change(at(10), at(9))), "before_start");
        let d = jiff::civil::Date::constant(2026, 10, 5);
        assert_eq!(field(change(EventTime::Date(d), at(9))), "invalid");
        assert_eq!(
            field(change(EventTime::Date(d), EventTime::Date(d))),
            "before_start"
        );
        assert_eq!(
            field(Change {
                title: " ".into(),
                ..change(at(9), at(10))
            }),
            "required"
        );
        assert_eq!(
            field(Change {
                time_zone: Some("Mars/Base".into()),
                ..change(at(9), at(10))
            }),
            "invalid"
        );
        assert!(new_uid(Some("k")).ends_with("@bragnan"));
        assert_eq!(new_uid(Some("k")), new_uid(Some("k")));
    }
}
