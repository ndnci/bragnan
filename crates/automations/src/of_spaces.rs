//! What the automations of shared spaces answered, told in the morning brief of each member (ADR-0274).
//!
//! Such an automation works once for everybody in its space (ADR-0271), and its answer is in the conversation there. The brief of a
//! member never does its work again: the notice of the answer is kept from this member until their brief, which quotes it. Whatever goes
//! wrong with the brief, the notice is then sent by itself: nothing is lost by it.
//!
//! One that comes after the brief is told alone. Making it come earlier for the brief of one member would change its time for all.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_notify::{New, Priority};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::gather::{self, Meeting};
use crate::{Schedule, Trigger, to_jiff};

/// How long a brief waits for the answers that are being written.
pub const WAITS: Duration = Duration::minutes(10);
/// A notice whose brief did not come this long after its time is sent alone.
const GIVEN_UP: Duration = Duration::minutes(12);
/// Answers one brief quotes, and how much of them, in characters.
const MOST: usize = 12;
const MOST_CHARS: usize = 24_000;
/// Of one answer: the whole of it is in the conversation of the space.
const ONE: usize = 4_000;
/// Spaces a person may name.
pub const MOST_SPACES: usize = 100;

/// Which of the person's shared spaces their brief takes answers from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = BriefSpaces)]
pub enum Spaces {
    /// All of them, those joined later too.
    #[default]
    All,
    /// Only those they named.
    Only,
    None,
}

/// How an automation of a shared space stands with the brief of the person who looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SpaceAutomationInBrief)]
pub enum FromSpace {
    /// The brief tells what it answers.
    Told,
    /// It would, but it comes after the brief: alone.
    After,
    /// Alone.
    Apart,
}

/// An automation of a shared space, as the brief of a member sees it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = BriefFromSpace)]
pub struct Listed {
    pub automation_id: Uuid,
    pub name: String,
    pub workspace_id: Uuid,
    /// The name of the space.
    pub space: String,
    pub stands: FromSpace,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct Shared {
    id: Uuid,
    name: String,
    workspace_id: Uuid,
    space: String,
    trigger: Trigger,
    schedule_kind: Option<String>,
    schedule: Option<String>,
    timezone: String,
    starts_at: OffsetDateTime,
    ends_at: Option<OffsetDateTime>,
    told: bool,
    in_brief: Option<bool>,
}

/// The same as `app_spaces_in_brief()`, for the person `$1`, whose brief the server prepares.
const OF_MEMBER: &str = "SELECT a.id, a.name, w.id AS workspace_id, w.name AS space, a.trigger, a.schedule_kind, a.schedule, a.timezone,
        a.starts_at, a.ends_at, coalesce(o.told, true) AS told, o.in_brief
   FROM automations a
   JOIN workspaces w ON w.id = a.workspace_id AND w.kind <> 'personal'
   JOIN memberships m ON m.workspace_id = w.id AND m.user_id = $1
   LEFT JOIN space_automation_told o ON o.automation_id = a.id AND o.user_id = $1
  WHERE a.action = 'agent_run' AND a.action_config -> 'for_space' = 'true'::jsonb";

impl Shared {
    /// Its times after an instant, each with that of the brief of the same day.
    fn met(&self, brief: &Meeting, after: OffsetDateTime) -> Vec<(OffsetDateTime, OffsetDateTime)> {
        if self.trigger != Trigger::Schedule {
            return Vec::new();
        }
        let (Some(kind), Some(schedule)) = (self.schedule_kind.as_deref(), self.schedule.as_deref()) else {
            return Vec::new();
        };
        Schedule::parse(kind, schedule, &self.timezone, to_jiff(self.starts_at))
            .map(|times| gather::met(&times, (self.starts_at, self.ends_at), brief, after))
            .unwrap_or_default()
    }

    /// Whether the person wants the brief that comes at `brief_at` to tell the one of `at`, the same day.
    fn wanted(&self, brief: &Meeting, at: OffsetDateTime, brief_at: OffsetDateTime) -> bool {
        self.told
            && self
                .in_brief
                .unwrap_or_else(|| brief.takes(self.workspace_id) && brief.reaches(at, brief_at))
    }

