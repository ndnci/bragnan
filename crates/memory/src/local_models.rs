//! Models that understand the meaning of texts on this machine (ADR-0062): the catalog, the
//! files on disk and their installation.
//!
//! A model is one directory of `<storage>/models/embeddings`, which the API, the worker and the
//! `bragnan` command share. It is either in the repository's catalog, downloaded when an
//! administrator asks (each file comes from a fixed revision through the egress guard and is kept
//! only when its size and SHA-256 match), or a directory an operator installed by hand. The files
//! are prepared in a hidden directory and moved into place at the end: nobody sees half a model.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bragnan_net::{Policy, download};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

/// The model used while an administrator has not chosen one; the catalog recommends it.
pub const DEFAULT_MODEL: &str = "multilingual-e5-small";

/// The files of a model, from its ONNX export.
pub const FILES: [&str; 5] = [
    "model.onnx",
    "tokenizer.json",
    "config.json",
    "special_tokens_map.json",
    "tokenizer_config.json",
];

/// How long a whole file may take (a large one over a slow line), and silence in the middle of it.
const FILE_TIMEOUT: Duration = Duration::from_secs(3600);
const SILENCE: Duration = Duration::from_secs(60);
/// How long an installation waits for another one of the same model to let go.
const LOCK_WAIT: Duration = Duration::from_secs(60);
/// Space that stays free on the disk after an installation (the database may share it).
const SPARE_DISK: u64 = 512 * 1024 * 1024;

// ── Catalog ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogFile {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogModel {
    /// Also the name of its directory.
    pub id: String,
    pub name: String,
    /// `recommended`, `small` or `precise`.
    pub tier: String,
    /// Stored with every vector: it changes with the files.
    pub version: String,
    /// Language codes, or `multi`.
    pub languages: Vec<String>,
    pub dimensions: u32,
    pub license: String,
    /// The page of the model, for people.
    pub source: String,
    /// Memory each program that uses it needs for it, measured.
    pub memory_mb: u64,
    pub cores: u32,
    pub files: Vec<CatalogFile>,
}

impl CatalogModel {
    /// Download size in bytes.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Catalog {
    pub models: Vec<CatalogModel>,
}

impl Catalog {
    /// The repository's catalog.
    pub fn builtin() -> Arc<Self> {
        static CATALOG: OnceLock<Arc<Catalog>> = OnceLock::new();
        CATALOG
            .get_or_init(|| {
                Arc::new(
                    serde_json::from_str(include_str!("../embedding-models.json"))
                        .unwrap_or(Catalog { models: Vec::new() }),
                )
            })
            .clone()
    }

    /// Another catalog, for a test instance (see `Config::test_embedding_catalog`).
    pub fn from_file(path: &Path) -> Result<Arc<Self>, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&text)
            .map(Arc::new)
            .map_err(|e| e.to_string())
    }

    pub fn get(&self, id: &str) -> Option<&CatalogModel> {
        self.models.iter().find(|m| m.id == id)
    }
}

/// Model directory names: letters, digits, `-`, `_` and `.`, no path tricks.
pub fn valid_model_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

// ── Engine and machine ──────────────────────────────────────────────────────

/// Whether this program can run local models: it was built for it and ONNX Runtime loads.
/// `Err` holds `build` or `library`.
pub fn engine() -> Result<(), &'static str> {
    #[cfg(feature = "local-embeddings")]
    {
        static ENGINE: OnceLock<bool> = OnceLock::new();
        let ready = *ENGINE.get_or_init(|| {
            use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
            // The path fastembed loads it from.
            let path = std::env::var("ORT_DYLIB_PATH")
                .ok()
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| format!("{DLL_PREFIX}onnxruntime{DLL_SUFFIX}"));
            match ort::init_from(path) {
                Ok(_) => true,
                Err(e) => {
                    tracing::warn!(error = %e, "ONNX Runtime does not load: no local embedding models");
                    false
                }
            }
        });
        if ready { Ok(()) } else { Err("library") }
    }
    #[cfg(not(feature = "local-embeddings"))]
    Err("build")
}

/// What a machine (or the container's share of it) offers a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    pub cores: u32,
    pub memory_mb: u64,
    /// Free space for models, when it can be read.
    pub disk_free_mb: Option<u64>,
}

