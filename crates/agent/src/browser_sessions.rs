//! A run's browser in the code sandbox (ADR-0028, ADR-0029), as the database knows it: which
//! controller session it is, and who drives it. The browser tools (in whichever worker runs the
//! request) and the live view (in the API) find the session here and talk to the same driver; the
//! controller serializes their exchanges.
//!
//! Control: the agent drives the page unless the person took over in the live view. Their lock
//! lasts [`CONTROL_LOCK`] from their last input and lapses on its own; while it holds, the browser
//! tools refuse to act.

use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, Tx, db_err};
use bragnan_sandbox::client::{SandboxClient, SandboxSession};
use bragnan_vault::crypto::Envelope;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

/// How long the person keeps control after their last input.
pub const CONTROL_LOCK: Duration = Duration::from_secs(10 * 60);
/// Browsers one person may have at once.
pub const PER_PERSON: i64 = 2;
/// A browser unused this long is closed by the controller (it is not counted any more).
pub const IDLE: Duration = Duration::from_secs(5 * 60);
/// A browser is closed by the controller at this age, however busy.
pub const MAX_LIFE: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Agent,
    Person,
}

impl Control {
    pub fn as_str(self) -> &'static str {
        match self {
            Control::Agent => "agent",
            Control::Person => "person",
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct BrowserSession {
    pub run_id: Uuid,
    pub session_id: String,
    control: String,
    pub control_until: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
    /// Last used by the assistant, or watched by the person.
    pub used_at: OffsetDateTime,
    /// The sites the request opened with `browser_open` (ADR-0039).
    pub opened_hosts: Vec<String>,
    /// The site of the page the browser is on, as of the agent's last command.
    pub current_host: Option<String>,
    /// The way out everything it opens goes by (ADR-0137).
    pub way_out: Option<String>,
}

impl BrowserSession {
    /// Whether the controller still keeps it: used recently, and younger than the longest life.
    pub fn may_run(&self, now: OffsetDateTime) -> bool {
        self.used_at + IDLE > now && self.created_at + MAX_LIFE > now
    }

    /// Who drives the page now (a lapsed lock is the agent's again).
    pub fn control(&self, now: OffsetDateTime) -> Control {
        match self.control_until {
            Some(until) if self.control == "person" && until > now => Control::Person,
            _ => Control::Agent,
        }
    }
}

const COLUMNS: &str = "run_id, session_id, control, control_until, created_at, used_at, opened_hosts, current_host, \
     way_out";

pub async fn get(tx: &mut Tx, run_id: Uuid) -> Result<Option<BrowserSession>, Error> {
    sqlx::query_as::<_, BrowserSession>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM browser_sessions WHERE run_id = $1"
    )))
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The caller's browsers that may still run (used recently and younger than the longest life),
/// other than this run's.
pub async fn others_open(tx: &mut Tx, run_id: Uuid) -> Result<i64, Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM browser_sessions
          WHERE user_id = app_user() AND run_id <> $1
            AND used_at > now() - make_interval(secs => $2) AND created_at > now() - make_interval(secs => $3)",
    )
    .bind(run_id)
    .bind(IDLE.as_secs_f64())
    .bind(MAX_LIFE.as_secs_f64())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Records the run's new browser (replacing a gone one), and the way out it takes.
