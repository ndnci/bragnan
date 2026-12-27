//! The computers of a person (ADR-0144): what each one allows, and the orders it is given. An order waits
//! here until its computer takes it, one at a time; it is signed at that moment. What it holds and what came
//! back are forgotten once the assistant has read the answer: only the line of what was done stays.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_computer::answer::{Answer, Done, Failed, Outcome, Screen};
use bragnan_computer::order::{ACTS, LASTS, Move, Order, PROTOCOL, Signed, What};
use bragnan_computer::pages::is_site;
use bragnan_computer::rights::{Decision, HOLDS, Rights};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::sqlx::{self, types::Json};
use bragnan_db::{Db, Scope, Tx, db_err};
use bragnan_vault::Envelope;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::sights;

/// Tells the instance that something waits for a computer: `<id of the computer>`.
pub const CHANNEL: &str = "bragnan_computers";

/// A connection says that it is there this often.
pub const BEATS: Duration = Duration::from_secs(15);
/// Without a sign for this long, a computer is away.
const AWAY: f64 = 45.0;
/// An order still open after this long lost whoever waited for it.
/// The work of a coding agent is the longest.
const FORGOTTEN: f64 = 65.0 * 60.0;
/// Whoever waits for an order says so this often. Without a word for longer, nobody does: a worker that was
/// cut off leaves nothing to be done on somebody's computer.
const WANTED: f64 = 5.0;
const UNWANTED: f64 = 45.0;
/// What was done on a computer is kept this long.
const KEPT_DAYS: i32 = 90;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Computer {
    pub id: Uuid,
    /// The app or the terminal program it was turned on in, when it has one: a device of the person.
    pub device_id: Option<Uuid>,
    pub name: Option<String>,
    pub system: String,
    pub version: String,
    #[sqlx(json)]
    pub rights: Rights,
    pub paused: bool,
    /// It answers now.
    pub there: bool,
    pub seen_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
}

/// The system of a browser, which is a computer that has only sites (ADR-0169).
pub const BROWSER: &str = "browser";
/// Off until an administrator turns it on: what a person does on the web can then be done by a request.
pub const BROWSER_FEATURE: &str = "your_browser";
/// The switch of `computer_code`, off as well (ADR-0213): a coding agent runs as its person does.
pub const CODING_FEATURE: &str = "coding_agents";

impl Computer {
    pub fn is_browser(&self) -> bool {
        self.system == BROWSER
    }

    pub fn called(&self) -> &str {
        self.name.as_deref().unwrap_or("computer")
    }

    /// What this computer will say of an order, from the rights it told: to know whether the app asks. The
    /// computer decides again, with its own.
    pub fn would(&self, what: &What, outside: bool) -> Decision {
        self.compared_rights().decide(&Order {
            protocol: PROTOCOL.to_owned(),
            computer: self.id,
            number: 0,
            ends: OffsetDateTime::UNIX_EPOCH,
            approved: false,
            request: Uuid::nil(),
            outside,
            what: self.compared(what),
        })
    }

    /// This server is not that computer: the paths of Windows are read here as those of the others.
    fn path(&self, path: &Path) -> PathBuf {
        if self.system != "windows" {
            return path.to_owned();
        }
        let text = path.to_string_lossy().replace('\\', "/").to_lowercase();
        PathBuf::from(format!("/{}", text.trim_start_matches('/')))
    }

    fn compared_rights(&self) -> Rights {
        let mut rights = self.rights.clone();
        for f in &mut rights.folders {
            f.path = self.path(&f.path);
        }
        for p in &mut rights.programs {
            p.path = self.path(&p.path);
        }
        rights
    }

    fn compared(&self, what: &What) -> What {
        let mut what = what.clone();
        match &mut what {
            What::Rights {}
            | What::Look {}
            | What::Act { .. }
            | What::Tabs {}
            | What::Open { .. }
            | What::Page { .. }
            | What::Use { .. } => {}
            What::List { path }
            | What::Find { path, .. }
            | What::Read { path }
            | What::MakeFolder { path } => {
                *path = self.path(path);
            }
            What::Write { path, content, .. } => {
                *path = self.path(path);
                content.clear();
            }
            What::Move { moves } => {
                for Move { from, to } in moves {
                    (*from, *to) = (self.path(from), self.path(to));
                }
            }
            What::Delete { paths } => {
                for path in paths {
                    *path = self.path(path);
                }
            }
            What::Run { program, folder, .. } => {
                (*program, *folder) = (self.path(program), self.path(folder))
            }
            What::Code { folder, .. } => *folder = self.path(folder),
        }
        what
    }
}