impl Machine {
    /// The machine this program runs on; `dir` is where the models go.
    pub fn read(dir: &Path) -> Self {
        let cores = std::thread::available_parallelism().map_or(1, |n| u32::try_from(n.get()).unwrap_or(1));
        let memory = sysinfo::System::new().map_or(0, |mut sys| {
            sys.refresh_memory();
            match sys.cgroup_limits() {
                Some(l) if l.total_memory > 0 => l.total_memory.min(sys.total_memory()),
                _ => sys.total_memory(),
            }
        });
        Self {
            cores,
            memory_mb: memory / (1024 * 1024),
            disk_free_mb: disk_free(dir).map(|b| b / (1024 * 1024)),
        }
    }

    /// How well this machine runs `m`: `suited`, `limited` or `not_recommended`, and why
    /// (`memory_low`, `memory_tight`, `cpu_few`, `disk_low`), as for the voice models.
    pub fn assess(&self, m: &CatalogModel, installed: bool) -> (&'static str, Vec<&'static str>) {
        let mut reasons = Vec::new();
        let mut rating = "suited";
        if self.memory_mb < m.memory_mb + 256 {
            reasons.push("memory_low");
            rating = "not_recommended";
        } else if self.memory_mb < m.memory_mb * 2 {
            reasons.push("memory_tight");
            rating = "limited";
        }
        if self.cores < m.cores {
            reasons.push("cpu_few");
            if rating == "suited" {
                rating = "limited";
            }
        }
        if !installed
            && self
                .disk_free_mb
                .is_some_and(|d| d * 1024 * 1024 < m.size() + SPARE_DISK)
        {
            reasons.push("disk_low");
            rating = "not_recommended";
        }
        (rating, reasons)
    }
}

/// Free space on the file system that holds `dir` (or will).
pub fn disk_free(dir: &Path) -> Option<u64> {
    let dir = dir.ancestors().find_map(|d| std::fs::canonicalize(d).ok())?;
    sysinfo::Disks::new_with_refreshed_list()
        .ok()?
        .iter()
        .filter(|d| dir.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

// ── Files ───────────────────────────────────────────────────────────────────

/// Why a model could not be installed. [`InstallError::code`] is what the app translates.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallError {
    #[error("this model is not in the catalog")]
    Unknown,
    #[error("another installation of this model is running")]
    Busy,
    #[error("the source refused the file {file}: {why}")]
    Source { file: String, why: download::OpenError },
    #[error("the download of {0} stopped halfway")]
    Interrupted(String),
    #[error("the file {0} is not the one the catalog expects")]
    Checksum(String),
    #[error("not enough free disk space")]
    DiskFull,
    #[error("the model could not be written on the disk: {0}")]
    Disk(String),
}

impl InstallError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Busy => "busy",
            Self::Source {
                why: download::OpenError::NoAnswer,
                ..
            } => "no_answer",
            Self::Source {
                why: download::OpenError::Size,
                ..
            }
            | Self::Checksum(_) => "checksum",
            Self::Source { .. } => "source",
            Self::Interrupted(_) => "interrupted",
            Self::DiskFull => "disk_full",
            Self::Disk(_) => "disk",
        }
    }

    /// Trying again later may work: the line or the source was at fault, not the files.
    pub fn retryable(&self) -> bool {
        match self {
            Self::Source { why, .. } => match why {
                download::OpenError::NoAnswer => true,
                download::OpenError::Status(s) => *s >= 500 || *s == 429,
                _ => false,
            },
            Self::Interrupted(_) | Self::Busy => true,
            _ => false,
        }
    }
}

impl From<std::io::Error> for InstallError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::StorageFull || e.kind() == std::io::ErrorKind::QuotaExceeded {
            Self::DiskFull
        } else {
            Self::Disk(e.to_string())
        }
    }
}

/// A model on the disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub version: String,
}

/// The directory of the local models and the catalog they come from.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
    catalog: Arc<Catalog>,
}

impl Store {
    pub fn new(dir: PathBuf, catalog: Arc<Catalog>) -> Self {
        Self { dir, catalog }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// The version of an installed model, `None` when it is not there.
    pub fn version(&self, name: &str) -> Option<String> {
        if !valid_model_name(name) || !self.path(name).join(FILES[0]).is_file() {
            return None;
        }
        Some(
            std::fs::read_to_string(self.path(name).join("VERSION"))
                .map(|v| v.trim().to_string())
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "1".into()),
        )
    }