    /// Nothing when no brief can ever tell it: it follows no schedule, comes several times a day, or never on a day of the brief.
    fn stands(&self, brief: &Meeting, now: OffsetDateTime) -> Option<FromSpace> {
        let met = self.met(brief, now);
        if met.is_empty() {
            return None;
        }
        let mut wanted = met
            .iter()
            .filter(|(at, b)| self.wanted(brief, *at, *b))
            .peekable();
        Some(if wanted.peek().is_none() {
            FromSpace::Apart
        } else if wanted.any(|(at, b)| at <= b) {
            FromSpace::Told
        } else {
            FromSpace::After
        })
    }

    /// The brief that tells the one of `at`.
    fn told_at(&self, brief: &Meeting, at: OffsetDateTime) -> Option<OffsetDateTime> {
        self.met(brief, at - Duration::seconds(1))
            .into_iter()
            .find(|(t, b)| *t == at && t <= b && self.wanted(brief, *t, *b))
            .map(|(_, b)| b)
    }
}

/// The automations of the caller's shared spaces that a brief could tell, and how each stands with theirs.
pub(crate) async fn list(tx: &mut Tx, brief: &Meeting, now: OffsetDateTime) -> Result<Vec<Listed>, Error> {
    let rows: Vec<Shared> = sqlx::query_as("SELECT * FROM app_spaces_in_brief()")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .filter_map(|s| {
            Some(Listed {
                stands: s.stands(brief, now)?,
                automation_id: s.id,
                name: s.name,
                workspace_id: s.workspace_id,
                space: s.space,
            })
        })
        .collect())
}

/// The same with the brief the caller has now: nothing without one that is on.
pub async fn standing(tx: &mut Tx, now: OffsetDateTime) -> Result<Vec<Listed>, Error> {
    let me: Uuid = sqlx::query_scalar("SELECT app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    match gather::meeting(&mut **tx, me).await? {
        Some(brief) => list(tx, &brief, now).await,
        None => Ok(Vec::new()),
    }
}

/// The caller's brief tells what an automation of one of their spaces answers (`Some(true)`), never does (`Some(false)`), or does as it says
/// for what comes before it. It changes nothing for the other members.
pub async fn choose(
    tx: &mut Tx,
    space: Uuid,
    automation: Uuid,
    in_brief: Option<bool>,
    now: OffsetDateTime,
) -> Result<(), Error> {
    let kept = sqlx::query(
        "INSERT INTO space_automation_told (automation_id, user_id, tenant_id, in_brief)
         SELECT id, app_user(), app_tenant(), $3 FROM app_space_automations($1) WHERE id = $2
         ON CONFLICT (automation_id, user_id) DO UPDATE SET in_brief = $3,
               -- Who wants it in their brief wants to hear of it.
               told = space_automation_told.told OR coalesce($3, false)",
    )
    .bind(space)
    .bind(automation)
    .bind(in_brief)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if kept.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    if in_brief == Some(true) {
        let stands = standing(tx, now)
            .await?
            .into_iter()
            .find(|l| l.automation_id == automation);
        return match stands.map(|l| l.stands) {
            Some(FromSpace::Told) => Ok(()),
            Some(FromSpace::After) => Err(Error::field("in_brief", "after_brief")),
            _ => Err(Error::field("in_brief", "not_for_brief")),
        };
    }
    Ok(())
}

/// Checks the spaces the caller names: shared ones they are in.
pub(crate) async fn check(tx: &mut Tx, ids: &[Uuid]) -> Result<(), Error> {
    if ids.is_empty() {
        return Err(Error::field("space_ids", "required"));
    }
    if ids.len() > MOST_SPACES {
        return Err(Error::field("space_ids", "too_many"));
    }
    if mine(tx, ids).await?.len() != ids.len() {
        return Err(Error::field("space_ids", "invalid"));
    }
    Ok(())
}

