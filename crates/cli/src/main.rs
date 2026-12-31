//! `bragnan` — administration CLI for self-hosted instances.

use anyhow::{Context, bail};
use bragnan_core::config::{Config, Mode};
use bragnan_db::Db;
use bragnan_identity::PersonName;
use bragnan_identity::bootstrap::{self, BootstrapInput, BootstrapState};
use bragnan_memory::local_models::{self, Catalog, Store, valid_model_name};
use clap::{Parser, Subcommand};
use utoipa::OpenApi;

mod admin;
mod apps;
mod init;
mod release;

#[derive(Parser)]
#[command(name = "bragnan", version, about = "Administer a Bragnan instance")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum ReleaseAction {
    /// Create a release signing key (written with mode 600) and print its public key
    Keygen {
        /// Where to write the private key; an existing file is never overwritten
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Check a release manifest and write its signature next to it (`<manifest>.sig`)
    Sign {
        /// The release manifest (JSON)
        manifest: std::path::PathBuf,
        /// The private key file from `bragnan release keygen`
        #[arg(long)]
        key: std::path::PathBuf,
    },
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
    /// Local embedding models (semantic memory search)
    Embeddings {
        #[command(subcommand)]
        action: EmbeddingsAction,
    },
    /// Reproducible evaluation of memory, retrieval, isolation, forgetting and context routing
    /// (synthetic data in a throwaway database; no language model is called)
    Eval {
        #[command(subcommand)]
        action: EvalAction,
    },
    /// Release signing for maintainers: key pair and manifest signature (never needed on an instance)
    Release {
        #[command(subcommand)]
        action: ReleaseAction,
    },
    /// Apps: build, sign and check packages; manage the instance catalogue
    App {
        #[command(subcommand)]
        action: apps::AppAction,
    },
    /// Before the server starts: the vault master key and the database roles, created when
    /// missing (the platform templates run it; safe to run again)
    Init(init::Args),
    /// First start: apply migrations and print the one-time setup link (same as
    /// `admin bootstrap-token`)
    Setup,
    /// Configuration: validate it and show what it sets
    Config {
        #[command(subcommand)]
        action: admin::ConfigAction,
    },
    /// Run the instance health checks (exits with 1 when one is critical)
    Doctor,
    /// Release updates: what is available, check now
    Update {
        #[command(subcommand)]
        action: admin::UpdateAction,
    },
    /// API tokens: list, create for an administrator, revoke
    Token {
        #[command(subcommand)]
        action: admin::TokenAction,
    },
    /// Agent kill switch for the whole instance or one account
    Agent {
        #[command(subcommand)]
        action: admin::AgentAction,
    },
    /// Background tasks (the job queue): list, retry, cancel
    Task {
        #[command(subcommand)]
        action: admin::TaskAction,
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
    /// Create the first administrator from the server's console (no setup link needed).
    /// The password is asked without echo, or read from standard input with --password-stdin;
    /// it is never taken from an argument or the environment.
    Create {
        /// Email of the administrator (they sign in with it)
        #[arg(long)]
        email: String,
        /// Their name, as shown in the app: the first word is their first name, the rest their last name
        #[arg(long, required_unless_present = "first_name", conflicts_with = "first_name")]
        name: Option<String>,
        /// Their first name, when it is more than one word
        #[arg(long)]
        first_name: Option<String>,
        /// Their last name, beside --first-name
        #[arg(long, requires = "first_name")]
        last_name: Option<String>,
        /// Language of the interface, by its code (en, fr, es, it, de, nl, pt, sv, da, nb, fi, zh, ja,
        /// ko, ar, hi, az, hy, ka, tr, ru, uk)
        #[arg(long, default_value = "en")]
        locale: String,
        /// Time zone (IANA name, e.g. Europe/Paris)
        #[arg(long, default_value = "UTC")]
        timezone: String,
        /// Read the password from the first line of standard input
        #[arg(long)]
        password_stdin: bool,
    },
    /// Turn two-step sign-in off for an account that lost its authenticator and recovery codes
    ResetTwoFactor {
        /// Email of the account
        #[arg(long)]
        email: String,
    },
    /// Turn the check against robots of the sign-in off, when nobody can pass it any more
    RobotCheckOff,
    /// Give an account one of the roles that come with Bragnan, for an instance whose owners cannot
    /// sign in any more
    GiveRole {
        /// Email of the account
        #[arg(long)]
        email: String,
        /// owner, administrator, manager, member, restricted or guest
        #[arg(long)]
        role: admin::RoleArg,
    },
}

#[derive(Subcommand)]
enum VaultAction {
    /// Show loaded master key versions and how many secrets use each
    Status,
    /// Queue a background re-encryption of every secret to the newest master key version
    Rotate,
}

#[derive(Subcommand)]
enum EmbeddingsAction {
    /// Show the embedding settings, the installed models and how much is indexed
    Status,
    /// Install a model of the catalog (downloaded and checked, as the button of the app does), or
    /// one from a directory holding its ONNX export (nothing is downloaded)
    Install {
        /// Directory with model.onnx, tokenizer.json, config.json, special_tokens_map.json and
        /// tokenizer_config.json, instead of a download
        #[arg(long)]
        from: Option<std::path::PathBuf>,
        /// The model of the catalog, or the name a model from a directory gets
        #[arg(long, default_value = local_models::DEFAULT_MODEL)]
        name: String,
        /// With --from: version recorded with every vector (change it when the files change)
        #[arg(long, default_value = "1", requires = "from")]
        version: String,
        /// Also make it the instance's embedding model
        #[arg(long)]
        activate: bool,
    },
    /// Remove an installed model (not the one in use)
    Remove { name: String },
    /// Use an installed local model (vectors are rebuilt in the background; search switches when done)
    Use { name: String },
    /// Turn embeddings off (search uses words only)
    Off,
    /// Queue a catch-up of missing vectors now
    Reindex,
}

#[derive(clap::Args)]
struct EvalArgs {
    /// Seed of the synthetic dataset (the same seed gives the same data)
    #[arg(long, default_value_t = 7)]
    seed: u64,
    /// Synthetic users (languages rotate: en, fr, de, es, it)
    #[arg(long, default_value_t = 5)]
    users: usize,
    /// Facts per user
    #[arg(long, default_value_t = 8)]
    facts: usize,
    /// Distractor memories per user
    #[arg(long, default_value_t = 12)]
    noise: usize,
    /// Embeddings: `none` (words only), `local:NAME` (an installed local model) or `test-hash`
    /// (the hashed test double, test/demo mode only)
    #[arg(long, default_value = "none")]
    embedder: String,
}

#[derive(Subcommand)]
enum EvalAction {
    /// Run the evaluation and write report.json and report.md
    Run {
        #[command(flatten)]
        args: EvalArgs,
        /// Also search for better context-router thresholds
        #[arg(long)]
        calibrate: bool,
        /// Output directory
        #[arg(long, default_value = "eval-report")]
        out: std::path::PathBuf,
    },
    /// Search the context-router thresholds that best separate topics for this embedder
    Calibrate {
        #[command(flatten)]
        args: EvalArgs,
        /// Store the best thresholds for the instance (only if they beat the defaults)
        #[arg(long)]
        write: bool,
    },
}

async fn queue_sweep(db: Db) -> anyhow::Result<()> {
    let job = bragnan_queue::NewJob::new("memory", "memory.sweep", serde_json::json!({}))
        .idempotency_key(format!("memory.sweep:cli:{}", bragnan_core::ids::new_id()))
        .max_attempts(2);
    bragnan_queue::Queue::new(db).enqueue(job).await?;
    Ok(())
}

async fn set_local_model(db: &Db, name: Option<&str>) -> anyhow::Result<()> {
    let (mode, model) = match name {
        Some(n) => ("local", Some(n)),
        None => ("off", None),
    };
    bragnan_db::sqlx::query(
        "UPDATE instance_settings SET embedding_mode = $1, embedding_model = $2, embedding_provider_id = NULL",
    )
    .bind(mode)
    .bind(model)
    .execute(db.system())
    .await?;
    Ok(())
}

/// The instance's local models (the same files and catalog as the app).
fn model_store(cfg: &Config) -> Store {
    Store::new(
        cfg.storage_dir.join("models").join("embeddings"),
        Catalog::builtin(),
    )
}

/// Downloads a model of the catalog with a line of progress.
async fn download_model(store: &Store, name: &str) -> anyhow::Result<()> {
    let Some(m) = store.catalog().get(name) else {
        let known: Vec<&str> = store.catalog().models.iter().map(|m| m.id.as_str()).collect();
        bail!(
            "{name} is not in the catalog ({}); use --from to install another model",
            known.join(", ")
        );
    };
    let mb = |b: u64| b / (1024 * 1024);
    eprintln!(
        "{} ({}, {} MB) from {}",
        m.name,
        m.license,
        mb(m.size()),
        m.source
    );
    let install = store.install(name, bragnan_net::Policy::PublicOnly);
    tokio::pin!(install);
    loop {
        tokio::select! {
            r = &mut install => {
                r?;
                return Ok(());
            }
            () = tokio::time::sleep(std::time::Duration::from_secs(5)) =>
                eprintln!("{} of {} MB", mb(store.received(name)), mb(m.size())),
        }
    }
}

async fn embeddings(action: EmbeddingsAction) -> anyhow::Result<()> {
    let (cfg, db) = connect().await?;
    let store = model_store(&cfg);
    match action {
        EmbeddingsAction::Status => {
            let (mode, model, active): (String, Option<String>, Option<String>) = bragnan_db::sqlx::query_as(
                "SELECT embedding_mode, embedding_model, embedding_active FROM instance_settings LIMIT 1",
            )
            .fetch_one(db.system())
            .await?;
            println!("mode:   {mode}");
            println!("model:  {}", model.as_deref().unwrap_or("(default)"));
            println!(
                "active: {}",
                active.as_deref().unwrap_or("none (search uses words only)")
            );
            if let Some(a) = &active {
                let (done, total) = bragnan_memory::embed::coverage(db.system(), a).await?;
                println!("indexed: {done} of {total} texts");
            }
            let installed = store.installed();
            println!("installed in {}:", store.dir().display());
            for i in &installed {
                println!("  {} (version {})", i.name, i.version);
            }
            if installed.is_empty() {
                println!("  none");
            }
            println!("catalog:");
            for m in &store.catalog().models {
                println!(
                    "  {} ({}, {} MB, {})",
                    m.id,
                    m.tier,
                    m.size() / (1024 * 1024),
                    m.license
                );
            }
            match local_models::engine() {
                Ok(()) => {}
                Err("build") => println!(
                    "note: this build was made without the local-embeddings feature; the worker must have it"
                ),
                Err(_) => println!("note: ONNX Runtime does not load here (see ORT_DYLIB_PATH)"),
            }
        }
        EmbeddingsAction::Install {
            from,
            name,
            version,
            activate,
        } => {
            if !valid_model_name(&name) {
                bail!("invalid model name: use letters, digits, '-', '_' and '.'");
            }
            if version.trim().is_empty() || version.len() > 50 {
                bail!("invalid version");
            }
            match &from {
                Some(from) => {
                    for f in local_models::FILES {
                        if !from.join(f).is_file() {
                            bail!("{} is missing {f}", from.display());
                        }
                    }
                    store.install_from(from, &name, version.trim()).await?;
                }
                None => download_model(&store, &name).await?,
            }
            println!(
                "installed {name} (version {}) in {}",
                store.version(&name).unwrap_or_default(),
                store.path(&name).display()
            );
            bragnan_agent::embedding_models::installed(&db, &store, &name).await?;
            if activate {
                set_local_model(&db, Some(&name)).await?;
                queue_sweep(db).await?;
                println!("now the instance's embedding model; vectors are being rebuilt in the background");
            }
        }
        EmbeddingsAction::Remove { name } => {
            bragnan_agent::embedding_models::remove(&db, &store, &name)
                .await
                .map_err(|e| match e.fields.first().map(|f| f.code.as_str()) {
                    Some("model_in_use") => anyhow::anyhow!("{name} is in use: choose another model first"),
                    Some("model_installing") => anyhow::anyhow!("{name} is being installed"),
                    _ => anyhow::anyhow!("{name}: {}", e.message),
                })?;
            println!("removed {name}");
        }
        EmbeddingsAction::Use { name } => {
            if store.version(&name).is_none() {
                bail!("{name} is not installed (see `bragnan embeddings status`)");
            }
            set_local_model(&db, Some(&name)).await?;
            queue_sweep(db).await?;
            println!("using {name}; search switches to it once every text has a vector");
        }
        EmbeddingsAction::Off => {
            set_local_model(&db, None).await?;
            println!("embeddings turned off; search uses words only");
        }
        EmbeddingsAction::Reindex => {
            queue_sweep(db).await?;
            println!("catch-up queued; the worker computes missing vectors in the background");
        }
    }
    Ok(())
}

type BoxedEmbedder = Box<dyn bragnan_memory::embed::Embedder>;

fn eval_embedder(cfg: &Config, spec: &str) -> anyhow::Result<(Option<BoxedEmbedder>, bool)> {
    match spec {
        "none" | "words" => Ok((None, false)),
        "test-hash" => {
            let Some(h) = bragnan_memory::embed::HashEmbedder::new(cfg.mode) else {
                bail!("the hashed test embedder exists only in test and demo modes");
            };
            Ok((Some(Box::new(h)), true))
        }
        other => {
            let Some(name) = other.strip_prefix("local:") else {
                bail!("unknown embedder {other}: use none, local:NAME or test-hash");
            };
            let store = model_store(cfg);
            let Some(version) = store.version(name) else {
                bail!("{name} is not installed (see `bragnan embeddings status`)");
            };
            local_embedder(&store.path(name), name, &version)
        }
    }
}

#[cfg(feature = "local-embeddings")]
fn local_embedder(
    dir: &std::path::Path,
    name: &str,
    version: &str,
) -> anyhow::Result<(Option<BoxedEmbedder>, bool)> {
    let e = bragnan_memory::embed::LocalEmbedder::load(dir, name, version)
        .map_err(|e| anyhow::anyhow!(e.message))?;
    Ok((Some(Box::new(e)), false))
}

#[cfg(not(feature = "local-embeddings"))]
fn local_embedder(_: &std::path::Path, _: &str, _: &str) -> anyhow::Result<(Option<BoxedEmbedder>, bool)> {
    bail!("this build cannot run local models: rebuild with --features local-embeddings")
}

async fn eval(action: EvalAction) -> anyhow::Result<()> {
    let cfg = Config::from_env().context("invalid configuration")?;
    let (args, calibrate, out, write) = match action {
        EvalAction::Run { args, calibrate, out } => (args, calibrate, Some(out), false),
        EvalAction::Calibrate { args, write } => (args, true, None, write),
    };
    if args.users == 0 || args.users > 200 || args.facts == 0 || args.facts > 200 || args.noise > 1000 {
        bail!("users must be 1..=200, facts 1..=200 and noise at most 1000");
    }
    let (embedder, test_double) = eval_embedder(&cfg, &args.embedder)?;
    let opts = bragnan_evals::Options {
        spec: bragnan_evals::corpus::Spec {
            seed: args.seed,
            users: args.users,
            facts_per_user: args.facts,
            noise_per_user: args.noise,
            ..bragnan_evals::corpus::Spec::default()
        },
        calibrate,
    };
    eprintln!("evaluating in a throwaway database (the instance's data is not touched)…");
    let report =
        bragnan_evals::evaluate(cfg.database_url.expose(), embedder.as_deref(), test_double, opts).await?;
    if let Some(out) = out {
        std::fs::create_dir_all(&out).with_context(|| format!("cannot create {}", out.display()))?;
        std::fs::write(out.join("report.json"), serde_json::to_string_pretty(&report)?)?;
        std::fs::write(out.join("report.md"), report.markdown())?;
        println!("{}", report.markdown());
        println!("written to {}", out.display());
    } else if let Some(c) = &report.calibration {
        println!(
            "{}: default F1 {:.3}, best F1 {:.3} (attach {:.3}, new below {:.3}, margin {:.3}, stay {:.3}; {} candidates)",
            c.key,
            c.default_f1,
            c.best_f1,
            c.best.attach,
            c.best.new_below,
            c.best.margin,
            c.best.stay,
            c.candidates_tried
        );
        if write {
            if test_double {
                bail!("thresholds measured with the test double are not stored");
            }
            if c.best_f1 <= c.default_f1 {
                println!("the defaults are already the best; nothing stored");
            } else {
                let db = Db::connect(cfg.database_url.expose(), 2).await?;
                bragnan_db::sqlx::query(
                    "UPDATE instance_settings SET router_calibration = \
                     COALESCE(router_calibration, '{}'::jsonb) || jsonb_build_object($1::text, $2::jsonb)",
                )
                .bind(&c.key)
                .bind(serde_json::to_value(c.best)?)
                .execute(db.system())
                .await?;
                println!("stored for {}", c.key);
            }
        }
    }
    if !report.guarantees_hold() {
        bail!("a guarantee failed: isolation or forgetting is not perfect (see the report)");
    }
    Ok(())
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

const DEMO_EMAIL: &str = "demo@bragnan.invalid";

/// Random, and nothing else: a password that holds the name of its address is refused.
fn demo_password() -> String {
    bragnan_core::token::issue("").plaintext.expose().clone()
}

fn parse_yes(s: &str) -> Result<bool, String> {
    Ok(s == "yes" || s == "true" || s == "1")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let cli = Cli::parse();
    match cli.command {
        Command::Embeddings { action } => embeddings(action).await?,
        Command::Eval { action } => eval(action).await?,
        Command::Release { action } => match action {
            ReleaseAction::Keygen { out } => {
                let public = release::keygen(&out)?;
                println!(
                    "Private key written to {} (keep it secret, offline if you can).",
                    out.display()
                );
                println!("Public key, for BRAGNAN_UPDATE_PUBLIC_KEY:\n{public}");
            }
            ReleaseAction::Sign { manifest, key } => {
                let body = std::fs::read(&manifest)
                    .with_context(|| format!("cannot read {}", manifest.display()))?;
                let key = std::fs::read_to_string(&key)
                    .with_context(|| format!("cannot read {}", key.display()))?;
                let sig = release::sign(&body, &key)?;
                let mut out = manifest.clone().into_os_string();
                out.push(".sig");
                std::fs::write(&out, format!("{sig}\n"))?;
                println!("Signature written to {}", std::path::Path::new(&out).display());
            }
        },
        Command::Init(args) => init::run(args).await?,
        Command::App { action } => apps::run(action, connect).await?,
        Command::Openapi => {
            println!("{}", bragnan_api::openapi::ApiDoc::openapi().to_pretty_json()?);
        }
        Command::Status { url } => {
            // With a URL, no configuration is needed (container health checks).
            let base = match url {
                Some(url) => url,
                None => format!("http://{}", Config::from_env()?.bind_addr),
            };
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
        Command::Config {
            action: admin::ConfigAction::Check,
        } => {
            if !admin::config_check()? {
                std::process::exit(1);
            }
        }
        Command::Doctor => {
            let (cfg, db) = connect().await?;
            if !admin::doctor(cfg, db).await? {
                std::process::exit(1);
            }
        }
        Command::Update { action } => {
            let (cfg, db) = connect_migrated().await?;
            admin::update(&cfg, &db, action).await?;
        }
        Command::Token { action } => {
            let (_, db) = connect_migrated().await?;
            admin::token(&db, action).await?;
        }
        Command::Agent { action } => {
            let (_, db) = connect_migrated().await?;
            admin::agent(&db, action).await?;
        }
        Command::Task { action } => {
            let (_, db) = connect_migrated().await?;
            admin::task(&db, action).await?;
        }
        Command::Setup
        | Command::Admin {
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
        Command::Admin {
            action:
                AdminAction::Create {
                    email,
                    name,
                    first_name,
                    last_name,
                    locale,
                    timezone,
                    password_stdin,
                },
        } => {
            let password = if password_stdin {
                admin::password_from_stdin()?
            } else {
                admin::ask_password()?
            };
            let (cfg, db) = connect().await?;
            db.migrate().await?;
            let admin = bootstrap::FirstAdmin {
                email,
                password,
                name: PersonName::given(first_name.as_deref(), last_name.as_deref(), name.as_deref())
                    .map_err(|e| anyhow::anyhow!(admin::explain(&e)))?,
                locale,
                timezone,
            };
            let out = bootstrap::create_first_admin(&db, admin, cfg.bootstrap_ttl, cfg.session_ttl)
                .await
                .map_err(|e| anyhow::anyhow!(admin::explain(&e)))?;
            // What the installer was told about how much the assistant does without asking (ADR-0097).
            if cfg.install_mode != bragnan_core::config::INSTALL_MODES[0] {
                admin::install_mode(&cfg, &db, out.session.token.expose()).await;
            }
            // What the installer was told to add, installed in the background (ADR-0062, ADR-0100).
            for missed in bragnan_agent::first_install::ask(&cfg, &db, &model_store(&cfg), out.user_id).await
            {
                eprintln!("{missed}");
            }
            let scope = bragnan_db::Scope {
                tenant_id: out.tenant_id,
                user_id: out.user_id,
            };
            if cfg.install_browser.is_some()
                || cfg.install_helpers_browser.is_some()
                || cfg.install_layout.is_some()
                || !cfg.install_features.is_empty()
            {
                admin::install_settings(&cfg, &db, scope).await;
            }
            // The session issued with the account is not needed here: sign in from the browser.
            bragnan_identity::session::revoke(&db, scope, out.session.id).await?;
            // The provider the host supplies, if any, is ready before the first sign-in (ADR-0050).
            if cfg.managed_provider.is_some() {
                admin::managed_provider(&cfg, &db).await;
            }
            println!("Administrator created. Sign in at {}", cfg.public_url);
        }
        Command::Admin {
            action: AdminAction::ResetTwoFactor { email },
        } => {
            let (_, db) = connect().await?;
            if bragnan_identity::mfa::admin_reset(&db, &email)
                .await
                .map_err(|e| anyhow::anyhow!(e.message))?
            {
                println!(
                    "Two-step sign-in is now off for {email}. They can sign in with their password and set it up again."
                );
            } else {
                println!("Two-step sign-in was not on for {email}; nothing changed.");
            }
        }
        Command::Admin {
            action: AdminAction::RobotCheckOff,
        } => {
            let (cfg, db) = connect().await?;
            println!("{}", admin::robot_check_off(&cfg, &db).await?);
        }
        Command::Admin {
            action: AdminAction::GiveRole { email, role },
        } => {
            let (_, db) = connect().await?;
            admin::give_role(&db, &email, role).await?;
            println!("{email} now has the role \"{}\".", role.key());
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
            let password = demo_password();
            bootstrap::complete(
                &db,
                BootstrapInput {
                    token: token.expose().clone(),
                    email: DEMO_EMAIL.into(),
                    password: password.clone(),
                    name: PersonName::split("Demo User (fictional)")?,
                    locale: "en".into(),
                    timezone: "UTC".into(),
                },
                cfg.session_ttl,
                &Default::default(),
            )
            .await?;
            println!(
                "Demo administrator created (fictional data):\n  email:    {DEMO_EMAIL}\n  password: {password}"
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

/// The configuration with the settings saved in the app (ADR-0083), as the server runs with. Those
/// cannot be read without the vault key: the environment alone is used then.
async fn with_saved_settings(cfg: Config, db: &Db) -> anyhow::Result<Config> {
    let Ok(ring) = bragnan_vault::Keyring::load(&cfg.master_key_file) else {
        return Ok(cfg);
    };
    let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(ring));
    Ok(bragnan_settings::Environment::default()
        .load(db.system(), &envelope)
        .await?)
}

/// Like `connect`, for commands that read the schema: refuses while migrations are pending.
async fn connect_migrated() -> anyhow::Result<(Config, Db)> {
    let (cfg, db) = connect().await?;
    let (_, pending) = db.migration_status().await?;
    if !pending.is_empty() {
        bail!(
            "{} database migration(s) pending: run `bragnan db migrate` (or `make db-migrate`) first",
            pending.len()
        );
    }
    Ok((with_saved_settings(cfg, &db).await?, db))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_account_has_a_password_its_address_allows() {
        bragnan_identity::password::check_policy(&demo_password(), DEMO_EMAIL).expect("accepted");
    }
}
