//! How much one instance may send to the public catalog (ADR-0076).
//!
//! The catalog is reviewed by people: every publication costs them time. An instance where anyone
//! can sign up must not become a way to flood them, so publishing is for administrators unless an
//! administrator opens it to everyone, and each person and the instance as a whole have quotas.
//! The catalog applies its own limits to each instance key on top (bragnan-cloud): this is the
//! first of two doors, the one the instance's administrators control.
//!
//! The numbers follow what app stores ask of a developer (a handful of submissions a day, a short
//! queue waiting for review), scaled down for one person:
//!
//! | Who | In 24 hours | Waiting for review |
//! |---|---|---|
//! | one person | [`PERSON_PER_DAY`] | [`PERSON_PENDING`] |
//! | the instance | [`INSTANCE_PER_DAY`] | [`INSTANCE_PENDING`] |
//!
//! A refusal carries a field error on `app` the interface translates: `publishing_off`,
//! `publishing_admins_only`, `person_daily_limit`, `person_pending_limit`, `instance_daily_limit`,
//! `instance_pending_limit`. Its message says when the next one is allowed, when that is known.

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

pub const PERSON_PER_DAY: usize = 3;
pub const PERSON_PENDING: i32 = 3;
pub const INSTANCE_PER_DAY: usize = 10;
pub const INSTANCE_PENDING: i32 = 10;
/// Submissions to the registry this instance serves (ADR-0020), per person, that reached its
/// reviewers (one the automatic checks refused cost them nothing, and fixing it is how a package
/// gets right). An administrator's own are not counted: they review them.
pub const SUBMISSIONS_PER_DAY: i64 = 10;
pub const SUBMISSIONS_PENDING: i64 = 3;

/// Who may send apps to the catalog (Administration → Apps).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Publishers {
    Admins,
    Everyone,
    Nobody,
}

impl Publishers {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "admins" => Some(Self::Admins),
            "everyone" => Some(Self::Everyone),
            "nobody" => Some(Self::Nobody),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admins => "admins",
            Self::Everyone => "everyone",
            Self::Nobody => "nobody",
        }
    }

    /// Whether this person may publish at all (quotas aside).
    pub fn allows(self, admin: bool) -> bool {
        match self {
            Self::Admins => admin,
            Self::Everyone => true,
            Self::Nobody => false,
        }
    }
}

pub async fn publishers(tx: &mut Tx) -> Result<Publishers, Error> {
    let s: String = sqlx::query_scalar("SELECT apps_publishers FROM instance_settings")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Publishers::parse(&s).ok_or_else(|| Error::new(ErrorKind::Internal, "unknown publishing policy"))
}

/// What the instance's publications look like now, for [`check`].
#[derive(Debug, Clone, Default)]
pub struct Counts {
    /// The caller's publications of the last 24 hours, oldest first.
    pub mine_recent: Vec<OffsetDateTime>,
    pub mine_pending: i32,
    /// The instance's, oldest first.
    pub all_recent: Vec<OffsetDateTime>,
    pub all_pending: i32,
}

pub async fn counts(tx: &mut Tx) -> Result<Counts, Error> {
    let (mine_recent, mine_pending, all_recent, all_pending): (
        Vec<OffsetDateTime>,
        i32,
        Vec<OffsetDateTime>,
        i32,
    ) = sqlx::query_as("SELECT * FROM app_publish_counts()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(Counts {
        mine_recent,
        mine_pending,
        all_recent,
        all_pending,
    })
}

fn refused(code: &str, message: String) -> Error {
    let mut e = Error::new(ErrorKind::RateLimited, message);
    e.fields = vec![FieldError {
        field: "app".into(),
        code: code.into(),
    }];
    e
}

/// When a day quota frees a place: 24 hours after the publication that has to leave the window.
fn next_place(recent: &[OffsetDateTime], limit: usize) -> Option<OffsetDateTime> {
    recent
        .len()
        .checked_sub(limit)
        .and_then(|i| recent.get(i))
        .map(|t| *t + Duration::hours(24))
}

fn after(t: Option<OffsetDateTime>) -> String {
    t.and_then(|t| t.format(&Rfc3339).ok())
        .map(|t| format!(" The next one is possible after {t}."))
        .unwrap_or_default()
}

/// Refuses a publication the policy or a quota does not allow, the policy first.
pub fn check(publishers: Publishers, admin: bool, c: &Counts) -> Result<(), Error> {
    if publishers == Publishers::Nobody {
        return Err(Error::field("app", "publishing_off"));
    }
    if !publishers.allows(admin) {
        return Err(Error::field("app", "publishing_admins_only"));
    }
    if c.mine_pending >= PERSON_PENDING {
        return Err(refused(
            "person_pending_limit",
            format!("{PERSON_PENDING} of your apps are already waiting for review."),
        ));
    }
    if c.mine_recent.len() >= PERSON_PER_DAY {
        return Err(refused(
            "person_daily_limit",
            format!(
                "You sent {PERSON_PER_DAY} apps in the last 24 hours.{}",
                after(next_place(&c.mine_recent, PERSON_PER_DAY))
            ),
        ));
    }
    if c.all_pending >= INSTANCE_PENDING {
        return Err(refused(
            "instance_pending_limit",
            format!("{INSTANCE_PENDING} apps from this instance are already waiting for review."),
        ));
    }
    if c.all_recent.len() >= INSTANCE_PER_DAY {
        return Err(refused(
            "instance_daily_limit",
            format!(
                "This instance sent {INSTANCE_PER_DAY} apps in the last 24 hours.{}",
                after(next_place(&c.all_recent, INSTANCE_PER_DAY))
            ),
        ));
    }
    Ok(())
}