/// Among these, the shared spaces the caller is still in.
pub(crate) async fn mine(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<Uuid>, Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        "SELECT id FROM workspaces WHERE id = ANY ($1) AND id = ANY (app_workspaces()) AND kind <> 'personal' ORDER BY name, id",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Keeps the notice of an answer for the brief of the person it is for. False: it is sent now, as always.
pub async fn hold(pool: &PgPool, run: Uuid, notice: &New<'_>, now: OffsetDateTime) -> Result<bool, Error> {
    let (Some(body), Some(dedup)) = (&notice.body, &notice.dedup_key) else {
        return Ok(false);
    };
    let due: Option<(Uuid, OffsetDateTime)> = sqlx::query_as(
        "SELECT ar.automation_id, ar.scheduled_for FROM runs r JOIN automation_runs ar ON ar.id = r.automation_run_id
         WHERE r.id = $1 AND r.status = 'succeeded' AND ar.trigger IN ('schedule', 'catch_up')",
    )
    .bind(run)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    let Some((automation, at)) = due else {
        return Ok(false);
    };
    let Some(brief) = gather::meeting(pool, notice.user_id).await? else {
        return Ok(false);
    };
    let shared: Option<Shared> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{OF_MEMBER} AND a.id = $2")))
        .bind(notice.user_id)
        .bind(automation)
        .fetch_optional(pool)
        .await
        .map_err(db_err)?;
    let Some((shared, brief_at)) = shared
        .and_then(|s| Some((s.told_at(&brief, at)?, s)))
        .map(|(b, s)| (s, b))
    else {
        return Ok(false);
    };
    if brief_at + WAITS < now {
        return Ok(false);
    }
    // Only for a brief that is to come: one that began already does not hear of it.
    let kept = sqlx::query(
        "INSERT INTO brief_answers (run_id, user_id, tenant_id, automation_id, workspace_id, brief_at, kind, title, body, subject,
                                    group_key, dedup_key)
         SELECT $1, $2, b.tenant_id, $3, $4, $5, $6, $7, $8, $9, $10, $11 FROM automations b
          WHERE b.id = $12
            AND (b.next_run_at <= $5
                 OR EXISTS (SELECT 1 FROM automation_runs r WHERE r.automation_id = b.id AND r.dedup_key = $13 AND r.status = 'queued'))
         ON CONFLICT (run_id, user_id) DO NOTHING",
    )
    .bind(run)
    .bind(notice.user_id)
    .bind(automation)
    .bind(shared.workspace_id)
    .bind(brief_at)
    .bind(notice.kind)
    .bind(&notice.title)
    .bind(body)
    .bind(&notice.subject)
    .bind(&notice.group_key)
    .bind(dedup)
    .bind(brief.automation)
    .bind(format!("at:{}", brief_at.unix_timestamp()))
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(kept.rows_affected() > 0)
}

/// When the brief of `brief_at` looks again, while an answer that it is to tell is being written. It ends: [`WAITS`].
pub(crate) async fn waits(
    pool: &PgPool,
    user: Uuid,
    brief: &Meeting,
    brief_at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<Option<OffsetDateTime>, Error> {
    if brief_at + WAITS <= now {
        return Ok(None);
    }
    let working: Vec<(Uuid, OffsetDateTime)> = sqlx::query_as(
        "SELECT ar.automation_id, ar.scheduled_for FROM automation_runs ar
           JOIN automations a ON a.id = ar.automation_id
           JOIN memberships m ON m.workspace_id = a.workspace_id AND m.user_id = $1
          WHERE ar.status IN ('queued', 'running') AND ar.trigger IN ('schedule', 'catch_up')
            AND ar.scheduled_for BETWEEN $2::timestamptz - interval '1 day' AND $2
            AND a.action_config -> 'for_space' = 'true'::jsonb",
    )
    .bind(user)
    .bind(brief_at)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    if working.is_empty() {
        return Ok(None);
    }
    let ids: Vec<Uuid> = working.iter().map(|(id, _)| *id).collect();
    let shared: Vec<Shared> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{OF_MEMBER} AND a.id = ANY ($2)")))
        .bind(user)
        .bind(&ids)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
    let comes = working.iter().any(|(id, at)| {
        shared
            .iter()
            .any(|s| s.id == *id && s.told_at(brief, *at) == Some(brief_at))
    });
    Ok(comes.then_some(now + Duration::minutes(1)))
}

/// What an automation of a space answered, as a brief quotes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Quoted {
    pub space: String,
    pub automation: String,
    pub answer: String,
}

