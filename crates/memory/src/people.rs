//! People: the personal CRM (M-009).
//!
//! A person is an entity of kind `person` with a card: names, relationship, birthday (full date or
//! day and month only), notes and the last contact. The age is computed from the birth date on the
//! day it is shown, never stored. Each field records whether the user confirmed it or the agent
//! inferred it. Duplicates are only suggested, never merged automatically. Birthday reminders exist
//! only when the user opts in. Nothing is enriched from outside sources.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::{Map, Value, json};
use time::{Date, Month, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct PersonRow {
    pub entity_id: Uuid,
    pub name: String,
    pub aliases: Vec<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub nickname: Option<String>,
    pub relationship: Option<String>,
    pub birth_day: Option<i16>,
    pub birth_month: Option<i16>,
    pub birth_year: Option<i16>,
    #[schema(value_type = Object)]
    pub field_status: Value,
    pub notes: Option<String>,
    pub remind_birthday: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_contact_at: Option<OffsetDateTime>,
    pub mentions: i64,
    pub owned: bool,
    /// The card of the person who reads it, among those of the people they know.
    pub is_self: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Person {
    #[serde(flatten)]
    pub row: PersonRow,
    /// Computed for today; `None` without a birth year.
    pub age: Option<i32>,
    /// Next birthday (today included); `None` without day and month.
    pub next_birthday: Option<Date>,
}

const COLUMNS: &str = "p.entity_id, e.name, e.aliases, p.first_name, p.last_name, p.nickname, p.relationship,
    p.birth_day, p.birth_month, p.birth_year, p.field_status, p.notes, p.remind_birthday, p.last_contact_at,
    (SELECT count(*) FROM memory_mentions mm WHERE mm.entity_id = e.id) AS mentions,
    (p.user_id = app_user()) AS owned, (p.is_self AND p.user_id = app_user()) AS is_self, p.updated_at
    FROM people p JOIN entities e ON e.id = p.entity_id";

fn birth_date(year: i32, month: i16, day: i16) -> Option<Date> {
    let m = Month::try_from(month as u8).ok()?;
    // 29 February outside leap years: celebrated on 28 February.
    Date::from_calendar_date(year, m, day as u8).ok().or_else(|| {
        (month == 2 && day == 29)
            .then(|| Date::from_calendar_date(year, m, 28).ok())
            .flatten()
    })
}

/// Age on `today` and the next birthday (on or after `today`).
pub fn age_and_next(row: &PersonRow, today: Date) -> (Option<i32>, Option<Date>) {
    let (Some(d), Some(m)) = (row.birth_day, row.birth_month) else {
        return (None, None);
    };
    let this_year = birth_date(today.year(), m, d);
    let next = match this_year {
        Some(b) if b >= today => Some(b),
        _ => birth_date(today.year() + 1, m, d),
    };
    let age = row.birth_year.and_then(|y| {
        let had_birthday = this_year.is_some_and(|b| b <= today);
        let age = today.year() - y as i32 - if had_birthday { 0 } else { 1 };
        (age >= 0).then_some(age)
    });
    (age, next)
}

fn person(row: PersonRow) -> Person {
    let (age, next_birthday) = age_and_next(&row, OffsetDateTime::now_utc().date());
    Person {
        row,
        age,
        next_birthday,
    }
}

/// Creates the card for a new person entity (names inferred from the display name).
pub async fn ensure_row(tx: &mut Tx, scope: Scope, entity_id: Uuid, name: &str) -> Result<(), Error> {
    let mut parts = name.split_whitespace();
    let first = parts.next().map(str::to_string);
    let rest: Vec<&str> = parts.collect();
    let last = (!rest.is_empty()).then(|| rest.join(" "));
    let mut status = Map::new();
    status.insert("first_name".into(), json!("inferred"));
    if last.is_some() {
        status.insert("last_name".into(), json!("inferred"));
    }
    sqlx::query(
        "INSERT INTO people (entity_id, tenant_id, user_id, first_name, last_name, field_status)
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (entity_id) DO NOTHING",
    )
    .bind(entity_id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(first)
    .bind(last)
    .bind(Value::Object(status))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Person, Error> {
    sqlx::query_as::<_, PersonRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE p.entity_id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .map(person)
    .ok_or_else(Error::not_found)
}

pub async fn list(tx: &mut Tx, q: Option<&str>, limit: i64) -> Result<Vec<Person>, Error> {
    let rows = sqlx::query_as::<_, PersonRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS}
         WHERE $1::text IS NULL OR lower(e.name) LIKE '%' || lower($1) || '%'
            OR lower(coalesce(p.nickname, '')) LIKE '%' || lower($1) || '%'
            OR similarity(lower(e.name), lower($1)) > 0.3
         ORDER BY (p.is_self AND p.user_id = app_user()) DESC, lower(e.name) LIMIT $2"
    )))
    .bind(q.map(str::trim).filter(|s| !s.is_empty()))
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(person).collect())
}

