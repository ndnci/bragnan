//! Notifications that are read by themselves: once what they ask for is decided, or what they tell is
//! seen, wherever that happened. Each person can turn it off (`Settings::follow`).

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use uuid::Uuid;

/// When a notification has nothing left to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// Once what it is about has been opened.
    Opened,
    /// Once what it asks for is decided: opening it is not an answer.
    Settled,
}

/// Every kind of notification and its rule, in order. A kind that is not here is never read by itself:
/// a test refuses it.
pub const KINDS: &[(&str, Follow)] = &[
    ("app.notification", Follow::Opened),
    ("approval.api", Follow::Settled),
    ("approval.mcp", Follow::Settled),
    ("approval.requested", Follow::Settled),
    ("apps.new_version", Follow::Opened),
    ("apps.publication_settled", Follow::Opened),
    ("apps.request", Follow::Settled),
    ("apps.request_settled", Follow::Opened),
    ("automation.approval", Follow::Settled),
    ("automation.budget", Follow::Opened),
    ("automation.failed", Follow::Opened),
    ("automation.in_brief", Follow::Opened),
    ("automation.notice", Follow::Opened),
    ("automation.paused", Follow::Opened),
    ("automation.proposal", Follow::Settled),
    ("automation.result", Follow::Opened),
    ("automation.wake_limit", Follow::Opened),
    ("call.over", Follow::Opened),
    ("file.comment", Follow::Opened),
    ("file.quarantined", Follow::Opened),
    ("github.assigned", Follow::Opened),
    ("github.installation_removed", Follow::Opened),
    ("github.mentioned", Follow::Opened),
    ("github.review_requested", Follow::Opened),
    ("goal.paused", Follow::Opened),
    ("goal.reached", Follow::Opened),
    ("home.shared", Follow::Opened),
    ("import.copy", Follow::Opened),
    ("instance.domain_failing", Follow::Opened),
    ("instance.domain_former", Follow::Opened),
    ("instance.feature_request", Follow::Settled),
    ("instance.feature_settled", Follow::Opened),
    ("instance.limit_reached", Follow::Opened),
    ("instance.sandbox_limits", Follow::Opened),
    ("instance.sandbox_off", Follow::Opened),
    ("instance.security", Follow::Opened),
    ("instance.setting_request", Follow::Settled),
    ("instance.setting_settled", Follow::Opened),
    ("instance.slow_request", Follow::Opened),
    ("instance.strain", Follow::Opened),
    ("instance.terminal", Follow::Opened),
    ("instance.update", Follow::Opened),
    ("memory.found", Follow::Opened),
    ("memory.tidy", Follow::Opened),
    ("models.ending", Follow::Opened),
    ("page.shared", Follow::Opened),
    ("person.birthday", Follow::Opened),
    ("person.birthday_soon", Follow::Opened),
    ("registry.decision", Follow::Opened),
    ("registry.submission", Follow::Settled),
    ("reminder.due", Follow::Opened),
    ("run.limit", Follow::Settled),
    ("run.stopped_by_admin", Follow::Opened),
    ("skill.learned", Follow::Opened),
    ("space.answered", Follow::Opened),
    ("space.invited", Follow::Settled),
    ("task.assigned", Follow::Opened),
    ("task.reminder", Follow::Opened),
    ("task.unfinished", Follow::Opened),
    ("task.worked", Follow::Opened),
    ("training.finished", Follow::Opened),
    ("turn.yours", Follow::Opened),
];

/// The rule of a kind.
pub fn rule(kind: &str) -> Option<Follow> {
    KINDS
        .binary_search_by_key(&kind, |(k, _)| k)
        .ok()
        .map(|i| KINDS[i].1)
}

/// The kinds that wait for a decision of the person: the only ones said again (`crate::reminders`).
pub fn wait_for_an_answer() -> Vec<&'static str> {
    KINDS
        .iter()
        .filter(|(_, f)| *f == Follow::Settled)
        .map(|(k, _)| *k)
        .collect()
}

/// Unread, of someone who did not turn this off.
const WAITS: &str = "read_at IS NULL AND coalesce(
    (SELECT s.follow FROM notification_settings s WHERE s.user_id = notifications.user_id), true)";

/// Decided: read, unless the person marks them by themselves, and never said again in any case.
fn decided(about: &str) -> String {
    format!(
        "UPDATE notifications SET settled = true, next_reminder_at = NULL,
                read_at = CASE WHEN {WAITS} THEN now() ELSE read_at END
          WHERE {about} AND (NOT settled OR {WAITS})"
    )
}

