//! A throwaway database for one evaluation: the synthetic users never touch the instance's data.
//! Needs a role allowed to create databases (the owner role used for migrations).

use std::time::Duration;

use bragnan_db::Db;
use bragnan_db::testing::{drop_stale, throwaway_name};
use sqlx::{Connection, PgConnection};

const PREFIX: &str = "bragnan_eval_";

/// An evaluation drops its database itself, even on failure; one older than a day was left by a
/// run that was killed.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

pub struct TempDb {
    pub db: Db,
    admin_url: String,
    name: String,
}

fn with_db_name(url: &str, name: &str) -> String {
    let (head, tail) = match url.split_once('?') {
        Some((h, t)) => (h, Some(t)),
        None => (url, None),
    };
    let base = head.rsplit_once('/').map_or(head, |(b, _)| b);
    match tail {
        Some(t) => format!("{base}/{name}?{t}"),
        None => format!("{base}/{name}"),
    }
}

impl TempDb {
    /// Creates and migrates `bragnan_eval_<unix seconds>_<random>` next to the database of
    /// `admin_url`, after dropping what killed evaluations left behind.
    pub async fn create(admin_url: &str) -> anyhow::Result<Self> {
        let name = throwaway_name(PREFIX);
        let mut admin = PgConnection::connect(admin_url).await?;
        drop_stale(&mut admin, PREFIX, MAX_AGE).await;
        // `name` is generated above, never taken from input.
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut admin)
            .await?;
        let _ = admin.close().await;
        let url = with_db_name(admin_url, &name);
        {
            let mut c = PgConnection::connect(&url).await?;
            for stmt in [
                "CREATE EXTENSION IF NOT EXISTS vector",
                "CREATE EXTENSION IF NOT EXISTS pgcrypto",
                "CREATE EXTENSION IF NOT EXISTS citext",
            ] {
                sqlx::query(stmt).execute(&mut c).await?;
            }
            let _ = c.close().await;
        }
        let db = Db::connect(&url, 8).await?;
        db.migrate().await?;
        Ok(Self {
            db,
            admin_url: admin_url.to_string(),
            name,
        })
    }

    /// Drops the database (connections closed first).
    pub async fn drop_db(self) -> anyhow::Result<()> {
        self.db.system().close().await;
        let mut admin = PgConnection::connect(&self.admin_url).await?;
        // Not `WITH (FORCE)`: our connections are closed, and it fails when PostgreSQL is vacuuming
        // the database, a process only a superuser may end. Without it PostgreSQL stops that one
        // by itself.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {}",
            self.name
        )))
        .execute(&mut admin)
        .await?;
        let _ = admin.close().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_name_is_replaced() {
        assert_eq!(
            with_db_name("postgres://u:p@h:5432/main?sslmode=disable", "x"),
            "postgres://u:p@h:5432/x?sslmode=disable"
        );
        assert_eq!(with_db_name("postgres://h/main", "x"), "postgres://h/x");
    }
}
