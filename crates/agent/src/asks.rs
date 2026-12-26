//! What waits for the person's answer in the middle of an action: the questions of a connected service (ADR-0164), or
//! something that only their phone has (ADR-0171). Both are kept and answered as an approval is
//! ([`crate::approvals`]); what a phone may be asked, and what is taken from its answer, is here.
//!
//! The phone gives nothing by itself: the person sees what is asked and why, and sends it or not.

use bragnan_mcp::modern::Question;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::Date;
use time::format_description::BorrowedFormatItem;
use time::macros::format_description;

/// The most days of the phone's calendar read at once.
pub const DAYS: i64 = 62;
/// The longest words of the assistant or of the phone, and the longest notes of an event.
const LINE: usize = 300;
const NOTES: usize = 2000;
/// The most events, and the most numbers or addresses of one contact, taken from an answer.
const EVENTS: usize = 300;
const EACH: usize = 20;
/// How rough a place is when its area is enough, in meters.
const ROUGH: f64 = 1000.0;

const DAY: &[BorrowedFormatItem<'_>] = format_description!("[year]-[month]-[day]");
const MINUTE: &[BorrowedFormatItem<'_>] = format_description!("[year]-[month]-[day]T[hour]:[minute]");

/// What the person is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ServerAsks)]
pub struct Asks {
    /// The service that asks. Empty when it is the assistant, of the phone.
    pub server: String,
    pub questions: Vec<Question>,
    /// What only the person's phone can answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<PhoneAsks>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PhoneAsks {
    /// Why, in the words of the assistant.
    pub why: String,
    pub want: Want,
}

/// What a phone is asked. Days and times are on its own clock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "what", rename_all = "snake_case")]
#[schema(as = PhoneWant)]
pub enum Want {
    /// Where it is now, once. Without `precise`, within about a kilometer.
    Where { precise: bool },
    /// One contact, that the person picks. `name`: who the assistant looks for.
    Contact { name: Option<String> },
    /// The events of its calendars, from one day to another, both included (`YYYY-MM-DD`).
    Events { from: String, to: String },
    /// An event to add, in the phone's own window: from and to are `YYYY-MM-DDTHH:MM`, or days when it lasts all day.
    AddEvent {
        title: String,
        from: String,
        to: String,
        all_day: bool,
        place: Option<String>,
        notes: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub latitude: f64,
    pub longitude: f64,
    /// Within this many meters.
    pub accuracy: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    #[serde(default)]
    pub phones: Vec<String>,
    #[serde(default)]
    pub emails: Vec<String>,
    #[serde(default)]
    pub addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub title: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub all_day: bool,
    pub place: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Events {
    pub events: Vec<Event>,
    /// There were more than what is given.
    #[serde(default)]
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Added {
    /// The person kept the event. Some phones do not say it.
    pub added: Option<bool>,
}

fn cut(s: &mut String, most: usize) {
    if let Some((at, _)) = s.char_indices().nth(most) {
        s.truncate(at);
    }
}

fn day(s: &str) -> Option<Date> {
    Date::parse(s, DAY).ok()
}

/// Whether the words of the assistant make something that can be asked. The message is for the model.
pub fn sound(asks: &PhoneAsks) -> Result<(), String> {
    let short = |name: &str, s: &str, most: usize| match s.trim().is_empty() || s.chars().count() > most {
        true => Err(format!("{name} is needed, in {most} characters at most.")),
        false => Ok(()),
    };
    short("why", &asks.why, LINE)?;
    match &asks.want {
        Want::Where { .. } => Ok(()),
        Want::Contact { name } => name.as_deref().map_or(Ok(()), |n| short("name", n, LINE)),
        Want::Events { from, to } => match (day(from), day(to)) {
            (Some(a), Some(b)) if a <= b && (b - a).whole_days() < DAYS => Ok(()),
            _ => Err(format!(
                "from and to are days, YYYY-MM-DD, in order and {DAYS} days apart at most."
            )),
        },
        Want::AddEvent {
            title,
            from,
            to,
            all_day,
            place,
            notes,
        } => {
            short("title", title, LINE)?;
            place.as_deref().map_or(Ok(()), |p| short("place", p, LINE))?;
            notes.as_deref().map_or(Ok(()), |n| short("notes", n, NOTES))?;
            let in_order = match all_day {
                true => matches!((day(from), day(to)), (Some(a), Some(b)) if a <= b),
                false => {
                    let moment = |s: &str| time::PrimitiveDateTime::parse(s, MINUTE).ok();
                    matches!((moment(from), moment(to)), (Some(a), Some(b)) if a < b)
                }
            };
            in_order.then_some(()).ok_or_else(|| {
                "from and to are in order: YYYY-MM-DDTHH:MM on the person's clock, or days, YYYY-MM-DD, with all_day."
                    .to_owned()
            })
        }
    }
}

type Refused = (String, &'static str);

fn read<T: DeserializeOwned>(given: &Value) -> Result<T, Refused> {
    serde_json::from_value(given["phone"].clone()).map_err(|_| ("phone".to_owned(), "invalid"))
}

/// What is kept of the phone's answer: what was asked and nothing more, within its limits.
pub fn given(want: &Want, given: &Value) -> Result<serde_json::Map<String, Value>, Refused> {
    let lines = |all: &mut Vec<String>| {
        all.truncate(EACH);
        all.iter_mut().for_each(|s| cut(s, LINE));
    };
    let kept = match want {
        Want::Where { precise } => {
            let mut p: Place = read(given)?;
            let there = p.latitude.abs() <= 90.0 && p.longitude.abs() <= 180.0;
            if !there || p.accuracy.is_some_and(|a| a.is_nan() || a < 0.0) {
                return Err(("phone".into(), "out_of_range"));
            }
            if !precise {
                // The app rounds it too. This one is sure.
                let rough = |x: f64| (x * 100.0).round() / 100.0;
                (p.latitude, p.longitude) = (rough(p.latitude), rough(p.longitude));
                p.accuracy = Some(p.accuracy.unwrap_or_default().max(ROUGH));
            }
            json!(p)
        }
        Want::Contact { .. } => {
            let mut c: Contact = read(given)?;
            cut(&mut c.name, LINE);
            lines(&mut c.phones);
            lines(&mut c.emails);
            lines(&mut c.addresses);
            json!(c)
        }
        Want::Events { .. } => {
            let mut e: Events = read(given)?;
            e.more |= e.events.len() > EVENTS;
            e.events.truncate(EVENTS);
            for one in &mut e.events {
                [&mut one.title, &mut one.from, &mut one.to]
                    .into_iter()
                    .chain(one.place.as_mut())
                    .for_each(|s| cut(s, LINE));
            }
            json!(e)
        }
        Want::AddEvent { .. } => json!(read::<Added>(given)?),
    };
    Ok([("phone".to_owned(), kept)].into_iter().collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn ask(want: Want) -> Result<(), String> {
        sound(&PhoneAsks {
            why: "To find a bakery near you".into(),
            want,
        })
    }

    #[test]
    fn what_makes_no_sense_is_not_asked() {
        let events = |from: &str, to: &str| {
            ask(Want::Events {
                from: from.into(),
                to: to.into(),
            })
        };
        assert!(ask(Want::Where { precise: false }).is_ok());
        assert!(events("2026-12-25", "2026-12-25").is_ok());
        assert!(events("2026-12-25", "2027-02-24").is_ok());
        assert!(events("2026-12-25", "2027-02-25").is_err());
        assert!(events("2026-12-26", "2026-12-25").is_err());
        assert!(events("tomorrow", "2026-12-25").is_err());
        let add = |from: &str, to: &str, all_day| {
            ask(Want::AddEvent {
                title: "Dentist".into(),
                from: from.into(),
                to: to.into(),
                all_day,
                place: None,
                notes: None,
            })
        };
        assert!(add("2026-12-28T09:00", "2026-12-28T09:30", false).is_ok());
        assert!(add("2026-12-28T09:00", "2026-12-28T09:00", false).is_err());
        assert!(add("2026-12-28", "2026-12-28", true).is_ok());
        assert!(add("2026-12-28", "2026-12-28", false).is_err());
        let blank = PhoneAsks {
            why: " ".into(),
            want: Want::Where { precise: true },
        };
        assert!(sound(&blank).is_err(), "the person is always told why");
    }

    #[test]
    fn only_what_was_asked_is_kept_of_the_answer() {
        let place = Want::Where { precise: false };
        let said =
            json!({ "phone": { "latitude": 48.85678, "longitude": 2.35123, "accuracy": 40.0, "speed": 3 } });
        assert_eq!(
            given(&place, &said).unwrap()["phone"],
            json!({ "latitude": 48.86, "longitude": 2.35, "accuracy": 1000.0 }),
            "rough, whatever the phone said"
        );
        assert_eq!(
            given(&Want::Where { precise: true }, &said).unwrap()["phone"],
            json!({ "latitude": 48.85678, "longitude": 2.35123, "accuracy": 40.0 })
        );
        let nowhere = json!({ "phone": { "latitude": 148.85, "longitude": 2.35 } });
        assert_eq!(given(&place, &nowhere).unwrap_err().1, "out_of_range");
        assert_eq!(given(&place, &json!({})).unwrap_err().1, "invalid");

        let contact = Want::Contact { name: None };
        assert!(given(&contact, &said).is_err(), "the answer to something else");
        let many = json!({ "phone": { "name": "Ada", "phones": vec!["1".repeat(400); 50] } });
        let kept = &given(&contact, &many).unwrap()["phone"];
        assert_eq!(kept["phones"].as_array().unwrap().len(), EACH);
        assert_eq!(kept["phones"][0].as_str().unwrap().len(), LINE);

        let one =
            json!({ "title": "Lunch", "from": "2026-12-26T12:00", "to": "2026-12-26T13:00", "place": null });
        let days = Want::Events {
            from: "2026-12-26".into(),
            to: "2026-12-26".into(),
        };
        let kept = given(&days, &json!({ "phone": { "events": vec![one; EVENTS + 1] } })).unwrap();
        assert_eq!(kept["phone"]["events"].as_array().unwrap().len(), EVENTS);
        assert_eq!(kept["phone"]["more"], true);
    }
}
