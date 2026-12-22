//! Updates that install themselves (ADR-0121): at the hour chosen, the newest version the instance
//! may install by itself is asked of the manager, or of the hosting platform, exactly as the Update
//! button does. Administrators are told before the first one ever, and how each one went.

use bragnan_core::access::Capability;
use bragnan_core::config::{AutoMode, AutoUpdates, Config, Mode, UpdateConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::platform::Installation;
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_manager::{Action, Keep, ManagerClient, State};
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_platforms::Variable;
use bragnan_platforms::store::{self, ChangeError, ChangeState};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_releases::Release;
use bragnan_vault::Envelope;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub const AUTO_KIND: &str = "updates.auto";

const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Between the message that says updates install themselves and the first one.
const NOTICE: Duration = Duration::hours(24);
/// An update is tried once a night.
const ONCE: Duration = Duration::hours(20);
/// An update whose end nobody saw has failed.
const LOST: Duration = Duration::hours(3);

/// What installs a version here.
#[derive(Clone)]
pub enum Through {
    Manager(ManagerClient, Option<Keep>),
    Platform(Box<Installation>, Envelope),
}

#[derive(Clone)]
pub struct Auto {
    pub updates: Option<UpdateConfig>,
    pub production: bool,
    pub choice: AutoUpdates,
    pub through: Option<Through>,
}

#[derive(sqlx::FromRow)]
struct Status {
    checks_on: bool,
    auto_told_at: Option<OffsetDateTime>,
    auto_version: Option<String>,
    auto_at: Option<OffsetDateTime>,
    auto_failed: Option<String>,
}

impl Auto {
    pub fn from_config(cfg: &Config, envelope: &Envelope) -> Self {
        let manager = ManagerClient::from_config(cfg).map(|m| Through::Manager(m, Keep::from_config(cfg)));
        let platform = || {
            cfg.platform
                .clone()
                .filter(Installation::can_update)
                .map(|i| Through::Platform(Box::new(i), envelope.clone()))
        };
        Self {
            updates: cfg.updates.clone(),
            production: cfg.mode == Mode::Production,
            choice: cfg.auto_updates,
            through: manager.or_else(platform),
        }
    }

    /// Says how the last one went, then starts the one whose time has come. Gives its version.
    pub async fn tick(&self, db: &Db, now: OffsetDateTime) -> Result<Option<String>, Error> {
        let (Some(updates), Some(through)) = (&self.updates, &self.through) else {
            return Ok(None);
        };
        let status: Status = sqlx::query_as(
            "SELECT checks_on, auto_told_at, auto_version, auto_at, auto_failed FROM update_status",
        )
        .fetch_one(db.system())
        .await
        .map_err(db_err)?;
        if let (Some(version), Some(at)) = (&status.auto_version, status.auto_at) {
            follow(db, through, version, at, now).await?;
            return Ok(None);
        }
        if self.choice.mode == AutoMode::None || !status.checks_on {
            return Ok(None);
        }
        let connection = match through {
            Through::Manager(..) => None,
            // On a platform nobody connected, nothing can install itself.
            Through::Platform(i, _) => match connected(db, i).await? {
                Some(scope) => Some(scope),
                None => return Ok(None),
            },
        };
        let Some(told) = status.auto_told_at else {
            self.tell(db).await?;
            sqlx::query("UPDATE update_status SET auto_told_at = $1")
                .bind(now)
                .execute(db.system())
                .await
                .map_err(db_err)?;
            return Ok(None);
        };
        let zone = bragnan_db::clock_of_the_instance(db.system()).await?;
        if now - told < NOTICE
            || status.auto_at.is_some_and(|at| now - at < ONCE)
            || hour_at(now, &zone) != self.choice.hour
        {
            return Ok(None);
        }
        // The list as it is now: a version taken back since the last check is not installed.
        let found = match bragnan_releases::newer(updates, self.production, CURRENT).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(
                    error = e.code(),
                    "no automatic update: the list could not be read"
                );
                return Ok(None);
            }
        };
        let by_manager = matches!(through, Through::Manager(..));
        let chosen = bragnan_releases::by_itself(&found, CURRENT, self.choice.mode, by_manager)
            .filter(|r| status.auto_failed.as_deref() != Some(r.version.as_str()));
        match chosen {
            Some(release) => start(db, through, connection, release, now).await,
            None => Ok(None),
        }
    }

    /// Once: updates install themselves here from now on, unless someone decides otherwise.
    async fn tell(&self, db: &Db) -> Result<(), Error> {
        for (id, locale) in bragnan_db::who_can(db.system(), Capability::Server, None).await? {
            let t = text::texts(&locale);
            let time = format!("{:02}:00", self.choice.hour);
            let said = (t.auto_updates_title, t.auto_updates_body);
            notify(db, id, said, &[("time", &time)], "auto-updates").await?;
        }
        Ok(())
    }
}

