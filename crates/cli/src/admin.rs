//! Instance administration from a shell on the server: configuration check, doctor, updates,
//! API tokens, the agent kill switch and background tasks. Every command reads the same
//! environment as the API and worker; nothing here prints a secret except a token the operator
//! has just asked for.

use std::path::Path;

use anyhow::{Context, bail};
use bragnan_api::health_center::{self, Status};
use bragnan_core::config::Config;
use bragnan_db::{AuditEntry, Db, Scope, audit, sqlx};
use bragnan_identity::api_tokens::{self, Access};
use clap::{Subcommand, ValueEnum};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

#[derive(Subcommand)]
pub enum ConfigAction {
    /// Validate the configuration and show what it sets (secrets are never printed)
    Check,
}

#[derive(Subcommand)]
pub enum UpdateAction {
    /// Show this version and the releases found by the last check
    Status,
    /// Queue a check of the release manifest now (the worker runs it)
    Check,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum AccessArg {
    Read,
    Full,
}

/// The roles that come with Bragnan (ADR-0096).
#[derive(Clone, Copy, ValueEnum)]
pub enum RoleArg {
    Owner,
    Administrator,
    Manager,
    Member,
    Restricted,
    Guest,
}

impl RoleArg {
    pub fn key(self) -> &'static str {
        match self {
            RoleArg::Owner => "owner",
            RoleArg::Administrator => "administrator",
            RoleArg::Manager => "manager",
            RoleArg::Member => "member",
            RoleArg::Restricted => "restricted",
            RoleArg::Guest => "guest",
        }
    }
}

#[derive(Subcommand)]
pub enum TokenAction {
    /// List the API tokens that still work for an account
    List {
        #[arg(long)]
        email: String,
    },
    /// Create an API token for an administrator account (shown once)
    Create {
        /// Email of an instance administrator
        #[arg(long)]
        email: String,
        #[arg(long)]
        name: String,
        #[arg(long, value_enum, default_value = "read")]
        access: AccessArg,
        /// Days before it expires (1 to 366)
        #[arg(long, default_value_t = 30)]
        days: i64,
    },
    /// Revoke a token (for example one that leaked)
    Revoke {
        #[arg(long)]
        email: String,
        id: Uuid,
    },
}

