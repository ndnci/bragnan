//! The limits that stop a person again and again (ADR-0223). When the same limit of the instance stopped
//! several of their requests, a better value is proposed once, made from what those requests used: someone whose
//! role covers it accepts it, anyone else sends it to the administrators. Nothing changes by itself, and the
//! budgets and times people give their own requests are never touched.

use std::collections::BTreeMap;

use bragnan_core::config::{RequestLimits, RunLimits};
use bragnan_core::error::Error;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_settings::catalog::{self, Kind, Unit};
use serde::Serialize;
use uuid::Uuid;

use crate::habits::{From, Proposal, ProposalKind, learns};

/// Requests stopped by the same limit before a better one is proposed.
const STOPPED: usize = 3;
/// How far back they are looked at.
const DAYS: i32 = 7;
/// The latest ones looked at.
const LOOKED_AT: i64 = 60;
/// The fields of [`RunLimits`] that stop a request, with why it stops.
const FIELDS: [(&str, &str); 4] = [
    ("turns", "max_steps"),
    ("actions", "max_tool_calls"),
    ("ktokens", "budget_exceeded"),
    ("minutes", "time_limit"),
];

/// One field of the setting, what it is and what it would become.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct LimitRaise {
    /// `turns`, `actions`, `ktokens` (thousands of tokens) or `minutes`.
    pub field: String,
    pub now: u32,
    pub then: u32,
    /// What the instance accepts.
    pub min: u32,
    pub max: u32,
}

/// Better limits, made from what the stopped requests used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct LimitAdvice {
    /// The setting of the instance: `request_limits`, or `research` for deep research.
    pub unit: String,
    /// Why the requests stopped, as `stop_reason` says it.
    pub reason: String,
    /// The one that stopped them first, then those they would have met next.
    pub changes: Vec<LimitRaise>,
    /// The latest request it stopped.
    pub run_id: Uuid,
    /// This person's role does not cover the setting: accepting asks the administrators.
    pub asks: bool,
}

#[derive(sqlx::FromRow)]
struct Stopped {
    id: Uuid,
    /// It had the limits of deep research.
    research: bool,
    limits_met: Vec<String>,
    /// The time was the person's own.
    own_time: bool,
    turns: i64,
    actions: i64,
    ktokens: i64,
    minutes: i64,
}

impl Stopped {
    fn used(&self, field: &str) -> u32 {
        let n = match field {
            "turns" => self.turns,
            "actions" => self.actions,
            "ktokens" => self.ktokens,
            _ => self.minutes,
        };
        u32::try_from(n.max(0)).unwrap_or(u32::MAX)
    }
}

fn now(limits: &RunLimits, field: &str) -> Option<u32> {
    match field {
        "turns" => Some(limits.turns),
        "actions" => Some(limits.actions),
        "ktokens" => u32::try_from(limits.tokens / 1000).ok(),
        _ => limits.minutes,
    }
}

fn bounds(unit: &Unit, field: &str) -> Option<(u32, u32)> {
    match unit.field(field)?.kind {
        Kind::Number { min, max, .. } => Some((u32::try_from(min).ok()?, u32::try_from(max).ok()?)),
        _ => None,
    }
}

/// A number people would choose: 18 is 20, 63 is 65, 630 is 650.
fn round(n: u32) -> u32 {
    let mut step = 5;
    while n / step >= 20 {
        step *= 10;
    }
    n.div_ceil(step).saturating_mul(step)
}

/// What a limit would become: a quarter more than the most that was used, half as much again at least when it
/// is the one that stopped them, five times what it is at most.
fn better(now: u32, used: u32, stopped: bool, max: u32) -> u32 {
    let wide = used.saturating_add(used / 4);
    let least = if stopped {
        now.saturating_add(now.div_ceil(2))
    } else {
        now
    };
    round(wide.max(least).min(now.saturating_mul(5))).min(max)
}