const COMPUTERS: &str = "SELECT c.id, s.device_session_id AS device_id, s.device_name AS name, c.system, c.version, c.rights, c.paused, c.seen_at, \
     c.created_at, c.stream IS NOT NULL AND c.seen_at > now() - make_interval(secs => $1) AS there \
     FROM computers c JOIN sessions s ON s.id = c.id \
     WHERE s.revoked_at IS NULL AND s.expires_at > now()";

/// The person's computers, those that answer first.
pub async fn mine(tx: &mut Tx) -> Result<Vec<Computer>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{COMPUTERS} ORDER BY there DESC, c.seen_at DESC LIMIT 50"
    )))
    .bind(AWAY)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Computer, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{COMPUTERS} AND c.id = $2")))
        .bind(AWAY)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

/// What a computer says of itself.
#[derive(Debug, Clone)]
pub struct Told {
    pub system: String,
    pub version: String,
    pub rights: Rights,
    pub paused: bool,
}

/// The most folders and programs a computer may tell.
const MOST_RIGHTS: usize = 200;
const LONGEST_PATH: usize = 1024;
/// The longest name of a coding agent: a computer may know one that this server does not yet.
const LONGEST_ID: usize = 30;

pub async fn tell(tx: &mut Tx, scope: Scope, id: Uuid, told: &Told) -> Result<(), Error> {
    if !["linux", "macos", "windows", BROWSER].contains(&told.system.as_str()) {
        return Err(Error::field("system", "invalid"));
    }
    if told.version.chars().count() > 60 {
        return Err(Error::field("version", "too_long"));
    }
    let Rights {
        folders,
        programs,
        agents,
        ..
    } = &told.rights;
    let mut paths = folders
        .iter()
        .map(|f| &f.path)
        .chain(programs.iter().map(|p| &p.path))
        .chain(agents.iter().map(|a| &a.path));
    if folders.len() > MOST_RIGHTS
        || programs.len() > MOST_RIGHTS
        || agents.len() > MOST_RIGHTS
        || paths.any(|p| p.as_os_str().len() > LONGEST_PATH)
    {
        return Err(Error::field("rights", "too_long"));
    }
    let plain = |id: &str| {
        (1..=LONGEST_ID).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
    };
    if !agents.iter().all(|a| plain(&a.id)) {
        return Err(Error::field("rights", "invalid"));
    }
    let browser = told.system == BROWSER;
    let sites = &told.rights.sites;
    if sites.len() > MOST_RIGHTS {
        return Err(Error::field("rights", "too_long"));
    }
    // A browser has sites and nothing else, a computer everything else and no site.
    let other = Rights {
        sites: vec![],
        ..told.rights.clone()
    };
    if browser && other != Rights::default()
        || !browser && !sites.is_empty()
        || !sites.iter().all(|s| is_site(&s.name))
    {
        return Err(Error::field("rights", "invalid"));
    }
    sqlx::query(
        "INSERT INTO computers (id, tenant_id, user_id, system, version, rights, paused)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (id) DO UPDATE SET system = $4, version = $5, rights = $6, paused = $7, seen_at = now()",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&told.system)
    .bind(&told.version)
    .bind(Json(&told.rights))
    .bind(told.paused)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// The connection `stream` receives the orders of this computer from now on; the one before ends.
pub async fn connect(tx: &mut Tx, id: Uuid, stream: Uuid) -> Result<(), Error> {
    let known = sqlx::query("UPDATE computers SET stream = $2, seen_at = now() WHERE id = $1")
        .bind(id)
        .bind(stream)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if known.rows_affected() == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This computer has not said what it allows yet.",
        ));
    }
    notify(tx, id).await
}

/// Whether this connection is still the one, and its computer still connected to the account.
pub async fn beat(tx: &mut Tx, id: Uuid, stream: Uuid) -> Result<bool, Error> {
    let there = sqlx::query(
        "UPDATE computers c SET seen_at = now() FROM sessions s JOIN users u ON u.id = s.user_id
          WHERE c.id = $1 AND c.stream = $2 AND s.id = c.id AND s.revoked_at IS NULL AND s.expires_at > now()
            AND u.disabled_at IS NULL",
    )
    .bind(id)
    .bind(stream)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(there.rows_affected() == 1)
}

