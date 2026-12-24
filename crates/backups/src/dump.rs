//! Writing a backup: a line that says what follows, then one line for each row, as the database gives it.
//! Everything is read at one moment, so that what goes together is together.

use std::collections::BTreeMap;
use std::io::Write;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use bragnan_core::error::Error;
use bragnan_db::{Scope, db_err, sqlx};
use bragnan_vault::crypto::Sealed;
use bragnan_vault::rewrap::ENCRYPTED_TABLES;
use flate2::Compression;
use flate2::write::GzEncoder;
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::tables::{Of, TABLES, Table, table};
use crate::{Backups, kept};

/// The form of the lines. A backup of a later form is refused by an older Bragnan.
pub(crate) const FORM: u32 = 1;
/// Under this name, what a sealed row hides: the backup is itself encrypted, with a key that a change of the
/// master key renews, whereas a row sealed with an old master key could no longer be opened.
pub(crate) const HIDDEN: &str = "\u{1}hidden";
/// How much is gathered before it goes on its way.
const AT_ONCE: usize = 256 * 1024;

/// The first line.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Head {
    pub form: u32,
    /// The columns of each table when the backup was made: what a later version added stays as it is.
    pub columns: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Line {
    pub t: String,
    pub r: Map<String, Value>,
}

type Conn = sqlx::PgConnection;

/// What a table is keyed by, in the order of its key.
pub(crate) async fn key_of(c: &mut Conn, name: &str) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT a.attname::text FROM pg_index i
         CROSS JOIN LATERAL unnest(i.indkey::int2[]) WITH ORDINALITY k(num, place)
         JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.num
         WHERE i.indrelid = to_regclass('public.' || quote_ident($1)) AND i.indisprimary ORDER BY k.place",
    )
    .bind(name)
    .fetch_all(c)
    .await
    .map_err(db_err)
}

/// The columns people's data is in: not those the database works out itself.
pub(crate) async fn columns_of(c: &mut Conn, name: &str) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT attname::text FROM pg_attribute
         WHERE attrelid = to_regclass('public.' || quote_ident($1)) AND attnum > 0 AND NOT attisdropped
           AND attgenerated = '' ORDER BY attnum",
    )
    .bind(name)
    .fetch_all(c)
    .await
    .map_err(db_err)
}

/// Which rows of `x` are the member's: `$1` their account's tenant, `$2` the member, `$3` their workspace.
/// Every name here is this crate's own.
pub(crate) fn theirs(t: &Table, x: &str, columns: &BTreeMap<String, Vec<String>>) -> String {
    let has = |c: &str| columns.get(t.name).is_some_and(|all| all.iter().any(|a| a == c));
    let mut out = match t.of {
        Of::Member => {
            let who = if has("user_id") {
                "user_id"
            } else {
                "owner_user_id"
            };
            let at = if has("workspace_id") {
                format!(" AND ({x}.workspace_id IS NULL OR {x}.workspace_id = $3)")
            } else {
                String::new()
            };
            format!("{x}.{who} = $2{at}")
        }
        Of::Workspace => format!("{x}.workspace_id = $3"),
        Of::Row(column, parent) => {
            let inner = format!("{x}p");
            let of = table(parent).map_or_else(|| "false".into(), |p| theirs(p, &inner, columns));
            format!("EXISTS (SELECT 1 FROM public.{parent} {inner} WHERE {inner}.id = {x}.{column} AND {of})")
        }
    };
    if has("tenant_id") {
        out = format!("{x}.tenant_id = $1 AND {out}");
    }
    if let Some(only) = t.only {
        out = format!("{out} AND {x}.{only}");
    }
    out
}

pub(crate) fn sealed_as(name: &str) -> Option<&'static str> {
    ENCRYPTED_TABLES.iter().find(|(t, _)| *t == name).map(|(_, p)| *p)
}

/// Bytes as the database writes them in JSON.
fn bytes(v: Option<&Value>) -> Option<Vec<u8>> {
    let hex = v?.as_str()?.strip_prefix("\\x")?;
    (0..hex.len())
        .step_by(2)
        .map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect()
}

