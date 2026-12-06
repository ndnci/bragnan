//! `bragnan app`: build and sign app packages (for app authors) and manage the instance catalogue
//! (for administrators on the server).

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use bragnan_apps::{catalog, manifest, package, runtime::Runtime};
use bragnan_db::{Db, Scope, sqlx};
use clap::Subcommand;

#[derive(Subcommand)]
pub enum AppAction {
    /// Create a publisher key (written with mode 600) and print its public key
    Keygen {
        /// Where to write the private key; an existing file is never overwritten
        #[arg(long)]
        out: PathBuf,
    },
    /// Check an app folder or package: manifest, files, signature and module
    Validate {
        /// An app folder (with manifest.json) or a .bragnan package
        path: PathBuf,
        /// Also apply the rules for publishing to a registry (screenshots, links)
        #[arg(long)]
        publish: bool,
    },
    /// Build a package from an app folder, signed when a key is given
    Package {
        /// The app folder (with manifest.json)
        dir: PathBuf,
        /// The package to write (`.bragnan`)
        #[arg(long)]
        out: PathBuf,
        /// Publisher private key from `bragnan app keygen`
        #[arg(long)]
        key: Option<PathBuf>,
    },
    /// Add a package to this instance's catalogue (people can then install it)
    Add {
        package: PathBuf,
        /// Email of the administrator adding it (recorded in the audit log)
        #[arg(long)]
        admin: String,
    },
    /// List the catalogue: apps, versions, signatures, installs and blocks
    List,
    /// Emergency disable: stop an app (every version) for everyone at once
    Block {
        app_id: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        admin: String,
    },
}

async fn admin_scope(db: &Db, email: &str) -> anyhow::Result<Scope> {
    let row: Option<(uuid::Uuid, uuid::Uuid, bool)> =
        sqlx::query_as("SELECT tenant_id, id, is_instance_admin FROM users WHERE lower(email) = lower($1)")
            .bind(email)
            .fetch_optional(db.system())
            .await?;
    match row {
        Some((tenant_id, user_id, true)) => Ok(Scope { tenant_id, user_id }),
        Some(_) => bail!("{email} is not an instance administrator"),
        None => bail!("no account with the email {email}"),
    }
}

fn describe(pkg: &package::Package) {
    let m = &pkg.manifest;
    println!("{} {} — {}", m.id, m.version, manifest::localized(&m.name, "en"));
    println!("  checksum: {}", pkg.checksum);
    match &pkg.signer {
        Some(k) => println!("  signed by: {k}"),
        None => println!("  unsigned"),
    }
    let perms = m.permission_list();
    if perms.is_empty() {
        println!("  permissions: none");
    } else {
        println!("  permissions: {}", perms.join(", "));
    }
    for t in &m.tools {
        println!(
            "  tool {} ({:?}, {:?})",
            m.tool_name(&t.name),
            t.effect,
            t.effective_risk()
        );
    }
}

fn load(path: &Path) -> anyhow::Result<package::Package> {
    if path.is_dir() {
        Ok(package::build(path, None)?.1)
    } else {
        let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
        Ok(package::read(&bytes)?)
    }
}

pub async fn run(
    action: AppAction,
    connect: impl AsyncFnOnce() -> anyhow::Result<(bragnan_core::config::Config, Db)>,
) -> anyhow::Result<()> {
    match action {
        AppAction::Keygen { out } => {
            if out.exists() {
                bail!(
                    "{} already exists; refusing to overwrite a signing key",
                    out.display()
                );
            }
            let (private, public) = package::generate_key()?;
            crate::release::write_private(&out, private.as_bytes())?;
            println!("Private key written to {} (keep it secret).", out.display());
            println!("Public key, for BRAGNAN_APP_PUBLISHER_KEYS:\n{public}");
        }
        AppAction::Validate { path, publish } => {
            let pkg = load(&path)?;
            if pkg.manifest.module.is_some() {
                Runtime::new()?.load(&pkg)?;
            }
            if publish {
                pkg.manifest.check_publishable()?;
            }
            describe(&pkg);
            println!("OK");
        }
        AppAction::Package { dir, out, key } => {
            let key = key
                .map(|k| std::fs::read_to_string(&k).with_context(|| format!("cannot read {}", k.display())))
                .transpose()?;
            let (bytes, pkg) = package::build(&dir, key.as_deref())?;
            if pkg.manifest.module.is_some() {
                Runtime::new()?.load(&pkg)?;
            }
            std::fs::write(&out, &bytes).with_context(|| format!("cannot write {}", out.display()))?;
            describe(&pkg);
            println!("Written to {} ({} bytes)", out.display(), bytes.len());
        }
        AppAction::Add { package: path, admin } => {
            let (cfg, db) = connect().await?;
            let scope = admin_scope(&db, &admin).await?;
            let bytes = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
            let trust = catalog::Trust {
                publisher_keys: cfg.apps.publisher_keys.clone(),
                allow_unsigned: cfg.apps.allow_unsigned,
            };
            let p = catalog::add_package(&db, scope, &Runtime::new()?, &trust, &bytes, "upload")
                .await
                .map_err(|e| anyhow::anyhow!(e.message))?;
            println!(
                "Added {} {} ({}).",
                p.app_id,
                p.version,
                if p.trusted {
                    "trusted publisher"
                } else {
                    "not from a trusted publisher"
                }
            );
        }
        AppAction::List => {
            let (_, db) = connect().await?;
            let rows: Vec<(String, String, bool, bool, Option<String>)> = sqlx::query_as(
                "SELECT app_id, version, signer IS NOT NULL, trusted, app_block_reason(checksum)
                 FROM app_packages ORDER BY app_id, added_at",
            )
            .fetch_all(db.system())
            .await?;
            let usage = catalog::usage(&db)
                .await
                .map_err(|e| anyhow::anyhow!(e.message))?;
            let checksums: Vec<(String, String, String)> =
                sqlx::query_as("SELECT app_id, version, checksum FROM app_packages")
                    .fetch_all(db.system())
                    .await?;
            if rows.is_empty() {
                println!("The catalogue is empty.");
            }
            for (app_id, version, signed, trusted, blocked) in rows {
                let installs = checksums
                    .iter()
                    .find(|(a, v, _)| *a == app_id && *v == version)
                    .and_then(|(_, _, c)| usage.get(c))
                    .copied()
                    .unwrap_or(0);
                let trust = match (signed, trusted) {
                    (true, true) => "trusted",
                    (true, false) => "signed, unknown publisher",
                    _ => "unsigned",
                };
                let state = blocked.map(|r| format!(" BLOCKED: {r}")).unwrap_or_default();
                println!("{app_id} {version}  {trust}  {installs} installs{state}");
            }
        }
        AppAction::Block {
            app_id,
            reason,
            admin,
        } => {
            let (_, db) = connect().await?;
            let scope = admin_scope(&db, &admin).await?;
            catalog::block(&db, scope, catalog::BlockTarget::App(app_id.clone()), &reason)
                .await
                .map_err(|e| anyhow::anyhow!(e.message))?;
            println!("{app_id} is blocked for everyone; its tools stop at the next call.");
        }
    }
    Ok(())
}
