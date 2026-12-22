//! What this computer keeps of a pairing: which instance, its key, and this device's own tokens, in one
//! file only the person can read.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Where the instance is.
    pub url: String,
    pub instance_id: String,
    /// The key it proved when pairing.
    pub fingerprint: String,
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
}

impl Store {
    /// `$BRAGNAN_TERMINAL_HOME`, else the usual folder for a program's settings.
    pub fn of_this_person() -> Result<Self> {
        let folder = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let folder = folder("BRAGNAN_TERMINAL_HOME")
            .or_else(|| folder("XDG_CONFIG_HOME").map(|d| d.join("bragnan")))
            .or_else(|| folder("APPDATA").map(|d| d.join("Bragnan")))
            .or_else(|| folder("HOME").map(|d| d.join(".config/bragnan")))
            .context("no home folder: set BRAGNAN_TERMINAL_HOME")?;
        Ok(Self { folder })
    }

    fn file(&self) -> PathBuf {
        self.folder.join("session.json")
    }

    /// What was written in earlier conversations, for the arrow keys.
    pub fn history(&self) -> PathBuf {
        self.folder.join("history")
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
                bail!("this computer is not paired with a Bragnan yet: run `bragnan pair`")
            }
            Err(e) => Err(e).with_context(|| self.file().display().to_string()),
        }
    }

    /// Written beside, then put in place: another terminal never reads half of it.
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