pub async fn insert(
    tx: &mut Tx,
    scope: Scope,
    run_id: Uuid,
    session_id: &str,
    way_out: Option<&str>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO browser_sessions (run_id, tenant_id, user_id, session_id, way_out)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (run_id) DO UPDATE SET session_id = EXCLUDED.session_id, control = 'agent',
             control_until = NULL, created_at = now(), used_at = now(), kept_at = NULL, way_out = EXCLUDED.way_out",
    )
    .bind(run_id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(session_id)
    .bind(way_out)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn touch(tx: &mut Tx, run_id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE browser_sessions SET used_at = now() WHERE run_id = $1")
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Notes the site of the page the browser is on; `opened` also counts it among the sites the
/// request opened (ADR-0039).
pub async fn visited(tx: &mut Tx, run_id: Uuid, host: &str, opened: bool) -> Result<(), Error> {
    sqlx::query(
        "UPDATE browser_sessions SET current_host = $2,
             opened_hosts = CASE WHEN $3 AND NOT ($2 = ANY (opened_hosts))
                                 THEN array_append(opened_hosts, $2) ELSE opened_hosts END
         WHERE run_id = $1",
    )
    .bind(run_id)
    .bind(host)
    .bind(opened)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Whether what the sites of this browser left was last kept longer ago than `every`; it counts as kept now.
pub async fn kept(tx: &mut Tx, run_id: Uuid, every: Duration) -> Result<bool, Error> {
    sqlx::query(
        "UPDATE browser_sessions SET kept_at = now()
          WHERE run_id = $1 AND (kept_at IS NULL OR kept_at < now() - make_interval(secs => $2))",
    )
    .bind(run_id)
    .bind(every.as_secs_f64())
    .execute(&mut **tx)
    .await
    .map(|r| r.rows_affected() > 0)
    .map_err(db_err)
}

pub async fn remove(tx: &mut Tx, run_id: Uuid) -> Result<(), Error> {
    sqlx::query("DELETE FROM browser_sessions WHERE run_id = $1")
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Closes the browsers of the caller's requests that are over: nothing uses them any more, and each
/// holds one of the sandbox's places and counts among the person's own. One the person is driving
/// stays open: it closes when they leave it idle. A failure is only logged, since the controller
/// closes an idle browser by itself. What their sites left is kept first (ADR-0152).
pub async fn close_ended(db: &Db, env: &Envelope, scope: Scope, client: &SandboxClient) {
    let ended = match take_ended(db, scope).await {
        Ok(ids) => ids,
        Err(e) => {
            tracing::warn!(error = %e, "browsers of finished requests not closed");
            return;
        }
    };
    for (run_id, id) in ended {
        if let Some(session) = client.session(&id) {
            crate::browser_sites::keep(db, env, scope, run_id, &session).await;
            session.close().await;
        }
    }
}

async fn take_ended(db: &Db, scope: Scope) -> Result<Vec<(Uuid, String)>, Error> {
    let mut tx = db.scoped(scope).await?;
    let ids = sqlx::query_as(
        "DELETE FROM browser_sessions b USING runs r
          WHERE r.id = b.run_id AND b.user_id = app_user()
            AND r.status IN ('succeeded', 'failed', 'cancelled')
            AND NOT (b.control = 'person' AND b.control_until > now())
      RETURNING b.run_id, b.session_id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(ids)
}

/// Gives control to the person (or extends their lock) or back to the agent; `None` when the run
/// has no browser.
pub async fn set_control(
    tx: &mut Tx,
    run_id: Uuid,
    control: Control,
) -> Result<Option<BrowserSession>, Error> {
    sqlx::query_as::<_, BrowserSession>(sqlx::AssertSqlSafe(format!(
        "UPDATE browser_sessions
            SET control = $2,
                control_until = CASE WHEN $2 = 'person' THEN now() + make_interval(secs => $3) END,
                used_at = now()
          WHERE run_id = $1
      RETURNING {COLUMNS}"
    )))
    .bind(run_id)
    .bind(control.as_str())
    .bind(CONTROL_LOCK.as_secs_f64())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// A JSON-RPC request ID that no other caller of the same session uses (below 2^53, so that the
/// driver's JavaScript numbers keep it exact).
pub fn request_id() -> u64 {
    let n = Uuid::new_v4().as_u128();
    u64::try_from(n & ((1u128 << 53) - 1)).unwrap_or(1).max(1)
}

/// Why a driver command gave no result.
#[derive(Debug)]
pub enum DriverError {
    /// The session is gone (closed, idle, or the driver stopped).
    Gone,
    /// No answer in time.
    Timeout,
    /// The driver refused: its message is safe to show, the reason is a short code.
    Refused { message: String, reason: String },
    /// The controller could not be reached or refused the call.
    Unavailable(Error),
}

/// Sends one command to the driver and waits for its answer.
pub async fn command(
    session: &SandboxSession,
    method: &str,
    params: Value,
    wait: Duration,
) -> Result<Value, DriverError> {
    let id = request_id();
    let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    let reply = match session.exchange(&message, Some(id), wait).await {
        Ok(r) => r,
        Err(e) if e.kind == bragnan_core::error::ErrorKind::NotFound => return Err(DriverError::Gone),
        Err(e) => return Err(DriverError::Unavailable(e)),
    };
    if reply.ended {
        return Err(DriverError::Gone);
    }
    let Some(answer) = reply.reply else {
        return Err(DriverError::Timeout);
    };
    if let Some(err) = answer.get("error") {
        return Err(DriverError::Refused {
            message: err["message"]
                .as_str()
                .unwrap_or("The browser refused.")
                .to_owned(),
            reason: err["data"]["reason"].as_str().unwrap_or("failed").to_owned(),
        });
    }
    Ok(answer.get("result").cloned().unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_ids_fit_javascript_numbers() {
        for _ in 0..1000 {
            let id = request_id();
            assert!((1..(1 << 53)).contains(&id));
        }
    }

    #[test]
    fn a_lapsed_lock_is_the_agents_again() {
        let now = OffsetDateTime::now_utc();
        let mut s = BrowserSession {
            run_id: Uuid::nil(),
            session_id: "ab".into(),
            control: "person".into(),
            control_until: Some(now + time::Duration::minutes(1)),
            created_at: now,
            used_at: now,
            opened_hosts: Vec::new(),
            current_host: None,
            way_out: None,
        };
        assert_eq!(s.control(now), Control::Person);
        s.control_until = Some(now - time::Duration::seconds(1));
        assert_eq!(s.control(now), Control::Agent);
    }
}
