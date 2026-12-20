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
        /// The Python runtime, to check a Python app (scripts/python-runtime.sh builds it)
        #[arg(long)]
        python_runtime: Option<PathBuf>,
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
        /// The Python runtime, to check a Python app (scripts/python-runtime.sh builds it)
        #[arg(long)]
        python_runtime: Option<PathBuf>,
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
    /// Submit a signed package to an instance that serves a registry, for review
    Submit {
        package: PathBuf,
        /// The registry instance, e.g. https://apps.example.org
        #[arg(long)]
        registry: String,
        /// A file holding an API token (`bgk_…`, full access) of your account on that instance
        #[arg(long)]
        token_file: PathBuf,
        /// What changed and how to try it, for the reviewers
        #[arg(long, default_value = "")]
        notes: String,
    },
    /// Build or update a static registry folder (index.json, its signature, packages/) that any
    /// web server can host. Remove a version by deleting its file from packages/ and running again.
    RegistryBuild {
        /// The registry folder (created if missing)
        #[arg(long)]
        dir: PathBuf,
        /// Registry private key from `bragnan app keygen`
        #[arg(long)]
        key: PathBuf,
        /// Name shown to administrators browsing the registry
        #[arg(long)]
        name: String,
        /// Signed packages to add
        packages: Vec<PathBuf>,
    },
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
        sqlx::query_as(
            "SELECT u.tenant_id, u.id, 'apps' = ANY (r.capabilities) FROM users u JOIN roles r ON r.id = u.role_id
              WHERE lower(u.email) = lower($1)",
        )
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

/// The app sandbox, with the Python runtime from this file when one is given (ADR-0049).
fn runtime(python: Option<&Path>) -> anyhow::Result<Runtime> {
    let rt = Runtime::new()?;
    if let Some(p) = python {
        let wasm = std::fs::read(p).with_context(|| format!("cannot read {}", p.display()))?;
        rt.set_python(&wasm)?;
    }
    Ok(rt)
}

/// Runs the app's code once in the sandbox. A skill, or an app that is only a page, has none.
async fn check_code(pkg: &package::Package, python: Option<&Path>) -> anyhow::Result<()> {
    if pkg.manifest.has_code() {
        runtime(python)?.verify(pkg).await?;
    }
    Ok(())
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
        AppAction::Validate {
            path,
            publish,
            python_runtime,
        } => {
            let pkg = load(&path)?;
            check_code(&pkg, python_runtime.as_deref()).await?;
            if publish {
                pkg.manifest.check_publishable()?;
            }
            describe(&pkg);
            println!("OK");
        }
        AppAction::Package {
            dir,
            out,
            key,
            python_runtime,
        } => {
            let key = key
                .map(|k| std::fs::read_to_string(&k).with_context(|| format!("cannot read {}", k.display())))
                .transpose()?;
            let (bytes, pkg) = package::build(&dir, key.as_deref())?;
            check_code(&pkg, python_runtime.as_deref()).await?;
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
            let p = catalog::add_package(
                &db,
                scope,
                &Runtime::new()?.with_apps_dir(cfg.apps.data_dir.clone()),
                &trust,
                &bytes,
                catalog::Source::Upload,
            )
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
        AppAction::Submit {
            package: path,
            registry,
            token_file,
            notes,
        } => submit(&path, &registry, &token_file, &notes).await?,
        AppAction::RegistryBuild {
            dir,
            key,
            name,
            packages,
        } => registry_build(&dir, &key, &name, &packages)?,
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

async fn submit(path: &Path, registry: &str, token_file: &Path, notes: &str) -> anyhow::Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let pkg = package::read(&bytes)?;
    if pkg.signer.is_none() {
        bail!("the package is not signed; build it with `bragnan app package --key`");
    }
    pkg.manifest.check_publishable()?;
    let token = std::fs::read_to_string(token_file)
        .with_context(|| format!("cannot read {}", token_file.display()))?;
    let token = token.trim();
    let base = registry.trim_end_matches('/');
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|p| base.starts_with(p));
    if !base.starts_with("https://") && !local {
        bail!("the registry must be an https:// address");
    }
    let mut url = url::Url::parse(&format!("{base}/api/v1/registry/submissions"))?;
    url.query_pairs_mut().append_pair("notes", notes);
    let res = reqwest::Client::new()
        .post(url)
        .bearer_auth(token)
        .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .context("the registry could not be reached")?;
    let status = res.status();
    let body: serde_json::Value = res.json().await.unwrap_or_default();
    if !status.is_success() {
        let msg = body["detail"]
            .as_str()
            .or(body["title"].as_str())
            .unwrap_or("refused");
        bail!("the registry refused the submission ({status}): {msg}");
    }
    println!(
        "{} {}: {}",
        pkg.manifest.id,
        pkg.manifest.version,
        body["status"].as_str().unwrap_or("submitted")
    );
    for c in body["checks"].as_array().into_iter().flatten() {
        println!(
            "  [{}] {}: {}",
            c["status"].as_str().unwrap_or_default(),
            c["code"].as_str().unwrap_or_default(),
            c["detail"].as_str().unwrap_or_default()
        );
    }
    if let Some(reason) = body["reason"].as_str() {
        println!("{reason}");
    }
    Ok(())
}