/// The connection ended: nothing is given to this computer until it opens another.
pub async fn leave(tx: &mut Tx, id: Uuid, stream: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE computers SET stream = NULL WHERE id = $1 AND stream = $2")
        .bind(id)
        .bind(stream)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

async fn notify(tx: &mut Tx, computer: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(computer.to_string())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Forgets what the orders held that nobody waits for any more, and the lines that are too old. For everyone.
pub async fn sweep(db: &Db) -> Result<u64, Error> {
    let forgotten = sqlx::query(
        "UPDATE computer_orders SET what = NULL, answer = NULL, outcome = $3, closed_at = now()
          WHERE closed_at IS NULL AND (created_at < now() - make_interval(secs => $1)
                                       OR wanted_at < now() - make_interval(secs => $2))",
    )
    .bind(FORGOTTEN)
    .bind(UNWANTED)
    .bind(FORGOT)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    let old = sqlx::query("DELETE FROM computer_orders WHERE created_at < now() - make_interval(days => $1)")
        .bind(KEPT_DAYS)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    Ok(forgotten.rows_affected() + old.rows_affected())
}

/// Whether the mouse and the keyboard of a computer of this person were used a moment ago: what answers in their name
/// from a program of that computer may not be them.
pub async fn hands_out(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM computer_orders
                         WHERE starts_with(line, $1) AND taken_at > now() - make_interval(secs => $2))",
    )
    .bind(ACTS)
    .bind(HOLDS.as_secs_f64())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Where an order comes from.
#[derive(Debug, Clone, Copy)]
pub struct Origin {
    pub run: Uuid,
    /// The person approved this very call in the app.
    pub approved: bool,
    /// The request has read something from outside.
    pub outside: bool,
}

pub async fn give(
    tx: &mut Tx,
    scope: Scope,
    computer: Uuid,
    what: &What,
    origin: Origin,
) -> Result<Uuid, Error> {
    let id = new_id();
    sqlx::query(
        "INSERT INTO computer_orders (id, tenant_id, user_id, computer_id, run_id, line, what, approved, outside)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(computer)
    .bind(origin.run)
    .bind(what.line())
    .bind(Json(what))
    .bind(origin.approved)
    .bind(origin.outside)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    notify(tx, computer).await?;
    Ok(id)
}

/// Whether the person approved such an order in the app, for this very request, a moment ago: its computer goes on
/// without another approval ([`What::holds`]). A little less than there, so that the app never forgets to ask.
pub async fn holds(tx: &mut Tx, computer: Uuid, run: Uuid, what: &What) -> Result<bool, Error> {
    if !what.holds() {
        return Ok(false);
    }
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM computer_orders
                         WHERE computer_id = $1 AND run_id = $2 AND approved
                           AND EXISTS (SELECT 1 FROM unnest($3::text[]) AS begins WHERE starts_with(line, begins))
                           AND outcome IN ('done', 'failed') AND taken_at > now() - make_interval(secs => $4)
                           -- Its person took it back there.
                           AND NOT EXISTS (SELECT 1 FROM computer_orders later
                                            WHERE later.computer_id = $1 AND later.run_id = $2
                                              AND later.outcome = 'unapproved'
                                              AND later.created_at > computer_orders.created_at))",
    )
    .bind(computer)
    .bind(run)
    .bind(what.accepted_by())
    .bind(HOLDS.as_secs_f64() - 60.0)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// An order on its way to its computer.
#[derive(Debug, Clone)]
pub struct Taken {
    pub id: Uuid,
    pub number: u64,
    pub signed: Signed,
    /// The order before it ended without an answer: its computer is told first, or it would go on with it.
    pub lets_go: bool,
}

/// An order that waits: its id, what it does, whether it was approved, whether something from outside was read,
/// and its request.
type Waiting = (Uuid, Json<What>, bool, bool, Option<Uuid>);

/// The oldest order that waits for this computer, signed now. None while it has one to finish: what the
/// person sees there is what is done. `before` is the last one that was given to it.
pub async fn take(
    db: &Db,
    envelope: &Envelope,
    scope: Scope,
    computer: Uuid,
    before: Option<Uuid>,
) -> Result<Option<Taken>, Error> {
    let mut tx = db.scoped(scope).await?;
    // Also holds the others back: numbers go up in the order they are given.
    let last: Option<i64> = sqlx::query_scalar("SELECT last_number FROM computers WHERE id = $1 FOR UPDATE")
        .bind(computer)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    let waiting: Option<Waiting> = sqlx::query_as(
        "SELECT id, what, approved, outside, run_id FROM computer_orders
          WHERE computer_id = $1 AND closed_at IS NULL AND taken_at IS NULL
            AND created_at > now() - make_interval(secs => $2) AND wanted_at > now() - make_interval(secs => $3)
            AND NOT EXISTS (SELECT 1 FROM computer_orders b WHERE b.computer_id = $1 AND b.closed_at IS NULL
                               AND b.taken_at IS NOT NULL AND b.answer IS NULL
                               AND b.wanted_at > now() - make_interval(secs => $3)
                               AND b.created_at > now() - make_interval(secs => $2))
          ORDER BY created_at, id LIMIT 1",
    )
    .bind(computer)
    .bind(FORGOTTEN)
    .bind(UNWANTED)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let (Some(last), Some((id, Json(what), approved, outside, run))) = (last, waiting) else {
        tx.commit().await.map_err(db_err)?;
        return Ok(None);
    };
    // Asked here and not only before: it may have been stopped between the two, and that is what let this
    // one be next.
    let lets_go = match before {
        Some(before) => was_let_go(&mut tx, before).await?,
        None => false,
    };
    // The clock keeps the numbers going up when the database comes back from a backup.
    let now = OffsetDateTime::now_utc();
    let number = i64::try_from(now.unix_timestamp_nanos() / 1_000_000)
        .unwrap_or_default()
        .max(last + 1);
    let order = Order {
        protocol: PROTOCOL.to_owned(),
        computer,
        number: number.unsigned_abs(),
        ends: now + LASTS,
        approved,
        // One whose request is gone is a request of its own.
        request: run.unwrap_or(id),
        outside,
        what,
    };
    let document = serde_json::to_string(&order)
        .map_err(|e| Error::new(ErrorKind::Internal, format!("The order cannot be written: {e}")))?;
    let identity = bragnan_identity::pairing::identity(db, envelope).await?;
    let signature = URL_SAFE_NO_PAD.encode(identity.sign(document.as_bytes()));
    sqlx::query("UPDATE computers SET last_number = $2 WHERE id = $1")
        .bind(computer)
        .bind(number)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE computer_orders SET number = $2, taken_at = now() WHERE id = $1")
        .bind(id)
        .bind(number)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Some(Taken {
        id,
        number: order.number,
        signed: Signed {
            document,
            signature,
            number: order.number,
        },
        lets_go,
    }))
}