/// What the run `run` of a brief quotes, in the order it was answered. Those left out are sent alone.
pub(crate) async fn take(
    pool: &PgPool,
    user: Uuid,
    brief_at: OffsetDateTime,
    run: Uuid,
) -> Result<Vec<Quoted>, Error> {
    let kept: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT b.run_id, w.name, a.name, b.body FROM brief_answers b
           JOIN workspaces w ON w.id = b.workspace_id
           JOIN automations a ON a.id = b.automation_id
           JOIN memberships m ON m.workspace_id = b.workspace_id AND m.user_id = b.user_id
           LEFT JOIN space_automation_told o ON o.automation_id = b.automation_id AND o.user_id = b.user_id
          WHERE b.user_id = $1 AND b.brief_at = $2 AND (b.brief_run_id IS NULL OR b.brief_run_id = $3)
            AND coalesce(o.told, true) AND o.in_brief IS DISTINCT FROM false
          ORDER BY b.created_at, b.run_id",
    )
    .bind(user)
    .bind(brief_at)
    .bind(run)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut left = MOST_CHARS;
    let (mut ids, mut out) = (Vec::new(), Vec::new());
    for (id, space, automation, body) in kept {
        let answer = clip(&body);
        let long = answer.chars().count();
        if out.len() >= MOST || long > left {
            continue;
        }
        left -= long;
        ids.push(id);
        out.push(Quoted {
            space,
            automation,
            answer,
        });
    }
    if !ids.is_empty() {
        sqlx::query("UPDATE brief_answers SET brief_run_id = $3 WHERE user_id = $1 AND run_id = ANY ($2)")
            .bind(user)
            .bind(&ids)
            .bind(run)
            .execute(pool)
            .await
            .map_err(db_err)?;
    }
    Ok(out)
}

