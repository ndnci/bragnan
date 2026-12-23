//! Going back to a backup: in one transaction, so that it is done whole or not at all. What came since is
//! taken away, what changed becomes again what it was, what was lost comes back; what tells the past
//! ([`Again::Kept`]) is never rewritten.

use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, db_err, sqlx};
use bragnan_queue::{NewJob, Queue};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::dump::{FORM, HIDDEN, Head, Line, columns_of, key_of, sealed_as, theirs};
use crate::tables::{ASIDE, Again, NEEDS, Of, TABLES, TIED, Table};
use crate::{Backups, kept};

type Conn = sqlx::PgConnection;
type Columns = BTreeMap<String, Vec<String>>;

/// How many lines go to the database at once.
const LINES: usize = 500;

/// What going back did, by table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = MemberRestoreChange)]
pub struct Change {
    /// What was no longer there and came back.
    pub back: i64,
    /// What had changed and became again what it was.
    pub changed: i64,
    /// What came since the backup, and is only in the one made just before.
    pub removed: i64,
}

fn q(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Runs a request made of this crate's own names and of the database's.
async fn run(c: &mut Conn, sql: &str, scope: Scope, home: Uuid, backup: Uuid) -> Result<i64, Error> {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(home)
        .bind(backup)
        .execute(c)
        .await
        .map(|r| i64::try_from(r.rows_affected()).unwrap_or(i64::MAX))
        .map_err(db_err)
}

/// A link from a table to another: its last column, whether it may be empty, and what it names.
struct Link {
    column: String,
    needed: bool,
    to: String,
    to_column: String,
}

async fn links_of(c: &mut Conn, name: &str) -> Result<Vec<Link>, Error> {
    let rows: Vec<(String, bool, String, String)> = sqlx::query_as(
        "SELECT a.attname::text, a.attnotnull, r.relname::text, f.attname::text
         FROM pg_constraint k
         JOIN pg_class r ON r.oid = k.confrelid
         JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = k.conkey[array_length(k.conkey, 1)]
         JOIN pg_attribute f ON f.attrelid = k.confrelid AND f.attnum = k.confkey[array_length(k.confkey, 1)]
         WHERE k.contype = 'f' AND k.conrelid = to_regclass('public.' || quote_ident($1))
           AND r.relname <> 'tenants'",
    )
    .bind(name)
    .fetch_all(c)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(column, needed, to, to_column)| Link {
            column,
            needed,
            to,
            to_column,
        })
        .collect())
}

/// Seals again what the backup holds in clear, with the master key of today.
fn seal_row(x: &Backups, scope: Scope, purpose: &str, r: &mut Map<String, Value>) -> Result<(), Error> {
    let Some(clear) = r.remove(HIDDEN) else {
        return Ok(());
    };
    let clear = clear
        .as_str()
        .and_then(|s| B64.decode(s).ok())
        .ok_or_else(damaged)?;
    let id: Uuid = r
        .get("id")
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok())
        .ok_or_else(damaged)?;
    let sealed = x.env.seal(scope.tenant_id, id, purpose, &clear)?;
    let hex = |b: &[u8]| {
        let mut out = String::from("\\x");
        for x in b {
            out.push_str(&format!("{x:02x}"));
        }
        json!(out)
    };
    r.insert("key_version".into(), json!(sealed.key_version));
    r.insert("wrapped_dek".into(), hex(&sealed.wrapped_dek));
    r.insert("ciphertext".into(), hex(&sealed.ciphertext));
    Ok(())
}

fn damaged() -> Error {
    Error::conflict(
        "backup",
        "damaged_backup",
        "This backup is damaged. Nothing was changed.",
    )
}