async fn start(
    db: &Db,
    through: &Through,
    connection: Option<Scope>,
    release: &Release,
    now: OffsetDateTime,
) -> Result<Option<String>, Error> {
    let version = &release.version;
    // Written first: this server may be gone before the answer comes.
    sqlx::query("UPDATE update_status SET auto_version = $1, auto_at = $2")
        .bind(version)
        .bind(now)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    let started = match (through, connection) {
        (Through::Manager(manager, keep), _) => {
            let action = Action::Update {
                version: version.clone(),
            };
            match manager.start(&action, *keep).await {
                Ok(_) => Ok(true),
                Err(e) if e.kind == ErrorKind::Conflict => Ok(false),
                Err(e) => Err(e),
            }
        }
        (Through::Platform(i, envelope), Some(scope)) => {
            let to = Variable::version(version).map_err(Error::internal)?;
            let from = Variable::version(CURRENT).map_err(Error::internal)?;
            match store::change(db, envelope, scope, i, to, from).await {
                // Refused: written with the change, and told as its outcome.
                Ok(()) | Err(ChangeError::Refused(_)) => Ok(true),
                Err(ChangeError::Running | ChangeError::NotConnected) => Ok(false),
                Err(ChangeError::Failed(e)) => Err(e),
            }
        }
        (Through::Platform(..), None) => Ok(false),
    };
    if matches!(started, Ok(true)) {
        tracing::warn!(%version, "an update installs itself");
        return Ok(Some(version.clone()));
    }
    // Something else is running, or no answer: tried again in ten minutes, within the hour.
    sqlx::query("UPDATE update_status SET auto_version = NULL, auto_at = NULL")
        .execute(db.system())
        .await
        .map_err(db_err)?;
    started.map(|_| None)
}

/// The update started by itself is over, one way or the other: administrators are told once.
async fn follow(
    db: &Db,
    through: &Through,
    version: &str,
    at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<(), Error> {
    let here = version == CURRENT || bragnan_releases::is_newer(CURRENT, version);
    if !here && !failed(db, through, version, at, now).await? {
        return Ok(());
    }
    let values = [("version", version), ("current", CURRENT)];
    let once = format!("auto-update:{version}:{here}");
    for (id, locale) in bragnan_db::who_can(db.system(), Capability::Server, None).await? {
        let t = text::texts(&locale);
        let said = if here {
            (t.auto_updated_title, t.auto_updated_body)
        } else {
            (t.auto_failed_title, t.auto_failed_body)
        };
        notify(db, id, said, &values, &once).await?;
    }
    // `auto_at` stays: one try a night.
    sqlx::query(
        "UPDATE update_status SET auto_version = NULL,
                auto_failed = CASE WHEN $1 THEN auto_failed ELSE $2 END",
    )
    .bind(here)
    .bind(version)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    Ok(())
}

async fn failed(
    db: &Db,
    through: &Through,
    version: &str,
    at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<bool, Error> {
    let failed = match through {
        Through::Manager(manager, _) => {
            let job = manager.status().await.ok().and_then(|s| s.job);
            job.is_some_and(|j| {
                j.state == State::Failed && matches!(&j.action, Action::Update { version: v } if v == version)
            })
        }
        Through::Platform(i, _) => match connected(db, i).await? {
            None => true,
            Some(scope) => {
                let mut tx = db.scoped(scope).await?;
                let change = store::read(&mut tx).await?.and_then(|c| c.change);
                change.is_some_and(|c| c.state == ChangeState::Failed && c.target == version)
            }
        },
    };
    Ok(failed || now - at > LOST)
}

async fn notify(
    db: &Db,
    user_id: Uuid,
    (title, body): (&str, &str),
    values: &[(&str, &str)],
    once: &str,
) -> Result<(), Error> {
    notify_system(
        db.system(),
        New {
            user_id,
            kind: "instance.update",
            title: text::fill(title, values),
            body: Some(text::fill(body, values)),
            // Opens Administration, Updates.
            subject: serde_json::json!({ "kind": "settings", "id": "updates" }),
            priority: Priority::Normal,
            group_key: None,
            dedup_key: Some(once.to_owned()),
        },
    )
    .await?;
    Ok(())
}

/// Who may look after the server where Bragnan was connected to its platform: in whose name it is
/// updated.
async fn connected(db: &Db, i: &Installation) -> Result<Option<Scope>, Error> {
    let found: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT p.tenant_id, w.id FROM platform_connections p
           JOIN users_who_can('server') w ON w.tenant_id = p.tenant_id
          WHERE p.platform = $1 ORDER BY w.created_at, w.id LIMIT 1",
    )
    .bind(i.platform.as_str())
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    Ok(found.map(|(tenant_id, user_id)| Scope { tenant_id, user_id }))
}

/// The hour it is on that clock.
fn hour_at(now: OffsetDateTime, zone: &str) -> u8 {
    let zone = jiff::tz::TimeZone::get(zone).unwrap_or(jiff::tz::TimeZone::UTC);
    jiff::Timestamp::from_second(now.unix_timestamp())
        .map(|t| u8::try_from(t.to_zoned_datetime(zone).hour()).unwrap_or_default())
        .unwrap_or_default()
}

impl Handler for Auto {
    fn kind(&self) -> &'static str {
        AUTO_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let it = self.clone();
        Box::pin(async move {
            it.tick(ctx.db(), OffsetDateTime::now_utc())
                .await
                .map(|_| ())
                .map_err(|e| JobError::Retryable(e.to_string()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rfc3339: &str) -> OffsetDateTime {
        OffsetDateTime::parse(rfc3339, &time::format_description::well_known::Rfc3339)
            .unwrap_or(OffsetDateTime::UNIX_EPOCH)
    }

    #[test]
    fn the_hour_is_the_one_on_the_administrators_clock() {
        let t = at("2027-03-10T02:30:00Z");
        assert_eq!(hour_at(t, "UTC"), 2);
        assert_eq!(hour_at(t, "Europe/Paris"), 3);
        // Summer time moves the hour with it, and an unknown zone is UTC.
        assert_eq!(hour_at(at("2027-07-10T01:30:00Z"), "Europe/Paris"), 3);
        assert_eq!(hour_at(t, "Nowhere/Land"), 2);
    }
}