#[derive(Subcommand)]
pub enum AgentAction {
    /// Show whether agents are stopped, for the instance and per account
    Status,
    /// Stop agents: every agent of the instance, or one account's with --email
    Pause {
        #[arg(long)]
        email: Option<String>,
    },
    /// Let agents run again (the instance switch, or one account's with --email)
    Resume {
        #[arg(long)]
        email: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum TaskAction {
    /// Background tasks by queue and status, then the latest ones
    List {
        /// Only this status: queued, running, done, failed, dead or cancelled
        #[arg(long)]
        status: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// Run a task that gave up (status dead) once more
    Retry { id: Uuid },
    /// Cancel a task that has not started
    Cancel { id: Uuid },
}

// ---------------------------------------------------------------------------------------------
// config check

/// One line of the configuration report: `ok` false means the instance will not work as set.
pub struct Finding {
    pub ok: bool,
    pub text: String,
}

fn yes_no(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

/// What the configuration sets, then the problems with files it points at.
pub fn config_report(cfg: &Config) -> (Vec<String>, Vec<Finding>) {
    let mut lines = vec![
        format!("mode: {}", cfg.mode),
        format!("public URL: {}", cfg.public_url),
        format!("listening on: {}", cfg.bind_addr),
        format!("database pool: {} connection(s)", cfg.db_max_connections),
        format!("vault key file: {}", cfg.master_key_file.display()),
        format!("storage: {}", cfg.storage_dir.display()),
        format!(
            "logs: {:?}{}",
            cfg.log_format,
            cfg.log_dir
                .as_ref()
                .map(|d| format!(", files in {} kept {} days", d.display(), cfg.log_keep_days))
                .unwrap_or_default()
        ),
        format!(
            "metrics: {}{}",
            yes_no(cfg.metrics_enabled),
            if cfg.metrics_enabled {
                format!(" on {}", cfg.metrics_addr)
            } else {
                String::new()
            }
        ),
        format!("trust proxy headers: {}", yes_no(cfg.trust_proxy_headers)),
        format!(
            "email: {}",
            cfg.smtp.as_ref().map_or(
                "not set here (an administrator can set it in the app)".to_string(),
                |s| format!("{}:{}", s.host, s.port)
            )
        ),
        format!(
            "single sign-on: {}",
            cfg.oidc.as_ref().map_or("off".to_string(), |o| o.issuer.clone())
        ),
        format!(
            "update checks: {}",
            cfg.updates.as_ref().map_or("off".to_string(), |u| format!(
                "{} ({})",
                u.manifest_url, u.channel
            ))
        ),
        format!(
            "malware scan: {}",
            cfg.files.clamav_addr.clone().unwrap_or_else(|| "off".into())
        ),
        format!("app registries read: {}", cfg.apps.registries.len()),
        format!(
            "app registry served: {}",
            cfg.apps
                .registry
                .as_ref()
                .map_or("no".to_string(), |r| r.name.clone())
        ),
    ];
    if cfg.apps.allow_unsigned {
        lines.push("unsigned apps: allowed".into());
    }
    let mut findings = Vec::new();
    findings.push(key_file(&cfg.master_key_file));
    findings.push(writable_dir("storage", &cfg.storage_dir));
    findings.push(writable_dir("app data", &cfg.apps.data_dir));
    if let Some(d) = &cfg.log_dir {
        findings.push(writable_dir("log", d));
    }
    if cfg.mode == bragnan_core::config::Mode::Production && cfg.apps.allow_unsigned {
        findings.push(Finding {
            ok: false,
            text: "unsigned apps are allowed in production".into(),
        });
    }
    (lines, findings)
}

fn key_file(path: &Path) -> Finding {
    match std::fs::metadata(path) {
        Err(_) => Finding {
            ok: false,
            text: format!("the vault key file {} cannot be read", path.display()),
        },
        Ok(m) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if m.permissions().mode() & 0o077 != 0 {
                    return Finding {
                        ok: false,
                        text: format!(
                            "the vault key file {} can be read by other users (chmod 600 it)",
                            path.display()
                        ),
                    };
                }
            }
            let _ = m;
            Finding {
                ok: true,
                text: "vault key file readable by its owner only".into(),
            }
        }
    }
}

fn writable_dir(what: &str, dir: &Path) -> Finding {
    if let Err(e) = std::fs::create_dir_all(dir) {
        return Finding {
            ok: false,
            text: format!("the {what} folder {} cannot be created: {e}", dir.display()),
        };
    }
    let probe = dir.join(format!(".bragnan-write-check-{}", Uuid::new_v4().simple()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            Finding {
                ok: true,
                text: format!("{what} folder writable"),
            }
        }
        Err(e) => Finding {
            ok: false,
            text: format!("the {what} folder {} is not writable: {e}", dir.display()),
        },
    }
}

pub fn config_check() -> anyhow::Result<bool> {
    let cfg = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            println!("✗ {e}");
            return Ok(false);
        }
    };
    let (lines, findings) = config_report(&cfg);
    for l in lines {
        println!("  {l}");
    }
    let mut ok = true;
    for f in findings {
        println!("{} {}", if f.ok { "✓" } else { "✗" }, f.text);
        ok &= f.ok;
    }
    Ok(ok)
}

// ---------------------------------------------------------------------------------------------
// doctor

fn mark(s: Status) -> &'static str {
    match s {
        Status::Ok => "✓",
        Status::Off => "·",
        Status::Accepted => "=",
        Status::Unknown => "?",
        Status::Warning => "!",
        Status::Critical => "✗",
    }
}