fn clip(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= ONE {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(ONE - 1).collect();
    out.push('…');
    out
}

#[derive(sqlx::FromRow)]
struct Held {
    run_id: Uuid,
    user_id: Uuid,
    kind: String,
    title: String,
    body: String,
    subject: Value,
    group_key: Option<String>,
    dedup_key: String,
    /// The brief told it.
    quoted: bool,
    /// They are still in the space, and want to hear of it.
    wanted: bool,
}

/// Lets go of what was kept: the brief quoted it, or it did not come in the end and the notice is sent alone. A brief that is paused,
/// removed, or turned off for the instance sends it within a minute.
pub async fn release(pool: &PgPool, briefs: bool, now: OffsetDateTime) -> Result<u64, Error> {
    let over: Vec<Held> = sqlx::query_as(
        "SELECT b.run_id, b.user_id, b.kind, b.title, b.body, b.subject, b.group_key, b.dedup_key,
                r.status IS NOT DISTINCT FROM 'succeeded' AS quoted,
                m.user_id IS NOT NULL AND coalesce(o.told, true) AS wanted
           FROM brief_answers b
           LEFT JOIN automation_runs r ON r.id = b.brief_run_id
           LEFT JOIN memberships m ON m.workspace_id = b.workspace_id AND m.user_id = b.user_id
           LEFT JOIN space_automation_told o ON o.automation_id = b.automation_id AND o.user_id = b.user_id
          WHERE r.status IN ('succeeded', 'failed', 'skipped', 'cancelled')
             OR (r.id IS NULL
                 AND (NOT $1 OR b.brief_at < $2
                      OR NOT EXISTS (SELECT 1 FROM automations a WHERE a.user_id = b.user_id AND a.purpose = 'brief' AND a.status = 'active')))
          ORDER BY b.created_at LIMIT 200",
    )
    .bind(briefs)
    .bind(now - GIVEN_UP)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut sent = 0;
    for h in over {
        if !h.quoted && h.wanted {
            bragnan_notify::notify_system(
                pool,
                New {
                    user_id: h.user_id,
                    kind: &h.kind,
                    title: h.title,
                    body: Some(h.body),
                    subject: h.subject,
                    priority: Priority::Normal,
                    group_key: h.group_key,
                    // Sent once, even when what follows here does not happen.
                    dedup_key: Some(h.dedup_key),
                },
            )
            .await?;
            sent += 1;
        }
        sqlx::query("DELETE FROM brief_answers WHERE run_id = $1 AND user_id = $2")
            .bind(h.run_id)
            .bind(h.user_id)
            .execute(pool)
            .await
            .map_err(db_err)?;
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;
    use time::macros::datetime;

    const NOW: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);
    const CLUB: Uuid = Uuid::from_u128(7);

    /// A brief at 07:30 in Paris, on weekdays.
    fn brief(more: Value) -> Meeting {
        let mut kept = json!({ "time": "07:30", "days": ["MO", "TU", "WE", "TH", "FR"], "reads": ["tasks"], "gathers": "one_hour" });
        kept.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        Meeting::of(Uuid::nil(), &json!({ "brief": kept }), "Europe/Paris").unwrap()
    }

    fn calendar(schedule: &str) -> Shared {
        Shared {
            id: Uuid::nil(),
            name: "Club calendar".into(),
            workspace_id: CLUB,
            space: "The club".into(),
            trigger: Trigger::Schedule,
            schedule_kind: Some("cron".into()),
            schedule: Some(schedule.into()),
            timezone: "Europe/Paris".into(),
            starts_at: datetime!(2027-01-01 00:00 UTC),
            ends_at: None,
            told: true,
            in_brief: None,
        }
    }

    #[test]
    fn what_comes_before_the_brief_is_told_there_and_what_comes_after_is_not() {
        let of = |schedule: &str| calendar(schedule).stands(&brief(json!({})), NOW);
        assert_eq!(of("0 7 * * *"), Some(FromSpace::Told));
        assert_eq!(of("30 7 * * *"), Some(FromSpace::Told), "at the same time");
        assert_eq!(of("0 8 * * *"), Some(FromSpace::After));
        assert_eq!(of("0 5 * * *"), Some(FromSpace::Apart), "too far");
        assert_eq!(of("0 7 * * 0"), None, "never on a day of the brief");
        assert_eq!(of("0 6,7 * * *"), None, "several times a day");
        let mut follows = calendar("0 7 * * *");
        follows.trigger = Trigger::Event;
        assert_eq!(follows.stands(&brief(json!({})), NOW), None);
    }

    #[test]
    fn each_person_chooses_the_spaces_and_the_automations() {
        let seven = calendar("0 7 * * *");
        let stands = |more: Value| seven.stands(&brief(more), NOW);
        assert_eq!(stands(json!({ "spaces": "all" })), Some(FromSpace::Told));
        assert_eq!(stands(json!({ "spaces": "none" })), Some(FromSpace::Apart));
        assert_eq!(
            stands(json!({ "spaces": "only", "space_ids": [CLUB] })),
            Some(FromSpace::Told)
        );
        assert_eq!(
            stands(json!({ "spaces": "only", "space_ids": [Uuid::nil()] })),
            Some(FromSpace::Apart)
        );
        assert_eq!(stands(json!({ "gathers": "chosen" })), Some(FromSpace::Apart));

        // What is chosen for one automation wins, and nobody hears in the brief of what they do not want to hear of.
        let with = |in_brief, told| {
            let one = Shared {
                in_brief,
                told,
                ..seven.clone()
            };
            one.stands(&brief(json!({ "gathers": "chosen", "spaces": "none" })), NOW)
        };
        assert_eq!(with(Some(true), true), Some(FromSpace::Told));
        assert_eq!(with(Some(true), false), Some(FromSpace::Apart));
        let apart = Shared {
            in_brief: Some(false),
            ..seven.clone()
        };
        assert_eq!(apart.stands(&brief(json!({})), NOW), Some(FromSpace::Apart));
    }

    #[test]
    fn an_answer_is_kept_for_the_brief_of_its_day() {
        let b = brief(json!({}));
        let monday = datetime!(2027-01-11 06:00 UTC);
        assert_eq!(
            calendar("0 7 * * *").told_at(&b, monday),
            Some(datetime!(2027-01-11 06:30 UTC))
        );
        assert_eq!(
            calendar("0 7 * * *").told_at(&b, monday - Duration::days(1)),
            None
        );
        assert_eq!(
            calendar("0 8 * * *").told_at(&b, datetime!(2027-01-11 07:00 UTC)),
            None
        );
    }

    #[test]
    fn a_long_answer_is_cut_where_it_is_quoted() {
        assert_eq!(clip("  short "), "short");
        let cut = clip(&"a".repeat(ONE + 5));
        assert_eq!(cut.chars().count(), ONE);
        assert!(cut.ends_with('…'));
    }
}