    /// Everything installed, in the order of the names.
    pub fn installed(&self) -> Vec<Installed> {
        let mut out: Vec<Installed> = std::fs::read_dir(&self.dir)
            .map(|r| {
                r.filter_map(Result::ok)
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter_map(|name| self.version(&name).map(|version| Installed { name, version }))
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    fn staging(&self, name: &str) -> PathBuf {
        self.dir.join(format!(".{name}.installing"))
    }

    /// Bytes received so far by an installation that is running or was interrupted.
    pub fn received(&self, name: &str) -> u64 {
        std::fs::read_dir(self.staging(name))
            .map(|r| {
                r.filter_map(Result::ok)
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| m.len())
                    .sum()
            })
            .unwrap_or(0)
    }

    /// Takes the lock of one model, held until the file is dropped (or the program dies).
    async fn lock(&self, name: &str) -> Result<std::fs::File, InstallError> {
        std::fs::create_dir_all(&self.dir)?;
        let file = std::fs::File::create(self.dir.join(format!(".{name}.lock")))?;
        let until = tokio::time::Instant::now() + LOCK_WAIT;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(std::fs::TryLockError::WouldBlock) if tokio::time::Instant::now() < until => {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                Err(std::fs::TryLockError::WouldBlock) => return Err(InstallError::Busy),
                Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
            }
        }
    }

    /// Downloads a catalog model and moves it into place. Doing it again is free when the same
    /// version is already there, and files a stopped installation had finished are not
    /// downloaded twice. Dropping the future stops the download.
    pub async fn install(&self, id: &str, policy: Policy) -> Result<(), InstallError> {
        let m = self.catalog.get(id).ok_or(InstallError::Unknown)?;
        let _lock = self.lock(id).await?;
        if self.version(id).as_deref() == Some(m.version.as_str()) {
            return Ok(());
        }
        let staging = self.staging(id);
        std::fs::create_dir_all(&staging)?;
        let missing = m.size().saturating_sub(self.received(id));
        if disk_free(&self.dir).is_some_and(|free| free < missing + SPARE_DISK) {
            return Err(InstallError::DiskFull);
        }
        for f in &m.files {
            let path = staging.join(&f.name);
            if path.is_file() {
                if file_sha256(path.clone()).await? == f.sha256 {
                    continue;
                }
                std::fs::remove_file(&path)?;
            }
            fetch(f, &path, policy).await?;
        }
        self.put_in_place(id, &m.version, &staging)
    }

    /// Copies a model an operator has in `from` (its ONNX export) and moves it into place.
    pub async fn install_from(&self, from: &Path, name: &str, version: &str) -> Result<(), InstallError> {
        let _lock = self.lock(name).await?;
        let staging = self.staging(name);
        remove_tree(&staging)?;
        std::fs::create_dir_all(&staging)?;
        for f in FILES {
            std::fs::copy(from.join(f), staging.join(f))?;
        }
        self.put_in_place(name, version, &staging)
    }

    fn put_in_place(&self, name: &str, version: &str, staging: &Path) -> Result<(), InstallError> {
        let mut sums = String::new();
        for f in FILES {
            sums.push_str(&format!("{}  {f}\n", sha256_of(&staging.join(f))?));
        }
        std::fs::write(staging.join("VERSION"), format!("{version}\n"))?;
        std::fs::write(staging.join("SHA256SUMS"), sums)?;
        let (target, old) = (self.path(name), self.dir.join(format!(".{name}.old")));
        remove_tree(&old)?;
        if target.exists() {
            std::fs::rename(&target, &old)?;
        }
        std::fs::rename(staging, &target)?;
        // The new one is in place: what is left of the old one is only space.
        let _ = remove_tree(&old);
        Ok(())
    }

    /// Deletes an installed model. Returns whether it was there.
    pub async fn remove(&self, name: &str) -> Result<bool, InstallError> {
        if self.version(name).is_none() {
            return Ok(false);
        }
        let _lock = self.lock(name).await?;
        let old = self.dir.join(format!(".{name}.old"));
        remove_tree(&old)?;
        match std::fs::rename(self.path(name), &old) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            r => r?,
        }
        remove_tree(&old)?;
        Ok(true)
    }

    /// Deletes what a stopped or failed installation left.
    pub async fn discard(&self, name: &str) -> Result<(), InstallError> {
        let _lock = self.lock(name).await?;
        Ok(remove_tree(&self.staging(name))?)
    }

    /// The same, unless an installation is running right now.
    pub fn discard_if_idle(&self, name: &str) -> Result<(), InstallError> {
        let file = std::fs::File::create(self.dir.join(format!(".{name}.lock")))?;
        match file.try_lock() {
            Ok(()) => Ok(remove_tree(&self.staging(name))?),
            Err(_) => Err(InstallError::Busy),
        }
    }

