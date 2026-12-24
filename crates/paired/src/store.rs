//! What this computer keeps of a pairing: which instance, its key, and this device's own tokens, in one
//! file only the person can read.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

use crate::Program;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Where the instance is.
    pub url: String,
    pub instance_id: String,
    /// The key it proved when pairing.
    pub fingerprint: String,
    /// What the instance calls this device; unknown to those paired before it said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub token: String,
    /// RFC 3339.
    pub expires_at: String,
    /// Works once.
    pub refresh_token: String,
}

/// The folder of the program's files.
#[derive(Debug, Clone)]
pub struct Store {
    folder: PathBuf,
    program: &'static Program,
}

impl Store {
    pub fn new(folder: PathBuf, program: &'static Program) -> Self {
        Self { folder, program }
    }

    pub fn program(&self) -> &'static Program {
        self.program
    }

    fn file(&self) -> PathBuf {
        self.folder.join("session.json")
    }

    /// Another file of the program, beside the session.
    pub fn beside(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    pub fn load(&self) -> Result<Session> {
        match fs::read_to_string(self.file()) {
            Ok(text) => serde_json::from_str(&text).with_context(|| {
                format!(
                    "{} cannot be read: pair this computer again",
                    self.file().display()
                )
            }),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                bail!(
                    "this computer is not paired with a Bragnan yet: {}",
                    self.program.pair_first
                )
            }
            Err(e) => Err(e).with_context(|| self.file().display().to_string()),
        }
    }

    /// Written beside, then put in place: another program never reads half of it.
    pub fn save(&self, session: &Session) -> Result<()> {
        self.create()?;
        let beside = self.folder.join(format!("session.{}.tmp", std::process::id()));
        let mut file = private().open(&beside).context("the session could not be kept")?;
        file.write_all(serde_json::to_string_pretty(session)?.as_bytes())?;
        file.sync_all()?;
        fs::rename(&beside, self.file()).context("the session could not be kept")
    }

    pub fn forget(&self) -> Result<()> {
        match fs::remove_file(self.file()) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// Held while the tokens are renewed: a refresh token used twice signs the device out.
    pub fn lock(&self) -> Result<File> {
        self.create()?;
        let file = private().open(self.folder.join("lock"))?;
        file.lock()?;
        Ok(file)
    }

    fn create(&self) -> Result<()> {
        let mut folder = fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder
            .create(&self.folder)
            .with_context(|| self.folder.display().to_string())
    }
}

/// A file nobody else on this computer can read.
pub fn private() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}
