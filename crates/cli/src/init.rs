//! `bragnan init`: what a deployment needs before the server starts, in one idempotent command
//! (ADR-0107).
//!
//! The platform templates (deploy/platforms) run it once in a service of their own, before the
//! API, instead of a shell script in their PostgreSQL service:
//!
//! - **the vault master key**, from `BRAGNAN_MASTER_KEY` on the first run, random otherwise; a key
//!   already in the file always wins;
//! - **the database**: the two Bragnan roles, the database and its extensions, the same as
//!   `deploy/compose/initdb/01-roles.sh` does for the installer, connected as the PostgreSQL
//!   superuser. The owner's password is set again on every run, so that it follows the platform's
//!   variable.
//!
//! Files are written with mode 600 and given to the server's user. Nothing that exists is
//! replaced, and no secret is printed.

use std::io::Write as _;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, bail};
use aws_lc_rs::rand::{SecureRandom as _, SystemRandom};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bragnan_db::sqlx::{self, Connection as _, PgConnection, postgres::PgConnectOptions};

/// The roles, the database and the extensions of a Bragnan deployment (ADR-0003).
#[derive(Debug, Clone)]
pub struct Names {
    /// Owns the schema and runs the migrations; the server signs in as this role.
    pub owner: String,
    /// What every request runs as (`SET LOCAL ROLE`): no login, no way around row-level security.
    pub app: String,
    pub database: String,
    /// Where the extensions go first, so that every database created later has them.
    pub template: String,
}

impl Default for Names {
    fn default() -> Self {
        Self {
            owner: "bragnan_owner".into(),
            app: "bragnan_app".into(),
            database: "bragnan".into(),
            template: "template1".into(),
        }
    }
}

/// The extensions the migrations need, in the template and in the database.
pub const EXTENSIONS: [&str; 3] = ["vector", "pgcrypto", "citext"];

#[derive(clap::Args, Debug)]
pub struct Args {
    /// Where the vault master key is written when it is not there yet
    #[arg(
        long,
        env = "BRAGNAN_MASTER_KEY_FILE",
        default_value = "/run/secrets/bragnan/master.key"
    )]
    master_key: PathBuf,
    /// The user and group that own the files written, as UID:GID (the server's)
    #[arg(long, default_value = "10001:10001", value_parser = parse_owner)]
    owner: (u32, u32),
    /// Only the files: leave the database alone
    #[arg(long)]
    no_database: bool,
    /// Keep running once done, for platforms that cannot wait for a service to finish
    #[arg(long)]
    stay: bool,
}

fn parse_owner(s: &str) -> Result<(u32, u32), String> {
    let (u, g) = s.split_once(':').ok_or("expected UID:GID")?;
    Ok((
        u.parse().map_err(|_| "invalid UID")?,
        g.parse().map_err(|_| "invalid GID")?,
    ))
}

pub async fn run(args: Args) -> anyhow::Result<()> {
    let key = std::env::var("BRAGNAN_MASTER_KEY").ok();
    match master_key(&args.master_key, key.as_deref(), args.owner)? {
        Written::Created => println!(
            "vault master key created in {}: keep a copy somewhere safe",
            args.master_key.display()
        ),
        Written::FromEnvironment => println!(
            "vault master key written to {} from BRAGNAN_MASTER_KEY",
            args.master_key.display()
        ),
        Written::Kept { differs: true } => println!(
            "vault master key kept in {}: BRAGNAN_MASTER_KEY is not that key, and the file wins",
            args.master_key.display()
        ),
        Written::Kept { differs: false } => {
            println!("vault master key kept in {}", args.master_key.display());
        }
    }
    if !args.no_database {
        let db = Superuser::from_env()?;
        let password = std::env::var("BRAGNAN_DB_OWNER_PASSWORD")
            .ok()
            .filter(|p| !p.is_empty())
            .context("BRAGNAN_DB_OWNER_PASSWORD is not set: the password the server signs in with")?;
        let names = Names::default();
        let mut c = db.wait(&db.options.clone().database("postgres")).await?;
        database(&db, &mut c, &names, &password).await?;
        println!(
            "database {} ready: roles {} and {}, extensions {}",
            names.database,
            names.owner,
            names.app,
            EXTENSIONS.join(", ")
        );
    }
    println!("ready");
    if args.stay {
        // Nothing left to do: wait to be stopped, as the platform's restart policy expects.
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            _ = term.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    }
    Ok(())
}