/// Writes the model provider the host supplies (ADR-0050). The administrator exists either way:
/// a failure is reported and the API tries again when it starts.
pub async fn managed_provider(cfg: &Config, db: &Db) {
    let outcome = match bragnan_vault::Keyring::load(&cfg.master_key_file) {
        Ok(ring) => {
            let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(ring));
            bragnan_agent::providers::ensure_managed(db, &envelope, cfg.mode, cfg.managed_provider.as_ref())
                .await
                .map(|_| ())
        }
        Err(e) => Err(e),
    };
    if let Err(e) = outcome {
        eprintln!(
            "The model provider of your hosting could not be set up now ({}); it is set up when the server starts.",
            e.message
        );
    }
}

/// Sets the mode the installer was told, as the owner who was just created.
pub async fn install_mode(cfg: &Config, db: &Db, session: &str) {
    match bragnan_vault::Keyring::load(&cfg.master_key_file) {
        Ok(ring) => {
            let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(ring));
            let state = bragnan_api::AppState::new(cfg.clone(), db.clone(), envelope);
            bragnan_api::routes::autonomy::at_setup(&state, session, None).await;
        }
        Err(e) => eprintln!(
            "The assistant asks before acting for now ({}): choose how free it is in Administration, Autonomy.",
            e.message
        ),
    }
}

/// Saves the settings the installer was told, as the owner who was just created (ADR-0153, ADR-0156, ADR-0157).
pub async fn install_settings(cfg: &Config, db: &Db, owner: bragnan_db::Scope) {
    match bragnan_vault::Keyring::load(&cfg.master_key_file) {
        Ok(ring) => {
            let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(ring));
            for missed in bragnan_agent::first_install::settings(cfg, db, &envelope, owner).await {
                eprintln!("{missed}");
            }
        }
        Err(e) => eprintln!(
            "The browser, the home screen and the features you chose were not saved ({}): choose them in Administration.",
            e.message
        ),
    }
}

/// What to do about how the instance is set up (ADR-0198).
fn advice(check: &str) -> Option<&'static str> {
    Some(match check {
        "admins_sign_in" => {
            "Some administrators sign in with a password alone: they add a second step in My Bragnan, Security."
        }
        "assistant_freedom" => {
            "The assistant acts without asking for others, or no longer asks for what always does: Administration, Autonomy."
        }
        "sensitive_features" => {
            "They open a way in or let something out: turn off those nobody uses in Administration, Features."
        }
        "new_accounts" => "Anybody can get an account here: set BRAGNAN_OIDC_CREATE_ACCOUNTS=false.",
        "idle_accounts" => "Turn off the accounts of people who left: Administration, Members.",
        "backup_secrecy" => {
            "Whoever finds the file can read it: ./install.sh backup --age-recipient <your public key>."
        }
        _ => return None,
    })
}

/// Runs the health center's instance checks. False when one of them is critical.
pub async fn doctor(cfg: Config, db: Db) -> anyhow::Result<bool> {
    let ring = match bragnan_vault::Keyring::load(&cfg.master_key_file) {
        Ok(r) => r,
        Err(e) => {
            println!("✗ vault keys: {}", e.message);
            return Ok(false);
        }
    };
    let state = bragnan_api::AppState::new(cfg, db, bragnan_vault::Envelope::new(std::sync::Arc::new(ring)));
    let checks = health_center::instance(&state).await;
    for c in &checks {
        let facts = match &c.facts {
            serde_json::Value::Object(m) if m.is_empty() => String::new(),
            f => format!("  {f}"),
        };
        println!("{} {:<18} {:?}{facts}", mark(c.status), c.id, c.status);
        if let Some(advice) = advice(c.id).filter(|_| c.status == Status::Warning) {
            println!("    {advice}");
        }
    }
    println!("(✓ ok, = left as it is, · off, ? cannot tell, ! warning, ✗ critical; details in Health)");
    Ok(!checks.iter().any(|c| c.status == Status::Critical))
}

// ---------------------------------------------------------------------------------------------
// updates