fn advice(limits: &RequestLimits, runs: &[Stopped], research: bool, asks: bool) -> Vec<(LimitAdvice, usize)> {
    let id = if research { "research" } else { "request_limits" };
    let Some(unit) = catalog::unit(id) else {
        return Vec::new();
    };
    let of = limits.of(research);
    let mut out = Vec::new();
    for (main, reason) in FIELDS {
        let Some(limit) = now(&of, main) else {
            continue;
        };
        let met: Vec<&Stopped> = runs
            .iter()
            .filter(|r| r.research == research && r.limits_met.iter().any(|m| m == reason))
            .filter(|r| !(r.own_time && reason == "time_limit"))
            // What it is now would have let the others go on.
            .filter(|r| r.used(main) >= limit)
            .collect();
        let (Some(latest), true) = (met.first(), met.len() >= STOPPED) else {
            continue;
        };
        let raise = |field: &str| {
            let (min, max) = bounds(unit, field)?;
            let now = now(&of, field)?;
            let used = met.iter().map(|r| r.used(field)).max().unwrap_or(0);
            let then = better(now, used, field == main, max);
            (then > now).then(|| LimitRaise {
                field: field.to_owned(),
                now,
                then,
                min,
                max,
            })
        };
        // At its most already, nothing better can be proposed.
        let Some(first) = raise(main) else {
            continue;
        };
        let mut changes = vec![first];
        changes.extend(
            FIELDS
                .iter()
                .filter(|(f, _)| *f != main)
                .filter_map(|(f, _)| raise(f)),
        );
        out.push((
            LimitAdvice {
                unit: id.to_owned(),
                reason: reason.to_owned(),
                changes,
                run_id: latest.id,
                asks,
            },
            met.len(),
        ));
    }
    out
}

/// Better limits for those that stopped this person's requests again and again, unless they said no to
/// them as they are now.
pub async fn proposals(tx: &mut Tx, limits: &RequestLimits) -> Result<Vec<Proposal>, Error> {
    if !learns(tx, From::Limits).await? {
        return Ok(Vec::new());
    }
    let runs: Vec<Stopped> = sqlx::query_as(
        "SELECT r.id, (coalesce(r.research, '') IN ('person', 'agent') OR coalesce(r.purpose, '') = $1) AS research,
                r.limits_met, r.time_limit_min IS NOT NULL AS own_time,
                (SELECT count(*) FROM run_turns t WHERE t.run_id = r.id AND t.message ->> 'role' = 'assistant')
                    AS turns,
                (SELECT count(*) FROM run_turns t, jsonb_array_elements(t.message -> 'parts') p
                  WHERE t.run_id = r.id AND p ->> 'type' = 'tool_call') AS actions,
                (SELECT coalesce(sum(u.tokens_in + u.tokens_out - u.cached_tokens * 9 / 10), 0)::bigint / 1000
                   FROM runs x JOIN usage_records u ON u.run_id = x.id AND u.tenant_id = x.tenant_id
                        AND u.user_id = x.user_id AND u.created_at >= r.created_at
                  WHERE x.id = r.id OR x.parent_run_id = r.id) AS ktokens,
                r.worked_ms / 60000 AS minutes
           FROM runs r JOIN conversations v ON v.id = r.conversation_id AND v.private IS NULL
          WHERE r.user_id = app_user() AND r.parent_run_id IS NULL AND r.limits_met <> '{}'
            AND r.created_at > now() - make_interval(days => $2)
          ORDER BY r.created_at DESC LIMIT $3",
    )
    .bind(crate::moving::MOVING)
    .bind(DAYS)
    .bind(LOOKED_AT)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    if runs.len() < STOPPED {
        return Ok(Vec::new());
    }
    let covers = bragnan_db::capabilities(tx).await?;
    let answered: Vec<String> =
        sqlx::query_scalar("SELECT key FROM habit_answers WHERE user_id = app_user() AND kind = 'limit'")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok([false, true]
        .into_iter()
        .flat_map(|research| {
            let asks = catalog::unit("request_limits").is_none_or(|u| !covers.has(u.capability()));
            advice(limits, &runs, research, asks)
        })
        .filter_map(|(advice, times)| {
            let first = advice.changes.first()?;
            // The value is part of what they answer: another one is another question.
            let key = format!("{}.{}:{}", advice.unit, first.field, first.now);
            (!answered.contains(&key)).then(|| Proposal {
                kind: ProposalKind::Limit,
                key,
                title: None,
                times: i64::try_from(times).unwrap_or(i64::MAX),
                limit: Some(advice),
            })
        })
        .collect())
}