/// Brings the lines of a backup into the transaction, and gives its first one.
async fn bring(x: &Backups, scope: Scope, id: Uuid, c: &mut Conn) -> Result<Head, Error> {
    sqlx::query("CREATE TEMP TABLE back_lines (t text NOT NULL, r jsonb NOT NULL) ON COMMIT DROP")
        .execute(&mut *c)
        .await
        .map_err(db_err)?;
    let opened = kept::open(x, scope, id).await?;
    let from = opened.from.try_clone().map_err(Error::internal)?;
    let (send, mut parts) = tokio::sync::mpsc::channel::<Vec<String>>(4);
    let reading = tokio::task::spawn_blocking(move || {
        let mut part = Vec::with_capacity(LINES);
        for line in BufReader::new(GzDecoder::new(from)).lines() {
            part.push(line?);
            if part.len() == LINES && send.blocking_send(std::mem::take(&mut part)).is_err() {
                return Ok(());
            }
        }
        let _ = send.blocking_send(part);
        Ok::<_, std::io::Error>(())
    });
    let brought = async {
        let mut head: Option<Head> = None;
        while let Some(part) = parts.recv().await {
            let (mut names, mut rows) = (Vec::with_capacity(part.len()), Vec::with_capacity(part.len()));
            for line in part {
                if head.is_none() {
                    let h: Head = serde_json::from_str(&line).map_err(Error::internal)?;
                    if h.form > FORM {
                        return Err(Error::conflict(
                            "backup",
                            "backup_too_new",
                            "This backup was made by a later version of Bragnan: update first.",
                        ));
                    }
                    head = Some(h);
                    continue;
                }
                let mut l: Line = serde_json::from_str(&line).map_err(Error::internal)?;
                if let Some(purpose) = sealed_as(&l.t) {
                    seal_row(x, scope, purpose, &mut l.r)?;
                }
                names.push(l.t);
                rows.push(serde_json::to_string(&l.r).map_err(Error::internal)?);
            }
            sqlx::query(
                "INSERT INTO back_lines SELECT t, r::jsonb FROM unnest($1::text[], $2::text[]) AS l(t, r)",
            )
            .bind(&names)
            .bind(&rows)
            .execute(&mut *c)
            .await
            .map_err(db_err)?;
        }
        head.ok_or_else(damaged)
    }
    .await;
    // Nothing more is read: the readers end by themselves.
    drop(parts);
    let read = reading.await.map_err(Error::internal)?;
    let whole = opened.done().await;
    let head = brought?;
    read.map_err(|_| damaged())?;
    whole.map_err(|_| damaged())?;
    Ok(head)
}

/// What is known of a table on both sides.
struct Side<'a> {
    t: &'a Table,
    key: Vec<String>,
    /// In the backup and in the database of today.
    columns: Vec<String>,
    links: Vec<Link>,
    place: usize,
}

impl Side<'_> {
    fn back(&self) -> String {
        format!("back_{}", self.t.name)
    }

    fn same(&self, a: &str, b: &str) -> String {
        let on: Vec<String> = self
            .key
            .iter()
            .map(|k| format!("{a}.{} = {b}.{}", q(k), q(k)))
            .collect();
        on.join(" AND ")
    }

    /// A link to a table that comes after this one, filled once both are there.
    fn later(&self, l: &Link) -> bool {
        TABLES
            .iter()
            .position(|t| t.name == l.to)
            .is_some_and(|p| p > self.place)
    }

    fn there(l: &Link) -> String {
        format!(
            "EXISTS (SELECT 1 FROM public.{} f WHERE f.{} = b.{})",
            q(&l.to),
            q(&l.to_column),
            q(&l.column)
        )
    }

    fn value(&self, column: &str) -> String {
        let plain = format!("b.{}", q(column));
        // A change of storage since then moved the file with the others.
        if self.t.name == "file_versions" && column == "backend_id" {
            return format!(
                "coalesce((SELECT o.backend_id FROM public.member_backup_objects o
                           WHERE o.backup_id = $4 AND o.object_key = b.object_key), {plain})"
            );
        }
        let link = self.tied(column).unwrap_or(column);
        match self
            .links
            .iter()
            .find(|l| l.column == link && !l.needed && l.to != self.t.name)
        {
            Some(l) if self.later(l) => "NULL".into(),
            // What it named may be gone with what no backup holds.
            Some(l) => format!("CASE WHEN {} THEN {plain} END", Self::there(l)),
            None => plain,
        }
    }

    /// The link that a column goes with.
    fn tied(&self, column: &str) -> Option<&'static str> {
        TIED.iter()
            .find(|(t, _, with)| *t == self.t.name && *with == column)
            .map(|(_, link, _)| *link)
    }

    /// Without what it cannot do without, a row stays in the backup.
    fn possible(&self) -> String {
        let all: Vec<String> = self
            .links
            .iter()
            .filter(|l| l.needed && l.to != self.t.name && l.to != "storage_backends")
            .map(Self::there)
            .chain(
                NEEDS
                    .iter()
                    .filter(|(t, _)| *t == self.t.name)
                    .map(|(_, sql)| (*sql).to_owned()),
            )
            .collect();
        if all.is_empty() {
            "true".into()
        } else {
            all.join(" AND ")
        }
    }
}