/// Fields of a card. `Some(None)` clears a field.
#[derive(Debug, Clone, Default)]
pub struct PersonFields {
    pub name: Option<String>,
    pub first_name: Option<Option<String>>,
    pub last_name: Option<Option<String>>,
    pub nickname: Option<Option<String>>,
    pub relationship: Option<Option<String>>,
    /// (day, month, optional year)
    pub birthday: Option<Option<(i16, i16, Option<i16>)>>,
    pub notes: Option<Option<String>>,
    pub remind_birthday: Option<bool>,
    pub last_contact_at: Option<Option<OffsetDateTime>>,
    /// Whether it is their own card. Only they say it here; the assistant has [`myself`].
    pub is_self: Option<bool>,
}

fn short(field: &str, v: &Option<Option<String>>, max: usize) -> Result<(), Error> {
    if let Some(Some(s)) = v
        && s.chars().count() > max
    {
        return Err(Error::field(field, "too_long"));
    }
    Ok(())
}

fn validate(f: &PersonFields) -> Result<(), Error> {
    short("first_name", &f.first_name, 100)?;
    short("last_name", &f.last_name, 100)?;
    short("nickname", &f.nickname, 100)?;
    short("relationship", &f.relationship, 100)?;
    short("notes", &f.notes, 10_000)?;
    if let Some(Some((d, m, y))) = f.birthday {
        let year = y.map(i32::from).unwrap_or(2000); // a leap year, so 29 February is accepted
        let strict = Month::try_from(m as u8)
            .ok()
            .and_then(|month| Date::from_calendar_date(year, month, d as u8).ok());
        if y.is_some_and(|y| !(1880..=2200).contains(&y)) || strict.is_none() {
            return Err(Error::field("birthday", "invalid"));
        }
        if let Some(y) = y
            && birth_date(y as i32, m, d).is_some_and(|b| b > OffsetDateTime::now_utc().date())
        {
            return Err(Error::field("birthday", "range"));
        }
    }
    if let Some(n) = &f.name
        && (n.trim().is_empty() || n.chars().count() > 200)
    {
        return Err(Error::field("name", "length"));
    }
    Ok(())
}

