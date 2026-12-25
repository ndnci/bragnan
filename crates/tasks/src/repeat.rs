//! Tasks that come back. A task with a due date can repeat; marking it done makes the next one, due
//! on the first date of the series after today, with its subtasks, labels, links and reminders. The
//! done one stays as it was, without the repetition: the next one carries it. Reopening a task done
//! by mistake takes back the next one as long as nobody touched it.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{Actor, TaskRow, alone, delete, event, get};

/// How often a task comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = TaskRepeat)]
pub enum Repeat {
    Daily,
    /// Monday to Friday.
    Weekdays,
    /// On the same day of the week.
    Weekly,
    /// Every two weeks, on the same day of the week.
    Biweekly,
    /// On the same day of the month, or on its last day when the month is shorter.
    Monthly,
    /// On the same day of the year.
    Yearly,
}

impl Repeat {
    pub const ALL: [Self; 6] = [
        Self::Daily,
        Self::Weekdays,
        Self::Weekly,
        Self::Biweekly,
        Self::Monthly,
        Self::Yearly,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekdays => "weekdays",
            Self::Weekly => "weekly",
            Self::Biweekly => "biweekly",
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }

    /// The first date of the series after both `due` and `today`. `day` is the day of the month the
    /// person chose, which a short month does not change: 31 January, 28 February, 31 March.
    pub fn next(self, due: Date, day: i8, today: Date) -> Option<Date> {
        let after = due.max(today);
        match self {
            Self::Daily => after.tomorrow().ok(),
            Self::Weekdays => {
                let mut d = after.tomorrow().ok()?;
                while d.weekday().to_monday_one_offset() > 5 {
                    d = d.tomorrow().ok()?;
                }
                Some(d)
            }
            Self::Weekly => every(due, 7, after),
            Self::Biweekly => every(due, 14, after),
            Self::Monthly => months(due, 1, day, after),
            Self::Yearly => months(due, 12, day, after),
        }
    }
}

fn every(due: Date, days: i32, after: Date) -> Option<Date> {
    let passed = after.since(due).ok()?.get_days();
    due.checked_add(((passed / days + 1) * days).days()).ok()
}

fn months(due: Date, step: i32, day: i8, after: Date) -> Option<Date> {
    let first = due.first_of_month();
    let passed = (i32::from(after.year()) - i32::from(due.year())) * 12 + i32::from(after.month())
        - i32::from(due.month());
    // The one of this month (or year) may still be to come; if not, the next one is.
    (0..=2)
        .filter_map(|n| {
            let month = first.checked_add(((passed / step + n) * step).months()).ok()?;
            month.with().day(day.min(month.days_in_month())).build().ok()
        })
        .find(|d| *d > after)
}

/// The caller's time zone, and the date of an instant in it.
pub(crate) async fn local(tx: &mut Tx, at: time::OffsetDateTime) -> Result<(String, Date), Error> {
    let tz: Option<String> = sqlx::query_scalar("SELECT timezone FROM users WHERE id = app_user()")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    let tz = tz.unwrap_or_else(|| "UTC".into());
    let zone = jiff::tz::TimeZone::get(&tz).unwrap_or(jiff::tz::TimeZone::UTC);
    let at = jiff::Timestamp::from_second(at.unix_timestamp()).map_err(|_| Error::field("due", "invalid"))?;
    Ok((tz, zone.to_datetime(at).date()))
}

/// The one that came after `id`, when it was marked done.
pub async fn next_of(tx: &mut Tx, id: Uuid) -> Result<Option<TaskRow>, Error> {
    let next: Option<Uuid> = sqlx::query_scalar("SELECT id FROM tasks WHERE repeated_from = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    match next {
        Some(next) => get(tx, next).await.map(Some),
        None => Ok(None),
    }
}