/// Keeps what a computer answers. Only for an order it took and that is still waited for: anything else is
/// left aside. A picture of the screen goes to a place of its own, and is not written in the answer: this table is
/// in the logs and the backups of the database.
pub async fn answer(tx: &mut Tx, scope: Scope, computer: Uuid, mut answer: Answer) -> Result<bool, Error> {
    let screen = match &mut answer.outcome {
        Outcome::Done {
            result: Done::Screen(screen),
        } => Some(Screen {
            picture: std::mem::take(&mut screen.picture),
            width: screen.width,
            height: screen.height,
            ..Screen::default()
        }),
        _ => None,
    };
    let number = i64::try_from(answer.number).unwrap_or(-1);
    let kept: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "UPDATE computer_orders SET answer = $3
          WHERE computer_id = $1 AND closed_at IS NULL AND taken_at IS NOT NULL AND answer IS NULL
            AND number = $2 RETURNING id, run_id",
    )
    .bind(computer)
    .bind(number)
    .bind(Json(answer))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((order, run)) = kept else {
        return Ok(false);
    };
    if let (Some(run), Some(screen)) = (run, screen) {
        sights::keep(tx, scope, run, order, computer, &screen).await?;
    }
    // Another order can go.
    notify(tx, computer).await?;
    Ok(true)
}

/// Where an order is.
#[derive(Debug, Clone, PartialEq)]
pub enum At {
    /// Its computer has not taken it.
    Waits,
    There,
    Answered(Outcome),
    /// It was closed without an answer: the program that took it is not there any more.
    Lost,
}