/// Applies fields set by `who` (`user`: confirmed; `agent`: inferred, never overriding a field the
/// user confirmed).
pub async fn apply(tx: &mut Tx, id: Uuid, f: PersonFields, who: &str) -> Result<Person, Error> {
    validate(&f)?;
    let cur = get(tx, id).await?;
    if !cur.row.owned {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only its owner can change this card.",
        ));
    }
    let mut status = cur.row.field_status.as_object().cloned().unwrap_or_default();
    let confirmed =
        |status: &Map<String, Value>, k: &str| status.get(k).and_then(Value::as_str) == Some("confirmed");
    let mark = if who == "user" { "confirmed" } else { "inferred" };
    // The agent never overrides what the user confirmed.
    let allowed = |status: &Map<String, Value>, k: &str| who == "user" || !confirmed(status, k);

    let set = |k: &str, present: bool, status: &mut Map<String, Value>| {
        let ok = present && allowed(status, k);
        if ok {
            status.insert(k.to_string(), json!(mark));
        }
        ok
    };
    let fname = set("first_name", f.first_name.is_some(), &mut status);
    let lname = set("last_name", f.last_name.is_some(), &mut status);
    let nick = set("nickname", f.nickname.is_some(), &mut status);
    let rel = set("relationship", f.relationship.is_some(), &mut status);
    let bday = set("birthday", f.birthday.is_some(), &mut status);
    let notes = set("notes", f.notes.is_some(), &mut status);
    let (d, m, y) = match f.birthday.flatten() {
        Some((d, m, y)) => (Some(d), Some(m), y),
        None => (None, None, None),
    };
    sqlx::query(
        "UPDATE people SET
            first_name = CASE WHEN $2 THEN $3 ELSE first_name END,
            last_name = CASE WHEN $4 THEN $5 ELSE last_name END,
            nickname = CASE WHEN $6 THEN $7 ELSE nickname END,
            relationship = CASE WHEN $8 THEN $9 ELSE relationship END,
            birth_day = CASE WHEN $10 THEN $11 ELSE birth_day END,
            birth_month = CASE WHEN $10 THEN $12 ELSE birth_month END,
            birth_year = CASE WHEN $10 THEN $13 ELSE birth_year END,
            notes = CASE WHEN $14 THEN $15 ELSE notes END,
            remind_birthday = CASE WHEN $16::boolean IS NOT NULL AND $17 THEN $16 ELSE remind_birthday END,
            last_contact_at = CASE WHEN $18 THEN $19 ELSE last_contact_at END,
            field_status = $20, updated_at = now()
         WHERE entity_id = $1",
    )
    .bind(id)
    .bind(fname)
    .bind(f.first_name.clone().flatten())
    .bind(lname)
    .bind(f.last_name.clone().flatten())
    .bind(nick)
    .bind(f.nickname.clone().flatten())
    .bind(rel)
    .bind(f.relationship.clone().flatten())
    .bind(bday)
    .bind(d)
    .bind(m)
    .bind(y)
    .bind(notes)
    .bind(f.notes.clone().flatten())
    .bind(f.remind_birthday)
    // Reminders are the user's choice only.
    .bind(who == "user")
    .bind(f.last_contact_at.is_some())
    .bind(f.last_contact_at.flatten())
    .bind(Value::Object(status))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(own) = f.is_self.filter(|_| who == "user") {
        mark_self(tx, id, own).await?;
    }
    if let Some(name) = f.name.filter(|_| who == "user") {
        crate::graph::update_entity(
            tx,
            id,
            crate::graph::EntityPatch {
                name: Some(name),
                ..Default::default()
            },
        )
        .await?;
    }
    get(tx, id).await
}

/// Says that a card is the person's own, or no longer: they have one at most.
async fn mark_self(tx: &mut Tx, id: Uuid, own: bool) -> Result<(), Error> {
    for sql in [
        // The other one when this one is theirs, this one when it is not
        "UPDATE people SET is_self = false, updated_at = now()
         WHERE user_id = app_user() AND is_self AND (entity_id = $1) IS DISTINCT FROM $2",
        "UPDATE people SET is_self = true, updated_at = now()
         WHERE entity_id = $1 AND user_id = app_user() AND $2 AND NOT is_self",
    ] {
        sqlx::query(sql)
            .bind(id)
            .bind(own)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// The card an export says is their own, unless they have one here.
pub(crate) async fn mark_self_if_none(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM people WHERE user_id = app_user() AND is_self)")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    if known {
        Ok(())
    } else {
        mark_self(tx, id, true).await
    }
}