/// What happened to a secret file.
#[derive(Debug, PartialEq, Eq)]
pub enum Written {
    Created,
    FromEnvironment,
    /// Already there; `differs` when `BRAGNAN_MASTER_KEY` names another key.
    Kept {
        differs: bool,
    },
}

/// Writes the vault master key unless the file has one: the key given (checked first), or 32
/// random bytes.
pub fn master_key(path: &Path, given: Option<&str>, owner: (u32, u32)) -> anyhow::Result<Written> {
    let given = given.map(str::trim).filter(|k| !k.is_empty());
    if let Some(k) = given {
        bragnan_vault::Keyring::parse(k).map_err(|e| anyhow::anyhow!("BRAGNAN_MASTER_KEY: {}", e.message))?;
    }
    if has_content(path)? {
        secure(path, owner)?;
        let kept =
            std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        return Ok(Written::Kept {
            differs: given.is_some_and(|k| k != kept.trim()),
        });
    }
    let (text, how) = match given {
        Some(k) => (k.to_string(), Written::FromEnvironment),
        None => (STANDARD.encode(random::<32>()?), Written::Created),
    };
    write_new(path, &format!("{text}\n"), owner)?;
    bragnan_vault::Keyring::load(path).map_err(|e| anyhow::anyhow!("{}: {}", path.display(), e.message))?;
    Ok(how)
}

fn random<const N: usize>() -> anyhow::Result<[u8; N]> {
    let mut raw = [0u8; N];
    SystemRandom::new()
        .fill(&mut raw)
        .map_err(|_| anyhow::anyhow!("no random numbers from the system"))?;
    Ok(raw)
}

fn has_content(path: &Path) -> anyhow::Result<bool> {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() => Ok(m.len() > 0),
        Ok(_) => bail!("{} is not a file", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// Creates (or fills an empty) file readable by its owner only, then gives it to `owner`.
fn write_new(path: &Path, text: &str, owner: (u32, u32)) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    f.write_all(text.as_bytes())
        .and_then(|()| f.sync_all())
        .with_context(|| format!("cannot write {}", path.display()))?;
    secure(path, owner)
}

/// Mode 600, owned by `owner`. Changing the owner needs root; a file that already has it is left.
fn secure(path: &Path, (uid, gid): (u32, u32)) -> anyhow::Result<()> {
    let meta = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    if meta.uid() != uid || meta.gid() != gid {
        std::os::unix::fs::chown(path, Some(uid), Some(gid)).with_context(|| {
            format!(
                "cannot give {} to {uid}:{gid} (run this as root, or as that user)",
                path.display()
            )
        })?;
    }
    if meta.permissions().mode() & 0o777 != 0o600 {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .with_context(|| format!("cannot make {} private", path.display()))?;
    }
    Ok(())
}

/// The PostgreSQL superuser, from the variables of the official image.
pub struct Superuser {
    pub options: PgConnectOptions,
    /// How long to wait for PostgreSQL to accept connections.
    pub patience: Duration,
}

impl Superuser {
    fn from_env() -> anyhow::Result<Self> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let password = var("POSTGRES_PASSWORD")
            .context("POSTGRES_PASSWORD is not set: the password of the PostgreSQL superuser")?;
        let port = match var("POSTGRES_PORT") {
            Some(p) => p.parse().context("POSTGRES_PORT is not a port")?,
            None => 5432,
        };
        Ok(Self {
            options: PgConnectOptions::new()
                .host(&var("POSTGRES_HOST").unwrap_or_else(|| "postgres".into()))
                .port(port)
                .username(&var("POSTGRES_USER").unwrap_or_else(|| "postgres".into()))
                .password(&password),
            patience: Duration::from_secs(120),
        })
    }

    /// Connects, trying again while PostgreSQL starts.
    async fn wait(&self, options: &PgConnectOptions) -> anyhow::Result<PgConnection> {
        let deadline = tokio::time::Instant::now() + self.patience;
        loop {
            match PgConnection::connect_with(options).await {
                Ok(c) => return Ok(c),
                Err(e) if tokio::time::Instant::now() < deadline && starting(&e) => {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                Err(e) => return Err(e).context("cannot connect to PostgreSQL as its superuser"),
            }
        }
    }
}

/// Errors that go away once PostgreSQL has started: no answer yet, or "starting up".
fn starting(e: &sqlx::Error) -> bool {
    match e {
        sqlx::Error::Io(_) | sqlx::Error::Tls(_) | sqlx::Error::PoolTimedOut => true,
        sqlx::Error::Database(d) => d.code().as_deref() == Some("57P03"),
        _ => false,
    }
}

/// The roles, the database and its extensions; `c` is a superuser connection to another database
/// than `names.database`. Safe to run on every start.
pub async fn database(
    db: &Superuser,
    c: &mut PgConnection,
    names: &Names,
    owner_password: &str,
) -> anyhow::Result<()> {
    for (role, options) in [
        (&names.owner, "LOGIN CREATEDB"),
        (&names.app, "NOLOGIN NOBYPASSRLS"),
    ] {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
            .bind(role)
            .fetch_one(&mut *c)
            .await?;
        if !exists {
            // `options` is one of the two literals above; the name is quoted by PostgreSQL.
            let sql = quoted(c, &format!("CREATE ROLE %I {options}"), &[role]).await?;
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&mut *c).await?;
        }
    }
    let sql = quoted(c, "ALTER ROLE %I PASSWORD %L", &[&names.owner, owner_password]).await?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&mut *c)
        .await
        .with_context(|| format!("cannot set the password of {}", names.owner))?;
    let sql = quoted(c, "GRANT %I TO %I", &[&names.app, &names.owner]).await?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&mut *c).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
        .bind(&names.database)
        .fetch_one(&mut *c)
        .await?;

    // In the template first, so that every database created from it has them; nobody else may
    // be connected to it while a database is created, so this connection ends before.
    let mut t = db.wait(&db.options.clone().database(&names.template)).await?;
    extensions(&mut t).await?;
    t.close().await?;

    if !exists {
        let sql = quoted(c, "CREATE DATABASE %I OWNER %I", &[&names.database, &names.owner]).await?;
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&mut *c).await?;
    }
    let mut d = db.wait(&db.options.clone().database(&names.database)).await?;
    extensions(&mut d).await?;
    let sql = quoted(&mut d, "ALTER SCHEMA public OWNER TO %I", &[&names.owner]).await?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&mut d).await?;
    d.close().await?;
    Ok(())
}