pub async fn update(cfg: &Config, db: &Db, action: UpdateAction) -> anyhow::Result<()> {
    match action {
        UpdateAction::Status => {
            println!("this version: {}", env!("CARGO_PKG_VERSION"));
            let Some(u) = &cfg.updates else {
                println!(
                    "update checks are off: this build has no release list (set BRAGNAN_UPDATE_MANIFEST_URL)"
                );
                return Ok(());
            };
            println!("channel: {}", u.channel);
            let (checked_at, error, releases, checks_on): (
                Option<OffsetDateTime>,
                Option<String>,
                serde_json::Value,
                bool,
            ) = sqlx::query_as("SELECT checked_at, error, releases, checks_on FROM update_status")
                .fetch_one(db.system())
                .await?;
            if !checks_on {
                println!(
                    "update checks are off: an administrator switched them off in Administration → Updates"
                );
                return Ok(());
            }
            match checked_at {
                Some(t) => println!("last check: {}", t.format(&Rfc3339)?),
                None => println!("last check: never"),
            }
            if let Some(e) = error {
                println!("last check failed: {e}");
            }
            let mut list = releases.as_array().cloned().unwrap_or_default();
            // Found before an update, a version may be the one that runs now.
            list.retain(|r| {
                let version = r.get("version").and_then(|v| v.as_str()).unwrap_or_default();
                bragnan_releases::is_newer(version, env!("CARGO_PKG_VERSION"))
            });
            if list.is_empty() {
                println!("no newer release");
            }
            for r in list {
                println!(
                    "newer: {} ({})",
                    r.get("version").and_then(|v| v.as_str()).unwrap_or("?"),
                    r.get("published_at").and_then(|v| v.as_str()).unwrap_or("?")
                );
            }
            println!(
                "to update: Administration → Updates, or `./install.sh update` on installs made by install.sh (docs/operations/updates.md)"
            );
        }
        UpdateAction::Check => {
            if cfg.updates.is_none() {
                bail!("update checks are off (set BRAGNAN_UPDATE_MANIFEST_URL)");
            }
            let job = bragnan_queue::NewJob::new("maintenance", "updates.check", serde_json::json!({}))
                .priority(5)
                .max_attempts(1);
            bragnan_queue::Queue::new(db.clone()).enqueue(job).await?;
            println!("check queued; run `bragnan update status` in a moment");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// tokens

async fn account(db: &Db, email: &str) -> anyhow::Result<(Scope, bool)> {
    let row: Option<(Uuid, Uuid, bool)> =
        sqlx::query_as(
            "SELECT u.tenant_id, u.id, 'server' = ANY (r.capabilities) FROM users u JOIN roles r ON r.id = u.role_id
              WHERE lower(u.email) = lower($1)",
        )
            .bind(email)
            .fetch_optional(db.system())
            .await?;
    let (tenant_id, user_id, admin) = row.with_context(|| format!("no account with the email {email}"))?;
    Ok((Scope { tenant_id, user_id }, admin))
}

async fn operator_audit(
    tx: &mut bragnan_db::Tx,
    scope: Scope,
    action: &'static str,
    target: Uuid,
) -> anyhow::Result<()> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "system",
            target_type: Some("api_token"),
            target_id: Some(target.to_string()),
            metadata: serde_json::json!({ "via": "cli", "user_id": scope.user_id }),
            ..AuditEntry::new(action, "success")
        },
    )
    .await?;
    Ok(())
}

pub async fn token(db: &Db, action: TokenAction) -> anyhow::Result<()> {
    match action {
        TokenAction::List { email } => {
            let (scope, _) = account(db, &email).await?;
            let mut tx = db.scoped(scope).await?;
            let tokens = api_tokens::list(&mut tx, scope).await?;
            tx.commit().await?;
            if tokens.is_empty() {
                println!("no working token for {email}");
            }
            for t in tokens {
                println!(
                    "{}  {}…  {:?}  expires {}  last used {}  {}",
                    t.id,
                    t.hint,
                    t.access,
                    t.expires_at.format(&Rfc3339)?,
                    t.last_used_at
                        .map(|d| d.format(&Rfc3339))
                        .transpose()?
                        .unwrap_or_else(|| "never".into()),
                    t.name
                );
            }
        }
        TokenAction::Create {
            email,
            name,
            access,
            days,
        } => {
            let plain = create_token(db, &email, &name, access, days).await?;
            println!("Token for {email} (shown once; store it like a password):\n{plain}");
        }
        TokenAction::Revoke { email, id } => {
            let (scope, _) = account(db, &email).await?;
            let mut tx = db.scoped(scope).await?;
            api_tokens::revoke(&mut tx, scope, id)
                .await
                .map_err(|e| anyhow::anyhow!(e.message))
                .context("no such working token for this account")?;
            operator_audit(&mut tx, scope, "auth.api_token.revoked_by_operator", id).await?;
            tx.commit().await?;
            println!("revoked");
        }
    }
    Ok(())
}

