//! The widget that says whose turn it is (ADR-0304): what it keeps, and what a press does to it. How the turns go is in
//! `bragnan_core::turns`.

use bragnan_core::error::Error;
use bragnan_core::turns::{MAX_COUNT, Order, Rhythm, Swap, Turn, day, rhythm};
use bragnan_db::{Tx, db_err, sqlx};
use serde_json::{Map, Value, json};
use time::Date;
use uuid::Uuid;

use crate::items::ItemRequest;
use crate::{Page, Tile, get, hold, items, people, tiles};

/// People of one widget, the words of what there is to do, and how many days, weeks or months at most.
pub(crate) const LEAST_PEOPLE: usize = 2;
pub(crate) const MAX_PEOPLE: usize = 50;
const MAX_DUTY: usize = 120;
const MAX_EACH: i64 = 31;
/// Exchanges that are still to come.
const MAX_SWAPS: usize = 2 * MAX_PEOPLE;

/// What a widget keeps, from what was said of it. Without a day, it begins today; without anyone named, with the first.
pub(crate) fn checked(given: &Map<String, Value>, today: Date) -> Result<Map<String, Value>, Error> {
    let text = |key: &str| {
        given
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    };
    let duty = text("text").ok_or_else(|| Error::field("text", "required"))?;
    if duty.chars().count() > MAX_DUTY {
        return Err(Error::field("text", "too_long"));
    }
    let mut people = items::checked(given, MAX_PEOPLE)?;
    // Who has an account, and came with a group: made sure of before (`crate::people`).
    for (kept, said) in people
        .iter_mut()
        .zip(given["items"].as_array().into_iter().flatten())
    {
        for key in ["user", "group", "gone"] {
            if let Some(v) = said.get(key) {
                kept[key] = v.clone();
            }
        }
    }
    let with = given
        .get("with")
        .filter(|w| w.as_array().is_some_and(|w| !w.is_empty()));
    // A group can be one person for now: the others come to it later.
    if people.len() < if with.is_some() { 1 } else { LEAST_PEOPLE } {
        return Err(Error::field("items", "required"));
    }
    let every = text("every").unwrap_or("week");
    if rhythm(every).is_none() {
        return Err(Error::field("every", "invalid"));
    }
    let each = match given.get("each").filter(|e| !e.is_null()) {
        None => 1,
        Some(e) => e
            .as_i64()
            .filter(|n| (1..=MAX_EACH).contains(n))
            .ok_or_else(|| Error::field("each", "invalid"))?,
    };
    let wrong = || Error::field("turn", "invalid");
    let said = given.get("turn").filter(|t| !t.is_null()).unwrap_or(&Value::Null);
    let from = match said["from"].as_str() {
        None => today,
        Some(d) => day(d).ok_or_else(wrong)?,
    };
    // By the name of their line, or by what it says: a line that is new has no name yet.
    let named = |who: &str| {
        let who = who.trim().trim_start_matches('@');
        people
            .iter()
            .find(|p| p["id"] == who)
            .or_else(|| people.iter().find(|p| p["text"] == who))
            .and_then(|p| p["id"].as_str())
    };
    let first = match said["first"].as_str() {
        None => None,
        Some(who) => named(who),
    };
    let mut swaps: Vec<Swap> = Vec::new();
    for s in said["swaps"].as_array().into_iter().flatten() {
        let n = s["n"]
            .as_i64()
            .filter(|n| (0..=MAX_COUNT).contains(n) && !swaps.iter().any(|k| k.n == *n))
            .ok_or_else(wrong)?;
        // Somebody who is no longer there exchanges nothing.
        if let Some(who) = s["who"].as_str().and_then(named) {
            swaps.push(Swap {
                n,
                who: who.to_owned(),
            });
        }
    }
    if swaps.len() > MAX_SWAPS {
        return Err(wrong());
    }
    let turn = Turn {
        from: from.to_string(),
        first: first
            .or_else(|| {
                let first = people.iter().find(|p| p["gone"] != true);
                first.unwrap_or(&people[0])["id"].as_str()
            })
            .unwrap_or_default()
            .to_owned(),
        count: match said["count"].as_i64() {
            None => 0,
            Some(n) if (0..=MAX_COUNT).contains(&n) => n,
            Some(_) => return Err(wrong()),
        },
        swaps,
        done: match said["done"].as_str() {
            None => None,
            Some(d) => Some(day(d).ok_or_else(wrong)?.to_string()),
        },
    };
    let mut kept = Map::new();
    kept.insert("text".into(), json!(duty));
    kept.insert("items".into(), json!(people));
    if let Some(with) = with {
        kept.insert("with".into(), with.clone());
    }
    kept.insert("every".into(), json!(every));
    kept.insert("each".into(), json!(each));
    kept.insert("turn".into(), json!(turn));
    Ok(kept)
}

/// Somebody came or left, or the rhythm is another one, and nobody said whose turn it is: it stays that of the same person.
pub(crate) fn stays(was: &Value, now: &mut Value, today: Date) {
    let (Some(old), Some(mut new)) = (Order::read(was), Order::read(now)) else {
        return;
    };
    let same_rhythm = (old.every, old.each) == (new.every, new.each);
    let said = (&old.turn.from, old.turn.count) != (&new.turn.from, new.turn.count)
        || (old.turn.first != new.turn.first && new.place(&old.turn.first).is_some());
    if said || (same_rhythm && old.people == new.people) {
        return;
    }
    let n = old.now(today);
    // Those who are still there, from the one whose turn it was.
    let who = (n..n + 2 * old.count())
        .map(|k| old.who(k))
        .find(|w| new.place(w).is_some())
        .unwrap_or(&new.people[0])
        .to_owned();
    new.turn.swaps.clear();
    if same_rhythm {
        let at = new.place(&who).unwrap_or(0) - n;
        new.turn.first = new.people[at.rem_euclid(new.count()) as usize].clone();
    } else {
        let since = old.starts(n).filter(|d| *d <= today).unwrap_or(today);
        new.turn.from = since.to_string();
        new.turn.first = who;
        new.turn.count = 0;
    }
    now["turn"] = json!(new.turn);
}