async fn extensions(c: &mut PgConnection) -> anyhow::Result<()> {
    for ext in EXTENSIONS {
        let sql = quoted(c, "CREATE EXTENSION IF NOT EXISTS %I", &[ext]).await?;
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&mut *c)
            .await
            .with_context(|| format!("cannot install the extension {ext}"))?;
    }
    Ok(())
}

/// A statement with its names and values quoted by PostgreSQL itself (`format` with `%I` and
/// `%L`): utility statements such as `CREATE ROLE` take no parameters.
async fn quoted(c: &mut PgConnection, template: &str, args: &[&str]) -> anyhow::Result<String> {
    let mut q = sqlx::query_scalar::<_, String>(match args.len() {
        1 => "SELECT format($1, $2)",
        2 => "SELECT format($1, $2, $3)",
        _ => bail!("quoted takes one or two arguments"),
    })
    .bind(template);
    for a in args {
        q = q.bind(*a);
    }
    Ok(q.fetch_one(c).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This process's user and group: what owns the files it creates.
    fn me() -> (u32, u32) {
        let d = dir();
        let m = std::fs::metadata(&d).expect("temp dir");
        std::fs::remove_dir_all(&d).expect("clean");
        (m.uid(), m.gid())
    }

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("bragnan-init-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).expect("temp dir");
        d
    }

    #[test]
    fn a_new_key_is_random_private_and_kept_afterwards() {
        let d = dir();
        let path = d.join("secrets/master.key");
        assert_eq!(master_key(&path, None, me()).expect("first"), Written::Created);
        let first = std::fs::read_to_string(&path).expect("key");
        assert_eq!(STANDARD.decode(first.trim()).expect("base64").len(), 32);
        assert_eq!(
            std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            master_key(&path, None, me()).expect("second"),
            Written::Kept { differs: false }
        );
        assert_eq!(std::fs::read_to_string(&path).expect("key"), first);
        std::fs::remove_dir_all(d).expect("clean");
    }

    #[test]
    fn the_platform_key_is_written_once_and_the_file_wins() {
        let d = dir();
        let path = d.join("master.key");
        let given = STANDARD.encode([7u8; 32]);
        assert_eq!(
            master_key(&path, Some(&given), me()).expect("first"),
            Written::FromEnvironment
        );
        assert_eq!(std::fs::read_to_string(&path).expect("key").trim(), given);
        let other = STANDARD.encode([8u8; 32]);
        assert_eq!(
            master_key(&path, Some(&other), me()).expect("second"),
            Written::Kept { differs: true }
        );
        assert_eq!(std::fs::read_to_string(&path).expect("key").trim(), given);
        std::fs::remove_dir_all(d).expect("clean");
    }

    #[test]
    fn a_wrong_key_is_refused_before_anything_is_written() {
        let d = dir();
        let path = d.join("master.key");
        let err = master_key(&path, Some("not a key"), me()).expect_err("refused");
        assert!(err.to_string().starts_with("BRAGNAN_MASTER_KEY:"), "{err}");
        assert!(!path.exists());
        let short = STANDARD.encode([1u8; 16]);
        assert!(master_key(&path, Some(&short), me()).is_err());
        assert!(!path.exists());
        std::fs::remove_dir_all(d).expect("clean");
    }

    #[test]
    fn a_key_left_readable_is_made_private() {
        let d = dir();
        let path = d.join("master.key");
        std::fs::write(&path, format!("{}\n", STANDARD.encode([3u8; 32]))).expect("write");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        assert_eq!(
            master_key(&path, None, me()).expect("kept"),
            Written::Kept { differs: false }
        );
        assert_eq!(
            std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
            0o600
        );
        std::fs::remove_dir_all(d).expect("clean");
    }

    #[test]
    fn owner_is_uid_and_gid() {
        assert_eq!(parse_owner("10001:10001"), Ok((10001, 10001)));
        assert!(parse_owner("10001").is_err());
        assert!(parse_owner("a:b").is_err());
    }

    /// The superuser of the test server: `TEST_SUPERUSER_URL`, or the test database's address
    /// with the user `postgres` and `POSTGRES_SUPERUSER_PASSWORD` (the dev infrastructure's).
    fn superuser() -> Superuser {
        use std::str::FromStr as _;
        let url = std::env::var("TEST_SUPERUSER_URL").ok().or_else(|| {
            let base = std::env::var("TEST_DATABASE_URL")
                .or_else(|_| std::env::var("DATABASE_URL"))
                .ok()?;
            let password = std::env::var("POSTGRES_SUPERUSER_PASSWORD").ok()?;
            let mut url = url::Url::parse(&base).ok()?;
            url.set_username("postgres").ok()?;
            url.set_password(Some(&password)).ok()?;
            Some(url.to_string())
        });
        let url = url.unwrap_or_else(|| {
            panic!(
                "TEST_SUPERUSER_URL, or POSTGRES_SUPERUSER_PASSWORD with TEST_DATABASE_URL, must be set (run `make up`)"
            )
        });
        Superuser {
            options: PgConnectOptions::from_str(&url).expect("superuser URL"),
            patience: Duration::from_secs(10),
        }
    }

    /// Runs twice on throwaway names (roles are shared by the whole server: never the real ones),
    /// the second time with another password, as when the platform's variable changes.
    #[tokio::test]
    async fn the_database_is_prepared_and_preparing_it_again_changes_only_the_password() {
        use bragnan_db::testing::{TEST_PREFIX, throwaway_name};
        let su = superuser();
        let base = bragnan_db::testing::throwaway_name(TEST_PREFIX);
        let names = Names {
            owner: format!("{base}_owner"),
            app: format!("{base}_app"),
            database: throwaway_name(TEST_PREFIX),
            // A template of its own: connecting to template1 would make the CREATE DATABASE of
            // tests running beside this one fail.
            template: throwaway_name(TEST_PREFIX),
        };
        let mut c = su
            .wait(&su.options.clone().database("postgres"))
            .await
            .expect("superuser");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {}", names.template)))
            .execute(&mut c)
            .await
            .expect("template");

        let result = async {
            database(&su, &mut c, &names, "first-password-1").await?;
            database(&su, &mut c, &names, "second-password-2").await?;
            let (login, bypass): (bool, bool) =
                sqlx::query_as("SELECT rolcanlogin, rolbypassrls FROM pg_roles WHERE rolname = $1")
                    .bind(&names.app)
                    .fetch_one(&mut c)
                    .await?;
            assert!(!login && !bypass, "the app role neither signs in nor bypasses row-level security");
            let member: bool = sqlx::query_scalar(
                "SELECT pg_has_role($1, $2, 'MEMBER')",
            )
            .bind(&names.owner)
            .bind(&names.app)
            .fetch_one(&mut c)
            .await?;
            assert!(member, "the owner can act as the app role");
            let owner_options = su
                .options
                .clone()
                .username(&names.owner)
                .password("second-password-2")
                .database(&names.database);
            let mut o = PgConnection::connect_with(&owner_options).await?;
            let (db_owner, schema_owner): (String, String) = sqlx::query_as(
                "SELECT pg_get_userbyid(d.datdba)::text, pg_get_userbyid(n.nspowner)::text \
                 FROM pg_database d, pg_namespace n WHERE d.datname = current_database() AND n.nspname = 'public'",
            )
            .fetch_one(&mut o)
            .await?;
            assert_eq!((db_owner.as_str(), schema_owner.as_str()), (names.owner.as_str(), names.owner.as_str()));
            let installed: Vec<String> =
                sqlx::query_scalar("SELECT extname::text FROM pg_extension ORDER BY extname")
                    .fetch_all(&mut o)
                    .await?;
            for ext in EXTENSIONS {
                assert!(installed.iter().any(|e| e == ext), "{ext} in the database");
            }
            o.close().await?;
            let old = su.options.clone().username(&names.owner).password("first-password-1").database(&names.database);
            assert!(PgConnection::connect_with(&old).await.is_err(), "the old password no longer works");
            let mut t = PgConnection::connect_with(&su.options.clone().database(&names.template)).await?;
            let in_template: i64 =
                sqlx::query_scalar("SELECT count(*) FROM pg_extension WHERE extname = ANY($1)")
                    .bind(EXTENSIONS.map(String::from).to_vec())
                    .fetch_one(&mut t)
                    .await?;
            t.close().await?;
            assert_eq!(in_template, 3, "the extensions are in the template");
            anyhow::Ok(())
        }
        .await;

        for sql in [
            format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", names.database),
            format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", names.template),
            format!("DROP ROLE IF EXISTS {}", names.app),
            format!("DROP ROLE IF EXISTS {}", names.owner),
        ] {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(&mut c)
                .await
                .expect("clean up");
        }
        result.expect("prepared");
    }

    /// The installer, the dev database and CI prepare PostgreSQL with initdb/01-roles.sh: it must
    /// make the same roles and extensions as `init`.
    #[test]
    fn the_installer_script_makes_the_same_database() {
        let script = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/compose/initdb/01-roles.sh"),
        )
        .expect("01-roles.sh");
        let names = Names::default();
        assert!(script.contains(&format!("CREATE ROLE {} LOGIN CREATEDB", names.owner)));
        assert!(script.contains(&format!("CREATE ROLE {} NOLOGIN NOBYPASSRLS", names.app)));
        assert!(script.contains(&format!("GRANT {} TO {}", names.app, names.owner)));
        assert!(script.contains(&format!(
            "CREATE DATABASE {} OWNER {}",
            names.database, names.owner
        )));
        assert!(script.contains(&format!("ALTER SCHEMA public OWNER TO {}", names.owner)));
        assert!(script.contains(&format!("\\connect {}", names.template)));
        let in_script: Vec<&str> = script
            .lines()
            .filter_map(|l| l.trim().strip_prefix("CREATE EXTENSION IF NOT EXISTS "))
            .map(|e| e.trim_end_matches(';'))
            .collect();
        for ext in EXTENSIONS {
            assert_eq!(
                in_script.iter().filter(|e| **e == ext).count(),
                2,
                "{ext} in the template and in the database"
            );
        }
        assert_eq!(in_script.len(), 2 * EXTENSIONS.len());
    }
}