    /// Models with an unfinished installation on the disk.
    pub fn unfinished(&self) -> Vec<String> {
        std::fs::read_dir(&self.dir)
            .map(|r| {
                r.filter_map(Result::ok)
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter_map(|n| Some(n.strip_prefix('.')?.strip_suffix(".installing")?.to_owned()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn remove_tree(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

fn hex(h: Sha256) -> String {
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_of(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(hex(h));
        }
        h.update(&buf[..n]);
    }
}

async fn file_sha256(path: PathBuf) -> Result<String, InstallError> {
    tokio::task::spawn_blocking(move || sha256_of(&path))
        .await
        .map_err(|e| InstallError::Disk(e.to_string()))?
        .map_err(Into::into)
}

/// Downloads one file next to `path` and gives it its name once its size and checksum are right.
async fn fetch(f: &CatalogFile, path: &Path, policy: Policy) -> Result<(), InstallError> {
    let mut res = download::open(&f.url, f.size, policy, FILE_TIMEOUT)
        .await
        .map_err(|why| InstallError::Source {
            file: f.name.clone(),
            why,
        })?;
    let interrupted = || InstallError::Interrupted(f.name.clone());
    let part = path.with_file_name(format!("{}.part", f.name));
    let mut out = tokio::fs::File::create(&part).await?;
    let (mut hash, mut received) = (Sha256::new(), 0u64);
    while let Some(chunk) = tokio::time::timeout(SILENCE, res.chunk())
        .await
        .map_err(|_| interrupted())?
        .map_err(|_| interrupted())?
    {
        received += chunk.len() as u64;
        if received > f.size {
            return Err(InstallError::Checksum(f.name.clone()));
        }
        hash.update(&chunk);
        out.write_all(&chunk).await?;
    }
    out.flush().await?;
    out.sync_all().await?;
    if received < f.size {
        return Err(interrupted());
    }
    if hex(hash) != f.sha256 {
        return Err(InstallError::Checksum(f.name.clone()));
    }
    tokio::fs::rename(&part, path).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn every_catalog_file_is_pinned_to_a_revision_and_a_checksum() {
        let catalog = Catalog::builtin();
        assert!((2..=3).contains(&catalog.models.len()));
        for m in &catalog.models {
            assert!(valid_model_name(&m.id), "{}", m.id);
            assert!(!m.license.is_empty() && !m.languages.is_empty() && m.memory_mb > 0);
            let names: Vec<&str> = m.files.iter().map(|f| f.name.as_str()).collect();
            for f in FILES {
                assert!(names.contains(&f), "{} lacks {f}", m.id);
            }
            assert_eq!(names.len(), FILES.len());
            for f in &m.files {
                let revision = f
                    .url
                    .strip_prefix("https://huggingface.co/")
                    .and_then(|u| u.split("/resolve/").nth(1))
                    .and_then(|u| u.split('/').next())
                    .unwrap();
                let lower_hex = |s: &str| {
                    s.chars()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                };
                assert!(revision.len() == 40 && lower_hex(revision), "{}", f.url);
                assert!(revision.starts_with(&m.version), "{} {}", m.id, m.version);
                assert!(f.sha256.len() == 64 && lower_hex(&f.sha256), "{}", f.url);
                assert!(f.size > 0);
            }
        }
        // The default is in the catalog and is its one recommendation.
        let recommended: Vec<&str> = catalog
            .models
            .iter()
            .filter(|m| m.tier == "recommended")
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(recommended, [DEFAULT_MODEL]);
    }

    #[test]
    fn a_small_machine_is_told_so() {
        let catalog = Catalog::builtin();
        let m = catalog.get(DEFAULT_MODEL).unwrap();
        let machine = |memory_mb, cores, disk_free_mb| Machine {
            cores,
            memory_mb,
            disk_free_mb,
        };
        assert_eq!(
            machine(16_000, 8, Some(50_000)).assess(m, false),
            ("suited", vec![])
        );
        assert_eq!(
            machine(256, 8, None).assess(m, false),
            ("not_recommended", vec!["memory_low"])
        );
        assert_eq!(
            machine(16_000, 8, Some(100)).assess(m, false),
            ("not_recommended", vec!["disk_low"])
        );
        // Already there: the space it takes is no longer a question.
        assert_eq!(machine(16_000, 8, Some(100)).assess(m, true), ("suited", vec![]));
    }

    #[test]
    fn names_cannot_leave_the_directory() {
        assert!(valid_model_name("multilingual-e5-small"));
        for bad in ["../etc", ".hidden", "a/b", ""] {
            assert!(!valid_model_name(bad), "{bad}");
        }
    }
}
