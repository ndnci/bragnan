//! Versions of a conversation (ADR-0199). A message asked again in other words opens one: it sees what was said before
//! it, nothing of what followed the first wording, and what is asked next goes on from it. The other version stays as it
//! is, and the person goes from one to the other.
//!
//! A version is a branch: the requests asked in it, after those of the version it parted from, up to the message that was
//! asked again. The first version of all has no branch.

use std::collections::HashMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::protocol::RunStatus;
use crate::runs::{self, Run, StartRun};

pub const FEATURE: &str = "edit_messages";

/// The request `r` is another version of a message that is still there: one question for whoever counts them.
pub(crate) const AGAIN: &str =
    "EXISTS (SELECT 1 FROM request_branches b WHERE b.run_id = r.id AND b.first_run_id IS NOT NULL)";

/// Versions that part from one another, one after the other: far more than anybody makes by hand.
const DEEPEST: i32 = 200;

/// The requests one version is made of: those of each branch, up to a moment for the ones it parted from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    /// The first version of all is the nil identifier.
    pub branches: Vec<Uuid>,
    pub until: Vec<Option<OffsetDateTime>>,
}

impl Path {
    /// Whether a request is part of it.
    pub fn holds(&self, branch: Option<Uuid>, asked: OffsetDateTime) -> bool {
        let branch = branch.unwrap_or_default();
        self.branches
            .iter()
            .zip(&self.until)
            .any(|(b, until)| *b == branch && until.is_none_or(|t| asked < t))
    }
}

/// The version of a branch, up to its last request.
pub async fn path(tx: &mut Tx, branch: Option<Uuid>) -> Result<Path, Error> {
    let mut path = Path {
        branches: vec![branch.unwrap_or_default()],
        until: vec![None],
    };
    if branch.is_none() {
        return Ok(path);
    }
    let up: Vec<(Option<Uuid>, OffsetDateTime)> = sqlx::query_as(
        "WITH RECURSIVE up AS (
             SELECT parent_id, forked_at, 1 AS n FROM request_branches WHERE id = $1
             UNION ALL
             SELECT b.parent_id, b.forked_at, up.n + 1 FROM request_branches b JOIN up ON b.id = up.parent_id
              WHERE up.n < $2)
         SELECT parent_id, forked_at FROM up ORDER BY n",
    )
    .bind(branch)
    .bind(DEEPEST)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (parent, forked) in up {
        path.branches.push(parent.unwrap_or_default());
        path.until.push(Some(forked));
    }
    Ok(path)
}

/// The branch a request is in, as it is now.
pub async fn branch_of(tx: &mut Tx, run: Uuid) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar("SELECT branch_id FROM runs WHERE id = $1")
        .bind(run)
        .fetch_optional(&mut **tx)
        .await
        .map(Option::flatten)
        .map_err(db_err)
}

/// Where requests are looked at together.
#[derive(Debug, Clone, Copy)]
pub enum Among {
    Topic(Uuid),
    Conversation(Uuid),
}

