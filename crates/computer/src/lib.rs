//! Bragnan on the person's own computer (ADR-0144). An order is followed when the instance signed it, for
//! this computer, now, for the first time, and when the rights chosen **on this computer** cover it.
//!
//! The instance only needs to write orders and read answers. What acts on a computer is behind the feature
//! `here`, for the desktop app and `bragnan computer`: the server never has it.
//!
//! A coding agent that the person has (Claude Code, Codex…) can be given a piece of work there (ADR-0213): [`code`] speaks
//! with it.
//!
//! The person's own browser is a computer too (ADR-0169): its extension follows the orders of [`pages`], and no other.

pub mod agents;
pub mod answer;
pub mod order;
pub mod pages;
pub mod rights;
pub mod said;

#[cfg(feature = "here")]
pub mod choose;
#[cfg(feature = "here")]
pub mod code;
#[cfg(feature = "here")]
pub mod files;
#[cfg(feature = "here")]
pub mod follow;
#[cfg(feature = "here")]
pub mod journal;
#[cfg(feature = "here")]
pub mod link;
#[cfg(feature = "here")]
pub mod numbers;
#[cfg(feature = "here")]
pub mod reach;
#[cfg(feature = "here")]
pub mod run;

#[cfg(feature = "here")]
use std::{fs, io::Write as _, path::Path};

#[cfg(feature = "here")]
use anyhow::{Context as _, Result};

#[cfg(feature = "here")]
fn create(folder: &Path) -> Result<()> {
    let mut new = fs::DirBuilder::new();
    new.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    new.create(folder).with_context(|| folder.display().to_string())
}

#[cfg(feature = "here")]
/// Written beside, then put in place: another program never reads half of it.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        create(folder)?;
    }
    let beside = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(&beside)
        .with_context(|| beside.display().to_string())?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&beside, path).with_context(|| path.display().to_string())
}

#[cfg(all(test, feature = "here"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{fs, path::PathBuf};

    pub fn folder(what: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("bragnan-{what}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A program to start, put there by another process. Written from here, a test that starts something at the same
    /// moment could still hold it open for writing, and Linux refuses to start it ("Text file busy").
    #[cfg(unix)]
    pub fn program(path: &std::path::Path, script: &str) {
        let text = path.with_extension("txt");
        fs::write(&text, script).unwrap();
        let put = std::process::Command::new("install")
            .args(["-m", "755"])
            .args([&text, path])
            .status()
            .unwrap();
        assert!(put.success());
        fs::remove_file(text).unwrap();
    }
}