/// The person's own card, brought up to date: made with the name of their account when they have none. A card
/// that has this very name becomes theirs, as one name is one card.
pub async fn myself(tx: &mut Tx, scope: Scope, f: PersonFields, who: &str) -> Result<(Person, bool), Error> {
    validate(&f)?;
    let known: Option<Uuid> =
        sqlx::query_scalar("SELECT entity_id FROM people WHERE user_id = app_user() AND is_self")
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    if let Some(id) = known {
        return Ok((apply(tx, id, f, who).await?, false));
    }
    let name: String = sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1")
        .bind(scope.user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let person = create(tx, scope, &name, f, who).await?;
    mark_self(tx, person.row.entity_id, true).await?;
    Ok((get(tx, person.row.entity_id).await?, true))
}

pub async fn create(
    tx: &mut Tx,
    scope: Scope,
    name: &str,
    f: PersonFields,
    who: &str,
) -> Result<Person, Error> {
    validate(&f)?;
    let ws = crate::store::personal_workspace(tx).await?;
    let id = crate::graph::ensure_entity(
        tx,
        scope,
        ws,
        &crate::graph::EntityRef {
            name: name.to_string(),
            kind: "person".into(),
        },
        who,
    )
    .await?;
    apply(tx, id, f, who).await
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DuplicatePair {
    pub a: Uuid,
    pub b: Uuid,
    pub a_name: String,
    pub b_name: String,
    /// Why they look alike.
    pub reason: String,
    pub similarity: f32,
}

/// Cards that may describe the same person: similar names, or the same first name and birthday.
pub async fn duplicates(tx: &mut Tx) -> Result<Vec<DuplicatePair>, Error> {
    let rows: Vec<(Uuid, Uuid, String, String, f32, bool)> = sqlx::query_as(
        "SELECT a.id, b.id, a.name, b.name, similarity(lower(a.name), lower(b.name))::real,
                coalesce(pa.birth_day = pb.birth_day AND pa.birth_month = pb.birth_month
                 AND lower(coalesce(pa.first_name, '')) = lower(coalesce(pb.first_name, '')), false)
         FROM entities a JOIN entities b ON a.id < b.id AND a.kind = 'person' AND b.kind = 'person'
         JOIN people pa ON pa.entity_id = a.id JOIN people pb ON pb.entity_id = b.id
         WHERE a.user_id = app_user() AND b.user_id = app_user()
           AND (similarity(lower(a.name), lower(b.name)) > 0.5
                OR (pa.birth_day IS NOT NULL AND pa.birth_day = pb.birth_day AND pa.birth_month = pb.birth_month
                    AND lower(coalesce(pa.first_name, '')) = lower(coalesce(pb.first_name, ''))))
         ORDER BY 5 DESC LIMIT 50",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(
            |(a, b, a_name, b_name, similarity, same_birthday)| DuplicatePair {
                a,
                b,
                a_name,
                b_name,
                reason: if same_birthday {
                    "same_first_name_and_birthday".into()
                } else {
                    "similar_name".into()
                },
                similarity,
            },
        )
        .collect())
}

/// Merges `drop` into `keep` (the user decided): mentions, relations, memories and aliases move,
/// fields missing on `keep` are taken from `drop`.
pub async fn merge(tx: &mut Tx, keep: Uuid, drop: Uuid) -> Result<Person, Error> {
    if keep == drop {
        return Err(Error::field("drop", "self"));
    }
    let k = get(tx, keep).await?;
    let d = get(tx, drop).await?;
    if !k.row.owned || !d.row.owned {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only their owner can merge these cards.",
        ));
    }
    for sql in [
        "INSERT INTO memory_mentions (memory_id, entity_id, tenant_id, user_id)
         SELECT memory_id, $1, tenant_id, user_id FROM memory_mentions WHERE entity_id = $2 ON CONFLICT DO NOTHING",
        "UPDATE memory_items SET subject_id = $1 WHERE subject_id = $2",
        "UPDATE relations SET from_id = $1 WHERE from_id = $2 AND to_id <> $1
           AND NOT EXISTS (SELECT 1 FROM relations r WHERE r.from_id = $1 AND r.to_id = relations.to_id AND r.kind = relations.kind)",
        "UPDATE relations SET to_id = $1 WHERE to_id = $2 AND from_id <> $1
           AND NOT EXISTS (SELECT 1 FROM relations r WHERE r.to_id = $1 AND r.from_id = relations.from_id AND r.kind = relations.kind)",
        "UPDATE people k SET
            nickname = coalesce(k.nickname, d.nickname), relationship = coalesce(k.relationship, d.relationship),
            birth_day = coalesce(k.birth_day, d.birth_day), birth_month = coalesce(k.birth_month, d.birth_month),
            birth_year = coalesce(k.birth_year, d.birth_year),
            notes = CASE WHEN d.notes IS NULL THEN k.notes WHEN k.notes IS NULL THEN d.notes ELSE k.notes || E'\\n\\n' || d.notes END,
            remind_birthday = k.remind_birthday OR d.remind_birthday,
            last_contact_at = greatest(k.last_contact_at, d.last_contact_at),
            field_status = d.field_status || k.field_status, updated_at = now()
         FROM people d WHERE k.entity_id = $1 AND d.entity_id = $2",
        "UPDATE entities SET aliases = (SELECT array_agg(DISTINCT a) FROM unnest(
            entities.aliases || (SELECT array_append(x.aliases, x.name) FROM entities x WHERE x.id = $2)) a
            WHERE lower(a) <> lower(entities.name)), updated_at = now() WHERE id = $1",
        "DELETE FROM entities WHERE id = $2",
    ] {
        sqlx::query(sql).bind(keep).bind(drop).execute(&mut **tx).await.map_err(db_err)?;
    }
    if d.row.is_self {
        mark_self(tx, keep, true).await?;
    }
    get(tx, keep).await
}