/// The branch the conversation goes on from: that of the last request asked in it, or of the version the person went
/// back to since. `None` when there is no other request. `but`: a request that does not count.
pub async fn at(tx: &mut Tx, among: Among, but: Option<Uuid>) -> Result<Option<Option<Uuid>>, Error> {
    let (topic, conversation) = match among {
        Among::Topic(id) => (Some(id), None),
        Among::Conversation(id) => (None, Some(id)),
    };
    sqlx::query_scalar(
        "SELECT branch_id FROM runs
         WHERE ($1::uuid IS NULL OR context_id = $1) AND ($2::uuid IS NULL OR conversation_id = $2)
           AND user_id = app_user() AND parent_run_id IS NULL AND input_message_id IS NOT NULL
           AND ($3::uuid IS NULL OR id <> $3)
           -- An answer that is only compared is beside the conversation until the person keeps it (ADR-0200).
           AND (NOT compared OR chosen_at IS NOT NULL)
         ORDER BY greatest(created_at, chosen_at) DESC, id DESC LIMIT 1",
    )
    .bind(topic)
    .bind(conversation)
    .bind(but)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Puts a request in the version its topic is at, or its conversation when the topic is new. One that opens a version
/// stays in it.
pub async fn place(tx: &mut Tx, run: Uuid) -> Result<(), Error> {
    let (topic, conversation, opens): (Option<Uuid>, Uuid, bool) = sqlx::query_as(
        "SELECT context_id, conversation_id, EXISTS (SELECT 1 FROM request_branches b WHERE b.run_id = runs.id)
           FROM runs WHERE id = $1",
    )
    .bind(run)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    if opens {
        return Ok(());
    }
    let mut branch = match topic {
        Some(topic) => at(tx, Among::Topic(topic), Some(run)).await?,
        None => None,
    };
    if branch.is_none() {
        branch = at(tx, Among::Conversation(conversation), Some(run)).await?;
    }
    sqlx::query("UPDATE runs SET branch_id = $2 WHERE id = $1 AND branch_id IS DISTINCT FROM $2")
        .bind(run)
        .bind(branch.flatten())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The request that asks an earlier message again, completed with what that one had: its conversation, its topic, its
/// files, and the limits the person gave it. Of a request that is whole (`as_sent`), only its place.
pub async fn asked_again(db: &Db, scope: Scope, edits: Uuid, mut input: StartRun) -> Result<StartRun, Error> {
    let mut tx = db.scoped(scope).await?;
    let run = editable(&mut tx, edits).await?;
    let mut attachments = std::mem::take(&mut input.attachments);
    if attachments.is_empty() && !input.as_sent {
        // Those that are still there, for the person to read.
        attachments = sqlx::query_scalar(
            "SELECT a.file_id FROM message_attachments a JOIN files f ON f.id = a.file_id
             WHERE a.message_id = $1 AND f.deleted_at IS NULL AND f.scan_status <> 'infected' ORDER BY a.position",
        )
        .bind(run.input_message_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)?;
    let input = if input.as_sent {
        input
    } else {
        StartRun {
            research: input.research || (!input.compared && run.research.as_deref() == Some("person")),
            budget_micros: input.budget_micros.or(run.budget_micros),
            time_limit_min: input.time_limit_min.or(run.time_limit_min),
            // It thinks as much as the person had asked.
            thinking: input.thinking.or(run.thinking()),
            self_check: input.self_check || run.self_check,
            fast: input.fast || run.fast,
            ..input
        }
    };
    Ok(StartRun {
        attachments,
        edits: Some(edits),
        conversation_id: Some(run.conversation_id),
        context_id: run.context_id,
        near_context_id: None,
        new_topic: false,
        // Private as its conversation is.
        private: None,
        ..input
    })
}

/// A message the person can ask again: theirs, written by hand, and answered or stopped.
pub(crate) async fn editable(tx: &mut Tx, id: Uuid) -> Result<Run, Error> {
    let run = runs::get(tx, id).await?;
    let own: bool = sqlx::query_scalar("SELECT user_id = app_user() FROM runs WHERE id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if !own {
        return Err(Error::not_found());
    }
    if run.parent_run_id.is_some()
        || run.input_message_id.is_none()
        || !matches!(run.trigger.as_str(), "user" | "channel")
    {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only a message you wrote can be changed.",
        ));
    }
    if !matches!(
        run.status(),
        RunStatus::Succeeded | RunStatus::Failed | RunStatus::Cancelled
    ) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request is not over yet: stop it first.",
        ));
    }
    Ok(run)
}