/// Puts the member's data back as it was. The caller made a backup of the present just before.
pub(crate) async fn put_back(
    x: &Backups,
    scope: Scope,
    home: Uuid,
    backup: Uuid,
    made_at: OffsetDateTime,
) -> Result<BTreeMap<String, Change>, Error> {
    let mut tx = x.db.system().begin().await.map_err(db_err)?;
    sqlx::query(
        "SELECT set_config('app.restoring', 'on', true), set_config('app.tenant_id', $1, true),
                set_config('app.user_id', $2, true), pg_advisory_xact_lock(hashtextextended('member_restore:' || $2, 0))",
    )
    .bind(scope.tenant_id.to_string())
    .bind(scope.user_id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    crate::nothing_under_way(&mut tx, scope).await?;
    let head = bring(x, scope, backup, &mut tx).await?;

    let mut today = Columns::new();
    for t in TABLES {
        today.insert(t.name.to_owned(), columns_of(&mut tx, t.name).await?);
    }
    let mut sides = Vec::new();
    for (place, t) in TABLES.iter().enumerate() {
        // A table that did not exist when the backup was made stays as it is.
        let Some(then) = head.columns.get(t.name) else {
            continue;
        };
        let then: HashSet<&String> = then.iter().collect();
        let now = today.get(t.name).map(Vec::as_slice).unwrap_or_default();
        let side = Side {
            t,
            key: key_of(&mut tx, t.name).await?,
            columns: now.iter().filter(|c| then.contains(c)).cloned().collect(),
            links: links_of(&mut tx, t.name).await?,
            place,
        };
        let sql = format!(
            "CREATE TEMP TABLE {} ON COMMIT DROP AS
             SELECT p.* FROM back_lines l CROSS JOIN LATERAL jsonb_populate_record(NULL::public.{}, l.r) p
             WHERE l.t = '{}'",
            side.back(),
            t.name,
            t.name
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        let keys: Vec<String> = side.key.iter().map(|k| q(k)).collect();
        for sql in [
            format!("CREATE UNIQUE INDEX ON {} ({})", side.back(), keys.join(", ")),
            format!("ANALYZE {}", side.back()),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
        }
        // Whoever made this backup, it is theirs and goes to nobody else.
        let mine: Vec<&str> = ["tenant_id", "user_id", "owner_user_id"]
            .into_iter()
            .filter(|c| side.columns.iter().any(|x| x == c) && (*c == "tenant_id" || t.of == Of::Member))
            .collect();
        if !mine.is_empty() {
            let other: Vec<String> = mine
                .iter()
                .map(|c| format!("b.{c} <> {}", if *c == "tenant_id" { "$1" } else { "$2" }))
                .collect();
            let sql = format!(
                "SELECT count(*) FROM {} b WHERE {}",
                side.back(),
                other.join(" OR ")
            );
            let others: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(scope.tenant_id)
                .bind(scope.user_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_err)?;
            if others > 0 {
                return Err(damaged());
            }
        }
        sides.push(side);
    }

    let mut report: BTreeMap<String, Change> = BTreeMap::new();
    // What came since, those that depend on others first.
    for s in sides.iter().rev() {
        let sql = format!(
            "DELETE FROM public.{} x WHERE {} AND NOT EXISTS (SELECT 1 FROM {} b WHERE {})",
            s.t.name,
            theirs(s.t, "x", &today),
            s.back(),
            s.same("b", "x")
        );
        let removed = run(&mut tx, &sql, scope, home, backup).await?;
        report.entry(s.t.name.to_owned()).or_default().removed = removed;
    }
    for s in &sides {
        let names: Vec<String> = s.columns.iter().map(|c| q(c)).collect();
        let values: Vec<String> = s.columns.iter().map(|c| s.value(c)).collect();
        let keys: Vec<String> = s.key.iter().map(|k| q(k)).collect();
        let rest: Vec<&String> = s.columns.iter().filter(|c| !s.key.contains(c)).collect();
        // First what is still there, then what is not: the database says how many of each.
        if s.t.again == Again::AsItWas && !rest.is_empty() {
            let set: Vec<String> = rest
                .iter()
                .map(|c| format!("{} = {}", q(c), s.value(c)))
                .collect();
            let differs: Vec<String> = rest
                .iter()
                .map(|c| format!("x.{}::text IS DISTINCT FROM b.{}::text", q(c), q(c)))
                .collect();
            let change = report.entry(s.t.name.to_owned()).or_default();
            let which = format!(
                "{} AND ({}) AND {}",
                s.same("x", "b"),
                differs.join(" OR "),
                s.possible()
            );
            let aside = ASIDE.iter().find(|(t, _)| *t == s.t.name).map(|(_, how)| *how);
            let to_change = match aside {
                // They come back below, with those that were lost.
                Some(None) => {
                    let sql = format!(
                        "DELETE FROM public.{} x USING {} b WHERE {which}",
                        s.t.name,
                        s.back()
                    );
                    change.changed = run(&mut tx, &sql, scope, home, backup).await?;
                    String::new()
                }
                Some(Some(how)) => {
                    let sql = format!(
                        "UPDATE public.{} x SET {} FROM {} b WHERE {which}",
                        s.t.name,
                        how.replace("id::text", "x.id::text"),
                        s.back()
                    );
                    run(&mut tx, &sql, scope, home, backup).await?;
                    which
                }
                None => which,
            };
            if !to_change.is_empty() {
                let sql = format!(
                    "UPDATE public.{} x SET {} FROM {} b WHERE {to_change}",
                    s.t.name,
                    set.join(", "),
                    s.back()
                );
                change.changed = run(&mut tx, &sql, scope, home, backup).await?;
            }
        }
        if matches!(s.t.name, "runs" | "automation_runs") {
            let sql = format!(
                "CREATE TEMP TABLE new_{0} ON COMMIT DROP AS SELECT b.id FROM back_{0} b
                 WHERE NOT EXISTS (SELECT 1 FROM public.{0} x WHERE x.id = b.id)",
                s.t.name
            );
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
        }
        let sql = format!(
            "INSERT INTO public.{} ({}) SELECT {} FROM {} b WHERE {} ON CONFLICT ({}) DO NOTHING",
            s.t.name,
            names.join(", "),
            values.join(", "),
            s.back(),
            s.possible(),
            keys.join(", ")
        );
        let back = run(&mut tx, &sql, scope, home, backup).await?;
        let change = report.entry(s.t.name.to_owned()).or_default();
        let gone_for_an_instant = ASIDE.iter().any(|(t, how)| *t == s.t.name && how.is_none());
        change.back = if gone_for_an_instant {
            back - change.changed
        } else {
            back
        };
    }
    // The links to what came after.
    for s in &sides {
        for l in s
            .links
            .iter()
            .filter(|l| !l.needed && s.later(l) && s.columns.contains(&l.column))
        {
            let with: String = TIED
                .iter()
                .filter(|(t, link, _)| *t == s.t.name && *link == l.column)
                .map(|(_, _, with)| format!(", {0} = b.{0}", q(with)))
                .collect();
            let sql = format!(
                "UPDATE public.{} x SET {c} = b.{c}{with} FROM {} b
                 WHERE {} AND x.{c} IS NULL AND b.{c} IS NOT NULL AND {}",
                s.t.name,
                s.back(),
                s.same("x", "b"),
                Side::there(l),
                c = q(&l.column)
            );
            run(&mut tx, &sql, scope, home, backup).await?;
        }
    }
    settle(&mut tx, scope, made_at).await?;
    tx.commit().await.map_err(db_err)?;
    report.retain(|_, c| *c != Change::default());
    Ok(report)
}

/// What was under way or due when the backup was made does not start now: it was done since, or its time is
/// past.
async fn settle(tx: &mut bragnan_db::Tx, scope: Scope, made_at: OffsetDateTime) -> Result<(), Error> {
    for sql in [
        "UPDATE runs SET status = 'cancelled', finished_at = coalesce(finished_at, now())
         WHERE id IN (SELECT id FROM new_runs) AND status IN ('queued', 'running', 'waiting_user', 'paused')",
        "UPDATE automation_runs SET status = 'cancelled', finished_at = coalesce(finished_at, now())
         WHERE id IN (SELECT id FROM new_automation_runs) AND status IN ('queued', 'running')",
        "UPDATE approvals SET status = 'expired', decided_at = now()
         WHERE run_id IN (SELECT id FROM new_runs) AND status = 'pending'",
    ] {
        sqlx::query(sql).execute(&mut **tx).await.map_err(db_err)?;
    }
    sqlx::query(
        "UPDATE task_reminders SET sent_at = now() WHERE user_id = $1 AND sent_at IS NULL AND remind_at <= now()",
    )
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let now = OffsetDateTime::now_utc();
    let due: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT id, trigger = 'once' FROM automations
         WHERE user_id = $1 AND status = 'active' AND next_run_at <= $2",
    )
    .bind(scope.user_id)
    .bind(now)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (id, once) in due {
        bragnan_automations::set_paused(tx, id, true, now).await?;
        if !once {
            bragnan_automations::set_paused(tx, id, false, now).await?;
        }
    }
    // Documents whose reading was not over.
    let unread: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sources WHERE user_id = $1 AND status = 'pending'")
            .bind(scope.user_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    for id in unread {
        let job = NewJob::new(
            "memory",
            "memory.ingest",
            json!({ "tenant_id": scope.tenant_id, "user_id": scope.user_id, "source_id": id }),
        )
        .tenant(scope.tenant_id)
        .idempotency_key(format!("memory.ingest:{id}:{}", Uuid::now_v7()));
        Queue::enqueue_in(tx, job).await?;
    }
    // An import says whether what it brought is there. One that brought nothing has nothing to say.
    sqlx::query(
        "WITH there AS (SELECT i.id, EXISTS (SELECT 1 FROM agent_import_items x WHERE x.import_id = i.id) AS any
                        FROM agent_imports i WHERE i.user_id = $1 AND i.status IN ('done', 'undone'))
         UPDATE agent_imports i SET status = CASE WHEN there.any THEN 'done' ELSE 'undone' END
         FROM there WHERE there.id = i.id AND there.any <> (i.status = 'done')
           AND NOT (i.status = 'done' AND i.finished_at <= $2)",
    )
    .bind(scope.user_id)
    .bind(made_at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    // What was still to read of it went with it.
    sqlx::query(
        "UPDATE agent_imports SET digest_status = 'cancelled', digest_reason = NULL
         WHERE user_id = $1 AND status = 'undone' AND digest_status = 'paused'",
    )
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}