/// Asked by whoever waits for the order, which keeps it wanted.
pub async fn at(tx: &mut Tx, order: Uuid) -> Result<At, Error> {
    sqlx::query(
        "UPDATE computer_orders SET wanted_at = now()
          WHERE id = $1 AND closed_at IS NULL AND wanted_at < now() - make_interval(secs => $2)",
    )
    .bind(order)
    .bind(WANTED)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let row: Option<(bool, bool, Option<Json<Answer>>)> = sqlx::query_as(
        "SELECT taken_at IS NOT NULL, closed_at IS NOT NULL, answer FROM computer_orders WHERE id = $1",
    )
    .bind(order)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    match row {
        None => Err(Error::not_found()),
        Some((_, _, Some(Json(answer)))) => Ok(At::Answered(answer.outcome)),
        Some((_, true, None)) => Ok(At::Lost),
        Some((true, false, None)) => Ok(At::There),
        Some((false, false, None)) => Ok(At::Waits),
    }
}

/// The program of this computer starts: what the one before it took and did not answer never will be, and would hold
/// back what comes next.
pub async fn starts_again(tx: &mut Tx, computer: Uuid) -> Result<(), Error> {
    sqlx::query(
        "UPDATE computer_orders SET what = NULL, outcome = $2, closed_at = now()
          WHERE computer_id = $1 AND closed_at IS NULL AND taken_at IS NOT NULL AND answer IS NULL",
    )
    .bind(computer)
    .bind(NO_ANSWER)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Nobody waits for this order any more: what it held is forgotten, and its computer lets it go if it is
/// still at it.
pub async fn close(tx: &mut Tx, order: Uuid, outcome: &str) -> Result<(), Error> {
    let computer: Option<Uuid> = sqlx::query_scalar(
        "UPDATE computer_orders SET what = NULL, answer = NULL, outcome = $2, closed_at = now()
          WHERE id = $1 AND closed_at IS NULL RETURNING computer_id",
    )
    .bind(order)
    .bind(outcome)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    match computer {
        Some(computer) => notify(tx, computer).await,
        None => Ok(()),
    }
}

/// How an order ends that had no answer.
pub const STOPPED: &str = "stopped";
pub const NO_ANSWER: &str = "no_answer";
const FORGOT: &str = "forgotten";

/// Whether an order ended before its computer answered, or nobody waits for it any more.
pub async fn was_let_go(tx: &mut Tx, order: Uuid) -> Result<bool, Error> {
    let row: Option<(Option<String>, bool)> = sqlx::query_as(
        "SELECT outcome, closed_at IS NULL AND answer IS NULL AND wanted_at < now() - make_interval(secs => $2)
           FROM computer_orders WHERE id = $1",
    )
    .bind(order)
    .bind(UNWANTED)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(match row {
        None => true,
        Some((_, true)) => true,
        Some((outcome, _)) => outcome.is_some_and(|o| [STOPPED, NO_ANSWER, FORGOT].contains(&o.as_str())),
    })
}

/// The last order that a computer took and did not answer: a new connection goes on from there, and says
/// when nobody wants it any more.
pub async fn at_work(tx: &mut Tx, computer: Uuid) -> Result<Option<(Uuid, u64)>, Error> {
    let row: Option<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, number FROM computer_orders
          WHERE computer_id = $1 AND taken_at > now() - make_interval(secs => $2)
            AND (closed_at IS NULL AND answer IS NULL OR outcome = ANY($3))
          ORDER BY number DESC LIMIT 1",
    )
    .bind(computer)
    .bind(FORGOTTEN)
    .bind([STOPPED, NO_ANSWER, FORGOT].as_slice())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.map(|(id, number)| (id, number.unsigned_abs())))
}

/// One line of what was done on a computer.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Line {
    pub id: Uuid,
    pub run_id: Option<Uuid>,
    pub line: String,
    pub approved: bool,
    /// `None` while it is not finished.
    pub outcome: Option<String>,
    pub created_at: OffsetDateTime,
}