/// Creates a token for an administrator account; other accounts make their own in the web app.
/// Like every API token it never carries administrator powers.
pub async fn create_token(
    db: &Db,
    email: &str,
    name: &str,
    access: AccessArg,
    days: i64,
) -> anyhow::Result<String> {
    let (scope, admin) = account(db, email).await?;
    if !admin {
        bail!("{email} is not an instance administrator; people create their own tokens in Settings");
    }
    let access = match access {
        AccessArg::Read => Access::Read,
        AccessArg::Full => Access::Full,
    };
    let mut tx = db.scoped(scope).await?;
    let (row, plain) = api_tokens::create(&mut tx, scope, name, access, days, &Default::default())
        .await
        .map_err(|e| anyhow::anyhow!(e.message))?;
    operator_audit(&mut tx, scope, "auth.api_token.created_by_operator", row.id).await?;
    tx.commit().await?;
    Ok(plain.expose().clone())
}

/// Gives `email` a role that comes with Bragnan, from the server's console. Never leaves an instance
/// without an owner who can sign in.
pub async fn give_role(db: &Db, email: &str, role: RoleArg) -> anyhow::Result<()> {
    let (scope, _) = account(db, email).await?;
    let mut tx = db.system().begin().await?;
    sqlx::query("UPDATE users SET role_id = provided_role(tenant_id, $2), updated_at = now() WHERE id = $1")
        .bind(scope.user_id)
        .bind(role.key())
        .execute(&mut *tx)
        .await?;
    let owners: i64 = sqlx::query_scalar("SELECT count(*) FROM users_who_can('owners') WHERE tenant_id = $1")
        .bind(scope.tenant_id)
        .fetch_one(&mut *tx)
        .await?;
    if owners == 0 {
        bail!("{email} is the only owner: give the owner role to someone else first");
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "system",
            target_type: Some("user"),
            target_id: Some(scope.user_id.to_string()),
            metadata: serde_json::json!({ "role": role.key() }),
            ..AuditEntry::new("admin.user.role_changed", "success")
        },
    )
    .await
    .map_err(|e| anyhow::anyhow!(e.message))?;
    tx.commit().await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// agent kill switch

/// The oldest administrator: the instance switch is changed in an administrator's name.
async fn first_admin(db: &Db) -> anyhow::Result<Scope> {
    let row: Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT tenant_id, id FROM users_who_can('features') ORDER BY created_at LIMIT 1")
            .fetch_optional(db.system())
            .await?;
    let (tenant_id, user_id) = row.context("the instance is not set up yet")?;
    Ok(Scope { tenant_id, user_id })
}

/// Pauses (`halted`) or resumes agents. Returns how many runs were stopped.
pub async fn set_halted(db: &Db, email: Option<&str>, halted: bool) -> anyhow::Result<u64> {
    match email {
        None => {
            let scope = first_admin(db).await?;
            let mut tx = db.scoped(scope).await?;
            bragnan_agent::policy::set_instance_halted(&mut tx, halted)
                .await
                .map_err(|e| anyhow::anyhow!(e.message))?;
            tx.commit().await?;
            Ok(0)
        }
        Some(email) => {
            let (scope, _) = account(db, email).await?;
            let mut tx = db.scoped(scope).await?;
            let n = bragnan_agent::policy::set_agent_halted(&mut tx, scope, halted)
                .await
                .map_err(|e| anyhow::anyhow!(e.message))?;
            tx.commit().await?;
            Ok(n)
        }
    }
}