/// What accepting it writes: the values proposed, or those the person put in their place.
pub fn wanted(
    advice: &LimitAdvice,
    typed: &BTreeMap<String, u32>,
) -> Result<BTreeMap<String, String>, Error> {
    if let Some(other) = typed
        .keys()
        .find(|f| !advice.changes.iter().any(|c| c.field == **f))
    {
        return Err(Error::field(other, "unknown"));
    }
    advice
        .changes
        .iter()
        .map(|c| {
            let value = typed.get(&c.field).copied().unwrap_or(c.then);
            if !(c.min..=c.max).contains(&value) {
                return Err(Error::field(&c.field, "invalid"));
            }
            Ok((c.field.clone(), value.to_string()))
        })
        .collect()
}

/// The person answered: it is not proposed again while the limit is what it was.
pub async fn answered(tx: &mut Tx, scope: Scope, key: &str, accept: bool) -> Result<(), Error> {
    crate::habits::kept(tx, scope, ProposalKind::Limit, key, accept).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn run(turns: i64, actions: i64, ktokens: i64, met: &str) -> Stopped {
        Stopped {
            id: Uuid::now_v7(),
            research: false,
            limits_met: vec![met.into()],
            own_time: false,
            turns,
            actions,
            ktokens,
            minutes: 3,
        }
    }

    #[test]
    fn numbers_people_would_choose() {
        assert_eq!(
            [3, 18, 63, 101, 630, 2_001].map(round),
            [5, 20, 65, 150, 650, 2_500]
        );
        // Half as much again at least, five times at most, never past what the instance accepts.
        assert_eq!(better(12, 12, true, 200), 20);
        assert_eq!(better(12, 48, true, 200), 60);
        assert_eq!(better(12, 900, true, 200), 60);
        assert_eq!(better(180, 180, true, 200), 200);
        assert_eq!(better(40, 10, false, 2_000), 40, "it was not in the way");
    }

    #[test]
    fn three_requests_stopped_by_the_same_limit() {
        let limits = RequestLimits::DEFAULT;
        let steps = || run(24, 38, 120, "max_steps");
        assert!(advice(&limits, &[steps(), steps()], false, false).is_empty());
        let runs = [steps(), run(12, 5, 20, "max_tool_calls"), steps(), steps()];
        let [(found, times)] = &advice(&limits, &runs, false, true)[..] else {
            panic!("one limit is proposed");
        };
        assert_eq!(
            (*times, found.reason.as_str(), found.asks),
            (3, "max_steps", true)
        );
        assert_eq!(found.run_id, runs[0].id);
        // The actions come along: the next stop would have been there.
        let raised: Vec<_> = found
            .changes
            .iter()
            .map(|c| (c.field.as_str(), c.now, c.then))
            .collect();
        assert_eq!(raised, [("turns", 12, 30), ("actions", 40, 50)]);
        assert!(
            advice(&limits, &runs, true, false).is_empty(),
            "not a deep research"
        );
        // Raised since: what stopped them would not any more.
        let mut wider = limits;
        wider.ordinary.turns = 30;
        assert!(advice(&wider, &runs, false, false).is_empty());
    }

    #[test]
    fn the_time_people_give_is_theirs() {
        let mut runs: Vec<Stopped> = (0..3).map(|_| run(9, 9, 9, "time_limit")).collect();
        for r in &mut runs {
            (r.research, r.minutes) = (true, 120);
        }
        assert_eq!(advice(&RequestLimits::DEFAULT, &runs, true, false).len(), 1);
        runs[1].own_time = true;
        assert!(advice(&RequestLimits::DEFAULT, &runs, true, false).is_empty());
    }

    #[test]
    fn other_values_stay_in_the_bounds() {
        let runs: Vec<Stopped> = (0..3).map(|_| run(24, 5, 20, "max_steps")).collect();
        let (found, _) = advice(&RequestLimits::DEFAULT, &runs, false, false).remove(0);
        let typed = |field: &str, n: u32| BTreeMap::from([(field.to_owned(), n)]);
        assert_eq!(wanted(&found, &BTreeMap::new()).unwrap()["turns"], "30");
        assert_eq!(wanted(&found, &typed("turns", 50)).unwrap()["turns"], "50");
        assert!(wanted(&found, &typed("turns", 201)).is_err());
        assert!(wanted(&found, &typed("helpers", 5)).is_err());
    }
}