/// Opens what a row seals, so that the backup does not depend on the master key of today.
fn open_row(x: &Backups, scope: Scope, purpose: &str, r: &mut Map<String, Value>) -> Result<(), Error> {
    let Some(ciphertext) = bytes(r.get("ciphertext")) else {
        return Ok(());
    };
    let id: Uuid = r
        .get("id")
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok())
        .unwrap_or_default();
    let sealed = Sealed {
        key_version: r
            .get("key_version")
            .and_then(Value::as_u64)
            .and_then(|v| v.try_into().ok())
            .unwrap_or(0),
        wrapped_dek: bytes(r.get("wrapped_dek")).unwrap_or_default(),
        ciphertext,
    };
    let clear = x.env.open(scope.tenant_id, id, purpose, &sealed)?;
    for c in ["key_version", "wrapped_dek", "ciphertext"] {
        r.remove(c);
    }
    r.insert(HIDDEN.into(), json!(B64.encode(clear.as_slice())));
    Ok(())
}

/// Writes everything the member has into a backup, and says how many rows of each table it holds.
pub(crate) async fn write(
    x: &Backups,
    scope: Scope,
    home: Uuid,
    id: Uuid,
) -> Result<(kept::Closed, BTreeMap<String, i64>), Error> {
    let closing = kept::close(x, scope, id)?;
    let to = closing.to.try_clone().map_err(Error::internal)?;
    let (send, mut parts) = tokio::sync::mpsc::channel::<Vec<u8>>(8);
    let press = tokio::task::spawn_blocking(move || {
        let mut gz = GzEncoder::new(to, Compression::fast());
        while let Some(part) = parts.blocking_recv() {
            gz.write_all(&part)?;
        }
        gz.finish()?.flush()
    });
    let read = async {
        let gone = |_| {
            Error::new(
                bragnan_core::error::ErrorKind::Internal,
                "the backup stopped being written",
            )
        };
        let mut tx = x.db.system().begin().await.map_err(db_err)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        let mut columns = BTreeMap::new();
        for t in TABLES {
            columns.insert(t.name.to_owned(), columns_of(&mut tx, t.name).await?);
        }
        let mut part = serde_json::to_vec(&Head {
            form: FORM,
            columns: columns.clone(),
        })
        .map_err(Error::internal)?;
        part.push(b'\n');
        let mut counts = BTreeMap::new();
        for t in TABLES {
            let sql = format!(
                "SELECT to_jsonb(x)::text FROM public.{} x WHERE {}",
                t.name,
                theirs(t, "x", &columns)
            );
            let of = columns.get(t.name).map(Vec::as_slice).unwrap_or_default();
            let purpose = sealed_as(t.name);
            let mut n: i64 = 0;
            // Every name in it is of `TABLES`.
            let mut rows = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
                .bind(scope.tenant_id)
                .bind(scope.user_id)
                .bind(home)
                .fetch(&mut *tx);
            while let Some(row) = rows.try_next().await.map_err(db_err)? {
                let mut r: Map<String, Value> = serde_json::from_str(&row).map_err(Error::internal)?;
                r.retain(|k, _| of.contains(k));
                if let Some(p) = purpose {
                    open_row(x, scope, p, &mut r)?;
                }
                serde_json::to_writer(
                    &mut part,
                    &Line {
                        t: t.name.to_owned(),
                        r,
                    },
                )
                .map_err(Error::internal)?;
                part.push(b'\n');
                n += 1;
                if part.len() > AT_ONCE {
                    send.send(std::mem::take(&mut part)).await.map_err(gone)?;
                }
            }
            counts.insert(t.name.to_owned(), n);
        }
        send.send(part).await.map_err(gone)?;
        Ok::<_, Error>(counts)
    }
    .await;
    drop(send);
    let pressed = press.await.map_err(Error::internal)?;
    let path = closing.path.clone();
    let closed = closing.done().await;
    let outcome = match (read, pressed, closed) {
        (Ok(counts), Ok(()), Ok(closed)) => return Ok((closed, counts)),
        (Err(e), _, _) | (_, _, Err(e)) => e,
        (_, Err(e), _) => Error::internal(e),
    };
    let _ = tokio::fs::remove_file(&path).await;
    Err(outcome)
}