pub async fn agent(db: &Db, action: AgentAction) -> anyhow::Result<()> {
    match action {
        AgentAction::Status => {
            let halted: bool = sqlx::query_scalar("SELECT agents_halted FROM instance_settings")
                .fetch_optional(db.system())
                .await?
                .unwrap_or(false);
            println!(
                "instance: {}",
                if halted {
                    "agents stopped"
                } else {
                    "agents allowed"
                }
            );
            let stopped: Vec<(String,)> = sqlx::query_as(
                "SELECT u.email FROM agents a JOIN users u ON u.id = a.owner_user_id
                 WHERE a.halted_at IS NOT NULL ORDER BY u.email",
            )
            .fetch_all(db.system())
            .await?;
            if stopped.is_empty() {
                println!("no account has stopped its agent");
            }
            for (email,) in stopped {
                println!("stopped by its owner: {email}");
            }
        }
        AgentAction::Pause { email } => {
            let n = set_halted(db, email.as_deref(), true).await?;
            match email {
                None => println!("every agent is stopped until `bragnan agent resume`"),
                Some(e) => println!("the agent of {e} is stopped ({n} run(s) cancelled)"),
            }
        }
        AgentAction::Resume { email } => {
            set_halted(db, email.as_deref(), false).await?;
            match email {
                None => println!("agents may run again (accounts that stopped their own stay stopped)"),
                Some(e) => println!("the agent of {e} may run again"),
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// background tasks

/// id, queue, kind, status, attempts, max attempts, last change, last error.
type JobRow = (
    Uuid,
    String,
    String,
    String,
    i32,
    i32,
    OffsetDateTime,
    Option<String>,
);

const STATUSES: [&str; 6] = ["queued", "running", "done", "failed", "dead", "cancelled"];

pub async fn task(db: &Db, action: TaskAction) -> anyhow::Result<()> {
    let queue = bragnan_queue::Queue::new(db.clone());
    match action {
        TaskAction::List { status, limit } => {
            if let Some(s) = &status
                && !STATUSES.contains(&s.as_str())
            {
                bail!("status must be one of {}", STATUSES.join(", "));
            }
            if !(1..=500).contains(&limit) {
                bail!("limit must be 1 to 500");
            }
            for (q, s, n) in queue.stats().await? {
                println!("{q:<14} {s:<10} {n}");
            }
            // Payloads are not shown: they may carry personal data.
            let rows: Vec<JobRow> = sqlx::query_as(
                "SELECT id, queue, kind, status::text, attempts, max_attempts, updated_at, last_error
                     FROM jobs WHERE ($1::text IS NULL OR status::text = $1)
                     ORDER BY updated_at DESC LIMIT $2",
            )
            .bind(status)
            .bind(limit)
            .fetch_all(db.system())
            .await?;
            println!();
            for (id, q, kind, s, attempts, max, at, err) in rows {
                println!(
                    "{id}  {q}/{kind}  {s}  {attempts}/{max}  {}",
                    at.format(&Rfc3339)?
                );
                if let Some(e) = err {
                    println!("    {}", e.chars().take(200).collect::<String>());
                }
            }
        }
        TaskAction::Retry { id } => {
            if !queue.retry_dead(id).await? {
                bail!("no task {id} that gave up");
            }
            println!("queued again");
        }
        TaskAction::Cancel { id } => {
            if !queue.cancel(id).await? {
                bail!("no task {id} waiting to start");
            }
            println!("cancelled");
        }
    }
    Ok(())
}

/// The password on the first line of standard input (`--password-stdin`), without its line end.
pub fn password_from_stdin() -> anyhow::Result<String> {
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .context("could not read the password from standard input")?;
    let password = line.trim_end_matches(['\r', '\n']).to_owned();
    if password.is_empty() {
        bail!("no password on standard input");
    }
    Ok(password)
}

/// Asks for a new password twice on the terminal, without echo (`stty -echo`, restored even when
/// reading fails).
pub fn ask_password() -> anyhow::Result<String> {
    use std::io::{IsTerminal, Write};
    if !std::io::stdin().is_terminal() {
        bail!("no terminal to ask for the password: pipe it with --password-stdin");
    }
    struct Echo;
    impl Drop for Echo {
        fn drop(&mut self) {
            let _ = std::process::Command::new("stty").arg("echo").status();
        }
    }
    let read = |prompt: &str| -> anyhow::Result<String> {
        eprint!("{prompt}");
        std::io::stderr().flush().ok();
        let _restore = Echo;
        let hidden = std::process::Command::new("stty")
            .arg("-echo")
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !hidden {
            bail!("could not hide the typing on this terminal: pipe the password with --password-stdin");
        }
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .context("could not read the password")?;
        eprintln!();
        Ok(line.trim_end_matches(['\r', '\n']).to_owned())
    };
    loop {
        let first = read("Password (at least 12 characters): ")?;
        if first.is_empty() {
            continue;
        }
        if read("Same password again: ")? == first {
            return Ok(first);
        }
        eprintln!("The two passwords differ; try again.");
    }
}

/// A refused input in words: the installer shows this line and asks again.
pub fn explain(e: &bragnan_core::Error) -> String {
    if e.fields.is_empty() {
        return e.message.clone();
    }
    e.fields
        .iter()
        .map(|f| match (f.field.as_str(), f.code.as_str()) {
            ("password", "too_short") => "the password needs at least 12 characters".to_owned(),
            ("password", "too_long") => "the password is too long".to_owned(),
            ("password", "contains_email") => "the password must not contain the email address".to_owned(),
            ("password", "too_repetitive") => "the password needs at least 4 different characters".to_owned(),
            ("email", _) => "the email address is not valid".to_owned(),
            ("locale", _) => format!(
                "the language must be one of {}",
                bragnan_core::locale::codes().collect::<Vec<_>>().join(", ")
            ),
            ("timezone", _) => "the time zone is not a known IANA name (e.g. Europe/Paris)".to_owned(),
            (field, "required") => format!("{field} is required"),
            (field, "too_long") => format!("{field} is too long"),
            (field, code) => format!("{field}: {code}"),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use bragnan_db::testing::fresh_db;

    async fn seed(db: &Db, email: &str, admin: bool) -> Scope {
        let (tenant, user, ws) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let pool = db.system();
        sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
            .bind(tenant)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO users (id, tenant_id, email, display_name, role_id)
             VALUES ($1, $2, $3, 'A', provided_role($2, CASE WHEN $4 THEN 'owner' ELSE 'member' END))",
        )
        .bind(user)
        .bind(tenant)
        .bind(email)
        .bind(admin)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
        )
        .bind(ws)
        .bind(tenant)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
        Scope {
            tenant_id: tenant,
            user_id: user,
        }
    }

    #[tokio::test]
    async fn tokens_are_only_issued_to_administrators_and_audited() {
        let db = fresh_db().await;
        seed(&db, "admin@example.test", true).await;
        seed(&db, "ada@example.test", false).await;
        let err = create_token(&db, "ada@example.test", "ci", AccessArg::Read, 30)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not an instance administrator"));
        let plain = create_token(&db, "ADMIN@example.test", "ci", AccessArg::Full, 30)
            .await
            .unwrap();
        assert!(plain.starts_with(api_tokens::PREFIX));
        let (ctx, access) = api_tokens::authenticate(&db, &plain).await.unwrap().unwrap();
        // A token acts as the person, never with administrator powers.
        assert!(!ctx.capabilities.any_administration());
        assert_eq!(access, Access::Full);
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log WHERE action = 'auth.api_token.created_by_operator'",
        )
        .fetch_one(db.system())
        .await
        .unwrap();
        assert_eq!(n, 1);
    }

    #[tokio::test]
    async fn the_console_gives_a_role_back_and_never_takes_the_last_owner() {
        let db = fresh_db().await;
        seed(&db, "admin@example.test", true).await;
        let ada = seed(&db, "ada@example.test", false).await;
        let role = async || -> String {
            sqlx::query_scalar("SELECT r.key FROM users u JOIN roles r ON r.id = u.role_id WHERE u.id = $1")
                .bind(ada.user_id)
                .fetch_one(db.system())
                .await
                .unwrap()
        };
        give_role(&db, "ADA@example.test", RoleArg::Owner).await.unwrap();
        assert_eq!(role().await, "owner");
        let err = give_role(&db, "ada@example.test", RoleArg::Guest)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("only owner"));
        assert_eq!(role().await, "owner");
        assert!(
            give_role(&db, "nobody@example.test", RoleArg::Owner)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn agents_pause_and_resume_for_the_instance_or_one_account() {
        let db = fresh_db().await;
        seed(&db, "admin@example.test", true).await;
        let ada = seed(&db, "ada@example.test", false).await;
        let instance = || async {
            sqlx::query_scalar::<_, bool>("SELECT agents_halted FROM instance_settings")
                .fetch_one(db.system())
                .await
                .unwrap()
        };
        set_halted(&db, None, true).await.unwrap();
        assert!(instance().await);
        set_halted(&db, None, false).await.unwrap();
        assert!(!instance().await);

        set_halted(&db, Some("ada@example.test"), true).await.unwrap();
        let halted: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT halted_at FROM agents WHERE owner_user_id = $1")
                .bind(ada.user_id)
                .fetch_one(db.system())
                .await
                .unwrap();
        assert!(halted.is_some());
        assert!(set_halted(&db, Some("nobody@example.test"), true).await.is_err());
    }

    #[test]
    fn config_report_flags_a_readable_key_file_and_never_prints_secrets() {
        let dir = std::env::temp_dir().join(format!("bragnan-cli-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = dir.join("master.key");
        std::fs::write(&key, "k").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let vars = [
            ("BRAGNAN_PUBLIC_URL", "https://bragnan.example.test".to_string()),
            ("DATABASE_URL", "postgres://u:do-not-print-me@db/x".to_string()),
            ("BRAGNAN_MASTER_KEY_FILE", key.display().to_string()),
            ("BRAGNAN_STORAGE_DIR", dir.join("objects").display().to_string()),
            ("BRAGNAN_APPS_DIR", dir.join("apps").display().to_string()),
        ];
        let cfg =
            Config::from_lookup(|k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone())).unwrap();
        let (lines, findings) = config_report(&cfg);
        assert!(lines.iter().all(|l| !l.contains("do-not-print-me")));
        #[cfg(unix)]
        assert!(findings.iter().any(|f| !f.ok && f.text.contains("chmod 600")));
        assert!(
            findings
                .iter()
                .any(|f| f.ok && f.text == "storage folder writable")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refused_input_is_explained_in_words() {
        let e = bragnan_core::Error::field("password", "too_short");
        assert_eq!(super::explain(&e), "the password needs at least 12 characters");
        let e = bragnan_core::Error::new(bragnan_core::ErrorKind::Conflict, "already set up");
        assert_eq!(super::explain(&e), "already set up");
    }
}

// ---------------------------------------------------------------------------------------------
// the check against robots of the sign-in

/// Turns the check against robots off (ADR-0278), for an instance where nobody can pass it any more. The running server
/// takes it up at once.
pub async fn robot_check_off(cfg: &Config, db: &Db) -> anyhow::Result<&'static str> {
    if cfg.robot_check.is_some() {
        bail!(
            "BRAGNAN_ROBOT_CHECK is set in the environment of this server: remove it there, then restart Bragnan"
        );
    }
    let mut tx = db.system().begin().await?;
    let removed = sqlx::query("DELETE FROM instance_options WHERE unit = 'robot_check'")
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if removed == 0 {
        return Ok("The check against robots was not on; nothing changed.");
    }
    sqlx::query("SELECT pg_notify('bragnan_settings', 'robot_check')")
        .execute(&mut *tx)
        .await?;
    audit(
        &mut tx,
        AuditEntry {
            actor_type: "system",
            target_type: Some("instance_options"),
            metadata: serde_json::json!({ "setting": "robot_check" }),
            ..AuditEntry::new("instance.settings.cleared", "success")
        },
    )
    .await
    .map_err(|e| anyhow::anyhow!(e.message))?;
    tx.commit().await?;
    Ok("The check against robots of the sign-in is off.")
}