/// Opens a version with a request that was just written, in place of `edits`. The versions of one message part at the
/// same moment, whichever of them was changed.
pub async fn open(tx: &mut Tx, scope: Scope, edits: Uuid, run: Uuid) -> Result<(), Error> {
    let of_a_version: Option<(Option<Uuid>, OffsetDateTime, Option<Uuid>)> = sqlx::query_as(
        "SELECT parent_id, forked_at, first_run_id FROM request_branches WHERE run_id = $1 AND user_id = app_user()",
    )
    .bind(edits)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let (parent, forked, first) = match of_a_version {
        Some(same) => same,
        None => {
            let (branch, asked): (Option<Uuid>, OffsetDateTime) =
                sqlx::query_as("SELECT branch_id, created_at FROM runs WHERE id = $1")
                    .bind(edits)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(db_err)?;
            (branch, asked, Some(edits))
        }
    };
    let id = new_id();
    sqlx::query(
        "INSERT INTO request_branches (id, tenant_id, user_id, parent_id, forked_at, first_run_id, run_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(parent)
    .bind(forked)
    .bind(first)
    .bind(run)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("UPDATE runs SET branch_id = $2 WHERE id = $1")
        .bind(run)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// A request goes to another topic: it is no longer a version of the message it was asked instead of, and what was asked
/// after it stays where it is.
pub async fn moved(tx: &mut Tx, run: Uuid) -> Result<(), Error> {
    for sql in [
        "UPDATE request_branches SET run_id = NULL WHERE run_id = $1",
        "UPDATE request_branches SET first_run_id = NULL WHERE first_run_id = $1",
        "UPDATE runs SET branch_id = NULL, chosen_at = NULL WHERE id = $1",
    ] {
        sqlx::query(sql)
            .bind(run)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    place(tx, run).await
}

/// The versions of each message among these requests that has several, the first one first: the request of each.
pub async fn of(tx: &mut Tx, of: &[Uuid]) -> Result<HashMap<Uuid, Vec<Uuid>>, Error> {
    type Fork = (Option<Uuid>, OffsetDateTime);
    type Row = (Option<Uuid>, OffsetDateTime, Option<Uuid>, Option<Uuid>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT b.parent_id, b.forked_at, b.first_run_id, b.run_id FROM request_branches b
         WHERE b.user_id = app_user() AND EXISTS (
             SELECT 1 FROM request_branches k
              WHERE k.user_id = b.user_id AND k.forked_at = b.forked_at AND k.parent_id IS NOT DISTINCT FROM b.parent_id
                AND (k.run_id = ANY ($1) OR k.first_run_id = ANY ($1)))
         ORDER BY b.created_at, b.id",
    )
    .bind(of)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut forks: HashMap<Fork, Vec<Uuid>> = HashMap::new();
    for (parent, forked, first, run) in rows {
        let versions = forks.entry((parent, forked)).or_default();
        for id in [first, run].into_iter().flatten() {
            if !versions.contains(&id) {
                versions.push(id);
            }
        }
    }
    Ok(forks
        .into_values()
        .filter(|versions| versions.len() > 1)
        .flat_map(|versions| {
            let shown: Vec<Uuid> = versions.iter().copied().filter(|v| of.contains(v)).collect();
            shown.into_iter().map(move |v| (v, versions.clone()))
        })
        .collect())
}

/// The person goes back to a version of a message: the conversation goes on from there.
pub async fn choose(tx: &mut Tx, run: Uuid) -> Result<(), Error> {
    if !of(tx, &[run]).await?.contains_key(&run) {
        return Err(Error::not_found());
    }
    sqlx::query("UPDATE runs SET chosen_at = now() WHERE id = $1 AND user_id = app_user()")
        .bind(run)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    crate::events::touch(tx, run).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_shares_what_came_before_it() {
        let (first, second) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let at = |minutes: i64| OffsetDateTime::UNIX_EPOCH + time::Duration::minutes(minutes);
        // The second one parted from the first at 20, which had parted from the beginning at 10.
        let path = Path {
            branches: vec![second, first, Uuid::nil()],
            until: vec![None, Some(at(20)), Some(at(10))],
        };
        assert!(path.holds(Some(second), at(99)));
        assert!(path.holds(Some(first), at(15)));
        assert!(!path.holds(Some(first), at(20)), "the message that was changed");
        assert!(path.holds(None, at(5)));
        assert!(!path.holds(None, at(12)));
        assert!(!path.holds(Some(Uuid::from_u128(3)), at(1)));
    }
}
