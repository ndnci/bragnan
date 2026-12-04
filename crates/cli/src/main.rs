//! `bragnan` — administration CLI for self-hosted instances.

use anyhow::{Context, bail};
use bragnan_core::config::{Config, Mode};
use bragnan_db::Db;
use bragnan_identity::bootstrap::{self, BootstrapInput, BootstrapState};
use clap::{Parser, Subcommand};
use utoipa::OpenApi;

#[derive(Parser)]
#[command(name = "bragnan", version, about = "Administer a Bragnan instance")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Database operations
    Db {
        #[command(subcommand)]
        action: DbAction,
    },
    /// Instance administration
    Admin {
        #[command(subcommand)]
        action: AdminAction,
    },
    /// Demo data (refused in production)
    Demo {
        #[command(subcommand)]
        action: DemoAction,
    },
    /// Vault key management
    Vault {
        #[command(subcommand)]
        action: VaultAction,
    },
    /// Print the OpenAPI document (JSON) to stdout
    Openapi,
    /// Check that the API answers its readiness probe
    Status {
        /// Base URL of the API (defaults to http://BRAGNAN_BIND_ADDR)
        #[arg(long)]
        url: Option<String>,
    },
}

#[derive(Subcommand)]
enum DbAction {
    /// Apply pending migrations
    Migrate,
    /// Show applied and pending migrations
    Status,
}

#[derive(Subcommand)]
enum AdminAction {
    /// Invalidate previous setup links and issue a new one-time setup link
    BootstrapToken,
}

#[derive(Subcommand)]
enum VaultAction {
    /// Show loaded master key versions and how many secrets use each
    Status,
    /// Queue a background re-encryption of every secret to the newest master key version
    Rotate,
}

#[derive(Subcommand)]
enum DemoAction {
    /// Create a fictional demo administrator (only in demo/test mode)
    Seed {
        /// Allow seeding even when BRAGNAN_MODE=production (never recommended)
        #[arg(long, env = "FORCE_DEMO_IN_PRODUCTION", value_parser = parse_yes)]
        force_in_production: Option<bool>,
    },
}

fn parse_yes(s: &str) -> Result<bool, String> {
    Ok(s == "yes" || s == "true" || s == "1")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let cli = Cli::parse();
    match cli.command {
        Command::Openapi => {
            println!("{}", bragnan_api::openapi::ApiDoc::openapi().to_pretty_json()?);
        }
        Command::Status { url } => {
            let cfg = Config::from_env()?;
            let base = url.unwrap_or_else(|| format!("http://{}", cfg.bind_addr));
            let ok = probe(&format!("{base}/readyz")).await;
            println!("{}", if ok { "ready" } else { "not ready" });
            if !ok {
                std::process::exit(1);
            }
        }
        Command::Db { action } => {
            let (_, db) = connect().await?;
            match action {
                DbAction::Migrate => {
                    db.migrate().await?;
                    println!("migrations applied");
                }
                DbAction::Status => {
                    let (applied, pending) = db.migration_status().await?;
                    println!("applied: {}", applied.len());
                    for v in &applied {
                        println!("  ✓ {v}");
                    }
                    println!("pending: {}", pending.len());
                    for v in &pending {
                        println!("  · {v}");
                    }
                }
            }
        }
        Command::Admin {
            action: AdminAction::BootstrapToken,
        } => {
            let (cfg, db) = connect().await?;
            db.migrate().await?;
            match bootstrap::rotate(&db, cfg.bootstrap_ttl).await? {
                BootstrapState::Issued { token, expires_at } => println!(
                    "One-time setup link (expires {}):\n{}/setup#token={}",
                    expires_at.format(&time::format_description::well_known::Rfc3339)?,
                    cfg.public_url,
                    token.expose()
                ),
                BootstrapState::Initialized => bail!("instance already set up; bootstrap is closed"),
                BootstrapState::Pending { .. } => unreachable!("rotate always issues"),
            }
        }
        Command::Vault { action } => {
            let (cfg, db) = connect().await?;
            let ring =
                bragnan_vault::Keyring::load(&cfg.master_key_file).map_err(|e| anyhow::anyhow!(e.message))?;
            let (_, pending) = db.migration_status().await?;
            if !pending.is_empty() {
                bail!(
                    "{} database migration(s) pending: run `bragnan db migrate` (or `make db-migrate`) first",
                    pending.len()
                );
            }
            match action {
                VaultAction::Status => {
                    println!(
                        "master key versions loaded: {:?} (current v{})",
                        ring.versions(),
                        ring.current_version()
                    );
                    for (version, count) in bragnan_vault::rewrap::status(&db).await? {
                        let note = if ring.versions().contains(&(version as u32)) {
                            ""
                        } else {
                            "  ← key NOT loaded"
                        };
                        println!("  v{version}: {count} secret(s){note}");
                    }
                }
                VaultAction::Rotate => {
                    let job = bragnan_queue::NewJob::new(
                        "maintenance",
                        bragnan_vault::rewrap::REWRAP_KIND,
                        serde_json::json!({}),
                    )
                    .idempotency_key(format!("vault.rewrap.v{}", ring.current_version()));
                    let queued = bragnan_queue::Queue::new(db).enqueue(job).await?;
                    println!(
                        "re-wrap to v{} queued ({queued:?}); the worker processes it in the background",
                        ring.current_version()
                    );
                }
            }
        }
        Command::Demo {
            action: DemoAction::Seed { force_in_production },
        } => {
            let (cfg, db) = connect().await?;
            if cfg.mode == Mode::Production && force_in_production != Some(true) {
                bail!(
                    "refusing to seed demo data in production (set FORCE_DEMO_IN_PRODUCTION=yes to override)"
                );
            }
            db.migrate().await?;
            let BootstrapState::Issued { token, .. } = bootstrap::rotate(&db, cfg.bootstrap_ttl).await?
            else {
                bail!("instance already initialized; demo seeding only works on a fresh instance");
            };
            let password = format!("demo-{}", bragnan_core::token::issue("").plaintext.expose());
            bootstrap::complete(
                &db,
                BootstrapInput {
                    token: token.expose().clone(),
                    email: "demo@bragnan.invalid".into(),
                    password: password.clone(),
                    display_name: "Demo User (fictional)".into(),
                    agent_name: "Bragnan".into(),
                    locale: "en".into(),
                    timezone: "UTC".into(),
                },
                cfg.session_ttl,
                &Default::default(),
            )
            .await?;
            println!(
                "Demo administrator created (fictional data):\n  email:    demo@bragnan.invalid\n  password: {password}"
            );
        }
    }
    Ok(())
}

async fn connect() -> anyhow::Result<(Config, Db)> {
    let cfg = Config::from_env().context("invalid configuration")?;
    let db = Db::connect(cfg.database_url.expose(), 2).await?;
    Ok((cfg, db))
}

/// Minimal HTTP/1.1 GET without extra dependencies (status line check only).
async fn probe(url: &str) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Some(rest) = url.strip_prefix("http://") else {
        eprintln!("only http:// URLs are supported for the local probe");
        return false;
    };
    let (host, path) = rest
        .split_once('/')
        .map(|(h, p)| (h, format!("/{p}")))
        .unwrap_or((rest, "/".into()));
    let Ok(mut s) = tokio::net::TcpStream::connect(host).await else {
        return false;
    };
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    if s.write_all(req.as_bytes()).await.is_err() {
        return false;
    }
    let mut buf = vec![0u8; 64];
    let n = s.read(&mut buf).await.unwrap_or(0);
    String::from_utf8_lossy(&buf[..n]).starts_with("HTTP/1.1 200")
}