/// Birthdays in the next `days` days for cards with reminders on (used by the reminders job).
pub async fn upcoming_birthdays(tx: &mut Tx, days: i64) -> Result<Vec<Person>, Error> {
    let today = OffsetDateTime::now_utc().date();
    let all = sqlx::query_as::<_, PersonRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE p.remind_birthday AND p.birth_day IS NOT NULL AND p.user_id = app_user()"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out: Vec<Person> = all
        .into_iter()
        .map(person)
        .filter(|p| p.next_birthday.is_some_and(|b| (b - today).whole_days() <= days))
        .collect();
    out.sort_by_key(|p| p.next_birthday);
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use time::macros::date;

    fn row(d: Option<i16>, m: Option<i16>, y: Option<i16>) -> PersonRow {
        PersonRow {
            entity_id: Uuid::nil(),
            name: "Anna".into(),
            aliases: vec![],
            first_name: None,
            last_name: None,
            nickname: None,
            relationship: None,
            birth_day: d,
            birth_month: m,
            birth_year: y,
            field_status: json!({}),
            notes: None,
            remind_birthday: false,
            last_contact_at: None,
            mentions: 0,
            owned: true,
            is_self: false,
            updated_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn age_is_computed_for_the_day() {
        let r = row(Some(12), Some(3), Some(1990));
        assert_eq!(
            age_and_next(&r, date!(2026 - 03 - 11)),
            (Some(35), Some(date!(2026 - 03 - 12)))
        );
        assert_eq!(
            age_and_next(&r, date!(2026 - 03 - 12)),
            (Some(36), Some(date!(2026 - 03 - 12)))
        );
        assert_eq!(
            age_and_next(&r, date!(2026 - 12 - 05)),
            (Some(36), Some(date!(2027 - 03 - 12)))
        );
    }

    #[test]
    fn unknown_year_gives_no_age_and_leap_days_are_handled() {
        let r = row(Some(29), Some(2), None);
        assert_eq!(
            age_and_next(&r, date!(2026 - 01 - 10)),
            (None, Some(date!(2026 - 02 - 28)))
        );
        assert_eq!(
            age_and_next(&row(None, None, Some(1990)), date!(2026 - 01 - 10)),
            (None, None)
        );
    }

    #[test]
    fn invalid_birthdays_are_refused() {
        let f = |d, m, y| PersonFields {
            birthday: Some(Some((d, m, y))),
            ..Default::default()
        };
        assert!(validate(&f(31, 2, None)).is_err());
        assert!(validate(&f(29, 2, Some(2023))).is_err());
        assert!(validate(&f(29, 2, None)).is_ok());
        assert!(validate(&f(1, 1, Some(2999))).is_err());
    }
}