/// `task` was just marked done: makes the next one, if it repeats.
pub(crate) async fn follow(tx: &mut Tx, actor: Actor, task: &TaskRow) -> Result<(), Error> {
    let (Some(repeat), Some(due_at)) = (task.repeat, task.due_at) else {
        return Ok(());
    };
    let (tz, due) = local(tx, due_at).await?;
    let (_, today) = local(tx, time::OffsetDateTime::now_utc()).await?;
    let day: Option<i16> = sqlx::query_scalar("SELECT repeat_day FROM tasks WHERE id = $1")
        .bind(task.id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let day = day.and_then(|d| i8::try_from(d).ok()).unwrap_or(due.day());
    let Some(next) = repeat.next(due, day, today) else {
        return Ok(());
    };
    let moved = next.since(due).map_or(0, |s| s.get_days());

    // The task, then its subtasks, whatever their depth.
    let mut left = vec![(task.id, None)];
    let mut first = None;
    while let Some((old, parent)) = left.pop() {
        let new = copy(tx, actor, old, parent, moved, &tz).await?;
        alone::repeat(tx, old, new).await?;
        first.get_or_insert(new);
        let children: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM tasks WHERE parent_id = $1 AND status <> 'cancelled'")
                .bind(old)
                .fetch_all(&mut **tx)
                .await
                .map_err(db_err)?;
        left.extend(children.into_iter().map(|c| (c, Some(new))));
    }
    sqlx::query("UPDATE tasks SET repeat = NULL, repeat_day = NULL WHERE id = $1")
        .bind(task.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    event(
        tx,
        task,
        actor,
        "repeated",
        json!({ "next": first, "days": moved }),
    )
    .await
}

/// A copy of `old` to do again, `moved` days later.
async fn copy(
    tx: &mut Tx,
    actor: Actor,
    old: Uuid,
    parent: Option<Uuid>,
    moved: i32,
    tz: &str,
) -> Result<Uuid, Error> {
    let new = Uuid::now_v7();
    // Someone who left the workspace since is not assigned the next one.
    sqlx::query(
        "INSERT INTO tasks (id, tenant_id, workspace_id, list_id, parent_id, title, notes, priority, due_at,
                            due_has_time, assignee_user_id, assignee_agent, position, created_by,
                            created_by_agent, created_run_id, repeat, repeat_day, repeated_from)
         SELECT $1, t.tenant_id, t.workspace_id, t.list_id, $3, t.title, t.notes, t.priority,
                (t.due_at AT TIME ZONE $5 + make_interval(days => $4)) AT TIME ZONE $5, t.due_has_time,
                (SELECT m.user_id FROM memberships m
                 WHERE m.workspace_id = t.workspace_id AND m.user_id = t.assignee_user_id),
                t.assignee_agent, t.position, app_user(), $6, $7, t.repeat, t.repeat_day, t.id
         FROM tasks t WHERE t.id = $2",
    )
    .bind(new)
    .bind(old)
    .bind(parent)
    .bind(moved)
    .bind(tz)
    .bind(actor.by_agent())
    .bind(actor.run_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    for copied in [
        "INSERT INTO task_label_links (task_id, label_id, tenant_id, workspace_id)
         SELECT $1, label_id, tenant_id, workspace_id FROM task_label_links WHERE task_id = $2",
        "INSERT INTO task_links (id, task_id, tenant_id, workspace_id, kind, target_id, url, title, created_by)
         SELECT gen_random_uuid(), $1, tenant_id, workspace_id, kind, target_id, url, title, created_by
         FROM task_links WHERE task_id = $2",
    ] {
        sqlx::query(copied)
            .bind(new)
            .bind(old)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    // Everyone's own reminders, which only they can read.
    sqlx::query("SELECT app_repeat_task_reminders($2, $1, $3, $4)")
        .bind(new)
        .bind(old)
        .bind(moved)
        .bind(tz)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let task = get(tx, new).await?;
    event(
        tx,
        &task,
        actor,
        "created",
        json!({ "title": task.title, "repeats": old }),
    )
    .await?;
    Ok(new)
}

/// `id` was done by mistake and is open again: the next one goes, if nobody touched it, and the
/// repetition comes back here.
pub(crate) async fn take_back(tx: &mut Tx, actor: Actor, id: Uuid) -> Result<(), Error> {
    let Some(next) = next_of(tx, id).await? else {
        return Ok(());
    };
    let touched: bool = sqlx::query_scalar(
        "WITH RECURSIVE sub(id, repeated_from) AS (SELECT id, repeated_from FROM tasks WHERE id = $1
             UNION ALL SELECT t.id, t.repeated_from FROM tasks t JOIN sub ON t.parent_id = sub.id)
         SELECT EXISTS (SELECT 1 FROM sub WHERE repeated_from IS NULL)
             OR EXISTS (SELECT 1 FROM task_events e JOIN sub ON sub.id = e.task_id WHERE e.kind <> 'created')",
    )
    .bind(next.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if touched {
        return Ok(());
    }
    sqlx::query(
        "UPDATE tasks t SET repeat = n.repeat, repeat_day = n.repeat_day FROM tasks n
         WHERE t.id = $1 AND n.id = $2 AND t.due_at IS NOT NULL",
    )
    .bind(id)
    .bind(next.id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    delete(tx, actor, next.id).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn next(r: Repeat, due: &str, today: &str) -> String {
        let due: Date = due.parse().unwrap();
        r.next(due, due.day(), today.parse().unwrap())
            .unwrap()
            .to_string()
    }

    #[test]
    fn the_next_one_is_after_today_and_keeps_its_day() {
        // Done on its day, early, and late.
        assert_eq!(next(Repeat::Daily, "2027-01-04", "2027-01-04"), "2027-01-05");
        assert_eq!(next(Repeat::Weekly, "2027-01-08", "2027-01-04"), "2027-01-15");
        assert_eq!(next(Repeat::Daily, "2027-01-04", "2027-01-20"), "2027-01-21");
        assert_eq!(next(Repeat::Weekly, "2027-01-04", "2027-01-20"), "2027-01-25");
        assert_eq!(next(Repeat::Biweekly, "2027-01-04", "2027-01-19"), "2027-02-01");
        // Friday, then Monday.
        assert_eq!(next(Repeat::Weekdays, "2027-01-08", "2027-01-08"), "2027-01-11");
        assert_eq!(next(Repeat::Monthly, "2027-01-15", "2027-03-02"), "2027-03-15");
        assert_eq!(next(Repeat::Monthly, "2027-12-15", "2027-12-15"), "2028-01-15");
        assert_eq!(next(Repeat::Yearly, "2027-05-10", "2027-05-10"), "2028-05-10");
        assert_eq!(next(Repeat::Yearly, "2020-05-10", "2027-05-09"), "2027-05-10");
    }

    #[test]
    fn a_short_month_does_not_move_the_day() {
        let on = |due: &str| {
            Repeat::Monthly
                .next(due.parse().unwrap(), 31, due.parse().unwrap())
                .unwrap()
                .to_string()
        };
        assert_eq!(on("2027-01-31"), "2027-02-28");
        assert_eq!(on("2027-02-28"), "2027-03-31");
        let leap = Repeat::Yearly.next("2028-02-29".parse().unwrap(), 29, "2028-02-29".parse().unwrap());
        assert_eq!(leap.unwrap().to_string(), "2029-02-28");
    }

    #[test]
    fn words_round_trip() {
        for r in Repeat::ALL {
            assert_eq!(Repeat::parse(r.as_str()), Some(r));
            assert_eq!(serde_json::to_value(r).unwrap(), r.as_str());
        }
    }
}