/// What the caller was told about has been answered: its notifications are read. `key`: their
/// `dedup_key`, or what comes before its last part (`approval.api:{id}` for all those about one connection).
pub async fn settled(tx: &mut Tx, key: &str) -> Result<(), Error> {
    sqlx::query(sqlx::AssertSqlSafe(decided(
        "user_id = app_user() AND (dedup_key = $1 OR starts_with(dedup_key, $1 || ':'))",
    )))
    .bind(key)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// The same for those of one kind about one thing, whose key does not name it.
pub async fn settled_about(tx: &mut Tx, kind: &str, id: Uuid) -> Result<(), Error> {
    sqlx::query(sqlx::AssertSqlSafe(decided(
        "user_id = app_user() AND kind = $1 AND subject ->> 'id' = $2",
    )))
    .bind(kind)
    .bind(id.to_string())
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// A request was stopped: the questions it asked have no answer to wait for.
pub async fn settled_run(tx: &mut Tx, run: Uuid) -> Result<(), Error> {
    sqlx::query(sqlx::AssertSqlSafe(decided(
        "user_id = app_user() AND kind = 'approval.requested' AND subject ->> 'run_id' = $1",
    )))
    .bind(run.to_string())
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// Several people were asked and one answered: nobody else has to. `keys`: whole `dedup_key`s. With the
/// system's pool, since these notifications belong to others too.
pub async fn settled_for_everyone<'e, E>(exec: E, keys: &[String]) -> Result<(), Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query(sqlx::AssertSqlSafe(decided("dedup_key = ANY ($1)")))
        .bind(keys)
        .execute(exec)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// The caller opened something: what they were told about it is read, except what still waits for a
/// decision. `subject`: its kind in a notification (`task`, `automation`, `settings`…); `id`: what it names,
/// the address of a page elsewhere, or nothing when there is only one (`health`). Returns how many.
pub async fn opened(tx: &mut Tx, subject: &str, id: Option<&str>) -> Result<u64, Error> {
    let kinds: Vec<&str> = KINDS
        .iter()
        .filter(|(_, f)| *f == Follow::Opened)
        .map(|(k, _)| *k)
        .collect();
    // Seen where it happened: it is not a kind of message nobody opens (ADR-0134).
    let read: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "WITH read AS (
             UPDATE notifications SET read_at = now()
              WHERE user_id = app_user() AND kind = ANY ($1)
                AND subject ->> 'kind' = $2
                AND coalesce(subject ->> 'id', subject ->> 'url') IS NOT DISTINCT FROM $3 AND {WAITS}
             RETURNING kind),
         seen AS (
             UPDATE notification_habits SET ignored = 0
              WHERE user_id = app_user() AND kind IN (SELECT kind FROM read))
         SELECT count(*) FROM read"
    )))
    .bind(kinds)
    .bind(subject)
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(read.unsigned_abs())
}

/// This version is installed: nobody needs to hear that it, or an older one, exists.
pub async fn installed<'e, E>(exec: E, version: &str) -> Result<(), Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r"UPDATE notifications SET read_at = now()
           WHERE kind = 'instance.update' AND {WAITS}
             AND $1 ~ '^\d+\.\d+\.\d+$' AND subject ->> 'version' ~ '^\d+\.\d+\.\d+$'
             AND CASE WHEN subject ->> 'version' ~ '^\d+\.\d+\.\d+$' AND $1 ~ '^\d+\.\d+\.\d+$'
                      THEN string_to_array(subject ->> 'version', '.')::int[] <= string_to_array($1, '.')::int[]
                      ELSE false END"
    )))
    .bind(version)
    .execute(exec)
    .await
    .map(|_| ())
    .map_err(db_err)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use super::*;

    #[test]
    fn the_rules_are_in_order() {
        assert!(KINDS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(rule("task.reminder"), Some(Follow::Opened));
        assert_eq!(rule("approval.requested"), Some(Follow::Settled));
        assert_eq!(rule("nothing.known"), None);
    }

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// The kinds written in the code: `kind: "area.event"` in a `New { … }`.
    fn written() -> BTreeSet<String> {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for entry in std::fs::read_dir(crates).unwrap() {
            let src = entry.unwrap().path().join("src");
            if src.is_dir() {
                sources(&src, &mut files);
            }
        }
        let mut found = BTreeSet::new();
        for file in files {
            // The tests of a file come last, with made-up kinds.
            let text = std::fs::read_to_string(&file).unwrap();
            let code = text.split("#[cfg(test)]\n").next().unwrap_or_default();
            for after in code.split("New {").skip(1) {
                let head: String = after.lines().take(6).collect();
                let Some(kind) = head.split("kind: \"").nth(1).and_then(|k| k.split('"').next()) else {
                    continue;
                };
                if crate::valid_kind(kind) {
                    found.insert(kind.to_owned());
                }
            }
        }
        found
    }

    #[test]
    fn every_kind_has_its_rule() {
        let written = written();
        assert!(written.len() > 15, "the search found almost nothing: {written:?}");
        let without: Vec<_> = written.iter().filter(|k| rule(k).is_none()).collect();
        assert!(
            without.is_empty(),
            "say in KINDS when these are read by themselves: {without:?}"
        );
    }
}