/// One press: done, passed to the one after, or exchanged with somebody.
pub(crate) async fn act(tx: &mut Tx, page: Uuid, id: Uuid, req: &ItemRequest) -> Result<Page, Error> {
    // What happened is not a change of the page: going back to an earlier version leaves it.
    hold(tx, page).await?;
    let mut tile: Tile = tiles(tx, page)
        .await?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(Error::not_found)?;
    if tile.kind != "turns" {
        return Err(Error::field("turn", "invalid"));
    }
    let today = items::day_of(tx, req.day.as_deref()).await?;
    let mut order = Order::read(&tile.config)
        // Nobody takes part any more: there is no turn to pass.
        .ok_or_else(|| Error::field("turn", "invalid"))?;
    let n = order.now(today);
    // Two people press at once, or one twice: the second one meant a turn that is over.
    if req.item.as_deref().is_some_and(|seen| seen != order.who(n)) {
        return Err(Error::conflict(
            "item",
            "changed",
            "It is somebody else's turn by now.",
        ));
    }
    match req.turn.as_deref() {
        Some("skip") => order.skip(n),
        Some("swap") => {
            let with = req
                .with
                .as_deref()
                .filter(|w| order.place(w).is_some() && *w != order.who(n))
                .ok_or_else(|| Error::field("with", "invalid"))?;
            order.swap(n, with);
        }
        Some("done") if order.every == Rhythm::Done && order.turn.count < MAX_COUNT => order.done(today),
        _ => return Err(Error::field("turn", "invalid")),
    }
    tile.config["turn"] = json!(order.turn);
    sqlx::query("UPDATE page_tiles SET config = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&tile.config)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    people::changed(tx, id, &tile.config).await?;
    get(tx, page).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn config(people: &Value, every: &str, each: i64, turn: &Value) -> Value {
        let people: Vec<Value> = people
            .as_array()
            .unwrap()
            .iter()
            .map(|p| json!({ "id": p, "text": p }))
            .collect();
        json!({ "text": "The bins", "items": people, "every": every, "each": each, "turn": turn })
    }

    #[test]
    fn it_stays_the_turn_of_the_same_person() {
        let today = day("2027-01-13").unwrap();
        let turn = json!({ "from": "2027-01-04", "first": "a" });
        let was = config(&json!(["a", "b", "c"]), "week", 1, &turn);
        let whose = |people: Value, every: &str, each: i64| {
            let mut now = config(&people, every, each, &turn);
            stays(&was, &mut now, today);
            let order = Order::read(&now).unwrap();
            let n = order.now(today);
            (order.who(n).to_owned(), order.starts(n).map(|d| d.to_string()))
        };
        let since = Some("2027-01-11".to_owned());
        assert_eq!(
            whose(json!(["a", "b", "c", "d"]), "week", 1),
            ("b".into(), since.clone())
        );
        assert_eq!(
            whose(json!(["d", "c", "b"]), "week", 1),
            ("b".into(), since.clone())
        );
        // Theirs is over when they leave: the one after has it.
        assert_eq!(whose(json!(["a", "c"]), "week", 1), ("c".into(), since.clone()));
        assert_eq!(whose(json!(["a", "b", "c"]), "month", 1), ("b".into(), since));
        assert_eq!(whose(json!(["a", "b", "c"]), "done", 1), ("b".into(), None));
        // Somebody said whose turn it is.
        let mut now = was.clone();
        now["every"] = json!("day");
        now["turn"]["first"] = json!("c");
        now["turn"]["from"] = json!("2027-01-13");
        let said = now.clone();
        stays(&was, &mut now, today);
        assert_eq!(now, said);
    }

    #[test]
    fn what_is_kept_of_it() {
        let today = day("2027-01-13").unwrap();
        let keep = |given: Value| checked(given.as_object().unwrap(), today);
        let kept = keep(
            json!({ "text": " Water the plants ", "items": ["Kim", "Sam"], "turn": { "first": "Sam" } }),
        )
        .unwrap();
        assert_eq!(kept["turn"]["from"], "2027-01-13");
        assert_eq!(kept["turn"]["first"], kept["items"][1]["id"]);
        assert_eq!((&kept["every"], &kept["each"]), (&json!("week"), &json!(1)));
        let refused = |given: Value| keep(given).unwrap_err().fields[0].field.clone();
        let two = json!(["Kim", "Sam"]);
        assert_eq!(refused(json!({ "items": two })), "text");
        assert_eq!(refused(json!({ "text": "x", "items": ["Kim"] })), "items");
        assert_eq!(
            refused(json!({ "text": "x", "items": two, "every": "year" })),
            "every"
        );
        assert_eq!(refused(json!({ "text": "x", "items": two, "each": 0 })), "each");
        assert_eq!(
            refused(json!({ "text": "x", "items": two, "turn": { "from": "9999-01-01" } })),
            "turn"
        );
    }
}