/// Checks a publication by the caller, under a lock that holds until `tx` ends: two at once cannot
/// both take the last place. Keep `tx` open until the publication is stored.
pub async fn check_publication(tx: &mut Tx) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('bragnan.app_publish'))")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let admin: bool = sqlx::query_scalar("SELECT app_is_instance_admin()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let publishers = publishers(tx).await?;
    let c = counts(tx).await?;
    check(publishers, admin, &c)
}

/// Checks a submission to the registry this instance serves: per person, administrators aside.
pub async fn check_submission(tx: &mut Tx) -> Result<(), Error> {
    let (admin, day, pending): (bool, i64, i64) = sqlx::query_as(
        "SELECT app_is_instance_admin(),
                count(*) FILTER (WHERE created_at > now() - interval '24 hours'
                                 AND NOT (status = 'rejected' AND reviewed_by IS NULL)),
                count(*) FILTER (WHERE status = 'pending')
         FROM registry_submissions WHERE submitted_by = app_user()",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if admin {
        return Ok(());
    }
    if pending >= SUBMISSIONS_PENDING {
        return Err(refused(
            "person_pending_limit",
            format!("{SUBMISSIONS_PENDING} of your submissions are already waiting for review."),
        ));
    }
    if day >= SUBMISSIONS_PER_DAY {
        return Err(refused(
            "person_daily_limit",
            format!("{SUBMISSIONS_PER_DAY} of your packages reached the reviewers in the last 24 hours."),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours_ago: i64) -> OffsetDateTime {
        OffsetDateTime::now_utc() - Duration::hours(hours_ago)
    }

    fn code(r: Result<(), Error>) -> String {
        r.err()
            .and_then(|e| e.fields.first().map(|f| f.code.clone()))
            .unwrap_or_default()
    }

    #[test]
    fn the_policy_comes_first() {
        let none = Counts::default();
        assert_eq!(code(check(Publishers::Nobody, true, &none)), "publishing_off");
        assert_eq!(
            code(check(Publishers::Admins, false, &none)),
            "publishing_admins_only"
        );
        assert!(check(Publishers::Admins, true, &none).is_ok());
        assert!(check(Publishers::Everyone, false, &none).is_ok());
    }

    #[test]
    fn a_person_has_a_day_quota_and_a_queue() {
        let mut c = Counts {
            mine_recent: vec![at(20), at(10), at(1)],
            ..Counts::default()
        };
        c.all_recent = c.mine_recent.clone();
        let e = check(Publishers::Everyone, false, &c).expect_err("over the daily limit");
        assert_eq!(e.kind, ErrorKind::RateLimited);
        assert_eq!(e.fields[0].code, "person_daily_limit");
        // The oldest leaves the window four hours from now.
        assert!(
            e.message.contains("The next one is possible after"),
            "{}",
            e.message
        );
        let c = Counts {
            mine_pending: PERSON_PENDING,
            ..Counts::default()
        };
        assert_eq!(
            code(check(Publishers::Everyone, false, &c)),
            "person_pending_limit"
        );
        // Administrators have the same quotas: they are people too.
        assert_eq!(code(check(Publishers::Admins, true, &c)), "person_pending_limit");
    }

    #[test]
    fn the_instance_has_its_own() {
        let c = Counts {
            all_recent: (0..INSTANCE_PER_DAY as i64).map(at).collect(),
            ..Counts::default()
        };
        assert_eq!(
            code(check(Publishers::Everyone, false, &c)),
            "instance_daily_limit"
        );
        let c = Counts {
            all_pending: INSTANCE_PENDING,
            ..Counts::default()
        };
        assert_eq!(
            code(check(Publishers::Everyone, false, &c)),
            "instance_pending_limit"
        );
        let c = Counts {
            all_recent: (0..INSTANCE_PER_DAY as i64 - 1).map(at).collect(),
            all_pending: INSTANCE_PENDING - 1,
            ..Counts::default()
        };
        assert!(check(Publishers::Everyone, false, &c).is_ok());
    }

    #[test]
    fn the_next_place_is_a_day_after_the_one_that_leaves() {
        let recent = [at(20), at(10), at(1)];
        let next = next_place(&recent, 3).expect("a place frees up");
        assert!((next - (recent[0] + Duration::hours(24))).is_zero());
        assert_eq!(next_place(&recent[..2], 3), None);
    }
}