/// What was done on a computer, the last first.
pub async fn told(tx: &mut Tx, computer: Uuid, limit: i64) -> Result<Vec<Line>, Error> {
    sqlx::query_as(
        "SELECT id, run_id, line, approved, outcome, created_at FROM computer_orders
          WHERE computer_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2",
    )
    .bind(computer)
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// One word for what was done, kept with its line.
pub fn word(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Done { .. } => "done",
        // The person stopped it, or used their mouse while it did.
        Outcome::Failed {
            why: Failed::Stopped | Failed::Moved,
        } => STOPPED,
        Outcome::Failed { .. } => "failed",
        Outcome::Invalid { .. } => "invalid",
        Outcome::NotAllowed => "not_allowed",
        Outcome::Unapproved => "unapproved",
        Outcome::Declined => "declined",
        Outcome::Paused => "paused",
        Outcome::LetGo => STOPPED,
        Outcome::Trouble => "trouble",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use bragnan_computer::rights::{Ask, CodingAgent, Folder, Program};

    use super::*;

    #[test]
    fn what_the_person_stopped_did_not_fail() {
        let failed = |why| word(&Outcome::Failed { why });
        assert_eq!(failed(Failed::Stopped), STOPPED);
        assert_eq!(failed(Failed::Moved), STOPPED);
        assert_eq!(failed(Failed::Missing), "failed");
    }

    fn computer(system: &str, folder: &str, program: &str, ask: Ask) -> Computer {
        Computer {
            id: Uuid::nil(),
            device_id: None,
            name: None,
            system: system.into(),
            version: String::new(),
            rights: Rights {
                folders: vec![Folder {
                    path: folder.into(),
                    write: false,
                    ask,
                }],
                programs: vec![Program {
                    path: program.into(),
                    ask,
                }],
                screen: None,
                hands: None,
                agents: vec![],
                sites: vec![],
            },
            paused: false,
            there: true,
            seen_at: OffsetDateTime::UNIX_EPOCH,
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn the_paths_of_windows_are_understood_here() {
        let c = computer("windows", r"C:\Users\Ada\Notes", r"C:\Tools\git.exe", Ask::Never);
        let read = |path: &str| c.would(&What::Read { path: path.into() }, false);
        assert_eq!(read(r"C:\Users\Ada\Notes\a.txt"), Decision::Go);
        assert_eq!(read(r"c:\users\ada\notes\deep\a.txt"), Decision::Go);
        assert_eq!(read(r"C:\Users\Ada\Notes2\a.txt"), Decision::Refused);
        assert_eq!(read(r"D:\Users\Ada\Notes\a.txt"), Decision::Refused);
        let write = What::Write {
            path: r"C:\Users\Ada\Notes\a.txt".into(),
            content: String::new(),
            replace: false,
        };
        assert_eq!(c.would(&write, false), Decision::Refused);
    }

    #[test]
    fn a_coding_agent_works_where_files_may_be_changed() {
        let mut c = computer("windows", r"C:\Users\Ada\Site", r"C:\Tools\git.exe", Ask::Never);
        let work = |c: &Computer, agent: &str, folder: &str| {
            let what = What::Code {
                agent: agent.into(),
                folder: folder.into(),
                task: "Add a page.".into(),
            };
            c.would(&what, false)
        };
        let folder = r"c:\users\ada\site\web";
        assert_eq!(work(&c, "codex", folder), Decision::Refused);
        c.rights.agents = vec![CodingAgent {
            id: "codex".into(),
            path: r"C:\Tools\codex-acp.exe".into(),
            commands: true,
            ask: Ask::App,
        }];
        assert_eq!(
            work(&c, "codex", folder),
            Decision::Refused,
            "it only reads there"
        );
        c.rights.folders[0].write = true;
        assert_eq!(work(&c, "codex", folder), Decision::Unapproved);
        assert_eq!(work(&c, "claude", folder), Decision::Refused);
        assert_eq!(work(&c, "codex", r"C:\Users\Ada"), Decision::Refused);
    }

    #[test]
    fn what_the_app_asks_is_what_the_computer_will_want() {
        let read = What::Read {
            path: "/home/ada/a".into(),
        };
        for (ask, decision) in [
            (Ask::Here, Decision::AskHere),
            (Ask::App, Decision::Unapproved),
            (Ask::Never, Decision::Go),
        ] {
            let c = computer("linux", "/home/ada", "/usr/bin/git", ask);
            assert_eq!(c.would(&read, true), decision);
        }
    }
}