fn registry_build(dir: &Path, key: &Path, name: &str, add: &[PathBuf]) -> anyhow::Result<()> {
    use bragnan_apps::registry;
    let key = std::fs::read_to_string(key).with_context(|| format!("cannot read {}", key.display()))?;
    let packages_dir = dir.join("packages");
    std::fs::create_dir_all(&packages_dir)?;
    let runtime = Runtime::new()?;
    let check = |bytes: &[u8]| -> anyhow::Result<package::Package> {
        let pkg = package::read(bytes)?;
        if pkg.signer.is_none() {
            bail!("{} {} is not signed", pkg.manifest.id, pkg.manifest.version);
        }
        pkg.manifest.check_publishable()?;
        if pkg.manifest.has_code() {
            runtime.load(&pkg)?;
        }
        Ok(pkg)
    };
    for path in add {
        let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
        let pkg = check(&bytes).with_context(|| format!("{} cannot be published", path.display()))?;
        let target = dir.join(registry::package_path(&pkg.checksum));
        std::fs::write(&target, &bytes).with_context(|| format!("cannot write {}", target.display()))?;
        println!("Added {} {}", pkg.manifest.id, pkg.manifest.version);
    }
    // The previous index keeps publication dates and gives the next serial. It is our own file,
    // but it is still verified so a tampered folder is noticed.
    let public = registry::public_key(&key)?;
    let previous = match (
        std::fs::read(dir.join(registry::INDEX_FILE)),
        std::fs::read(dir.join(registry::SIGNATURE_FILE)),
    ) {
        (Ok(body), Ok(sig)) => Some(
            registry::verify(&body, &sig, &public, None)
                .map_err(|e| anyhow::anyhow!("the existing index does not verify with this key: {e}"))?,
        ),
        _ => None,
    };
    let now = time::OffsetDateTime::now_utc()
        .replace_nanosecond(0)?
        .format(&time::format_description::well_known::Rfc3339)?;
    let mut entries = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(&packages_dir)?.filter_map(Result::ok).collect();
    files.sort_by_key(|e| e.file_name());
    for f in files {
        let fname = f.file_name().to_string_lossy().to_string();
        if !fname.ends_with(".bragnan") {
            continue;
        }
        let bytes = std::fs::read(f.path())?;
        let pkg = check(&bytes).with_context(|| format!("packages/{fname} cannot be published"))?;
        if fname != format!("{}.bragnan", pkg.checksum) {
            bail!(
                "packages/{fname} must be named after its checksum ({}.bragnan)",
                pkg.checksum
            );
        }
        let published_at = previous
            .as_ref()
            .and_then(|i| registry::find(i, &pkg.checksum))
            .map(|(_, v)| v.published_at.clone())
            .unwrap_or_else(|| now.clone());
        let signer = pkg.signer.clone().unwrap_or_default();
        entries.push((pkg, bytes.len() as u64, signer, published_at));
    }
    let mut ids = std::collections::BTreeMap::new();
    for (pkg, _, signer, _) in &entries {
        if let Some(other) = ids.insert(pkg.manifest.id.clone(), signer.clone())
            && other != *signer
        {
            bail!("{} is signed by two different publisher keys", pkg.manifest.id);
        }
    }
    let serial = previous.as_ref().map_or(1, |i| i.serial + 1);
    let published = entries
        .iter()
        .map(|(pkg, size, signer, at)| registry::Published {
            manifest: &pkg.manifest,
            entry: registry::version_entry(&pkg.manifest, &pkg.checksum, signer, *size, at),
        })
        .collect();
    let index = registry::build_index(name, serial, &now, published);
    let (body, sig) = registry::sign(&index, &key)?;
    std::fs::write(dir.join(registry::INDEX_FILE), body)?;
    std::fs::write(dir.join(registry::SIGNATURE_FILE), sig)?;
    println!(
        "Index {serial}: {} app(s), {} version(s).\nInstances read it with BRAGNAN_APP_REGISTRIES=<URL of this folder>/|{public}",
        index.apps.len(),
        entries.len()
    );
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A skill has no code to run: it is packaged and read back as any other package.
    #[tokio::test]
    async fn a_skill_is_packaged() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web/e2e/skill");
        let out = std::env::temp_dir().join(format!("bragnan-skill-{}.bragnan", uuid::Uuid::now_v7()));
        let no_database = async || bail!("not needed");
        let package = AppAction::Package {
            dir,
            out: out.clone(),
            key: None,
            python_runtime: None,
        };
        run(package, no_database).await.unwrap();
        let pkg = load(&out).unwrap();
        std::fs::remove_file(&out).unwrap();
        assert!(pkg.manifest.compatible_skill().is_ok());
    }
}
