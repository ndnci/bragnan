//! What was done on this computer, kept on it. Each line holds the hash of the one before: a line changed,
//! added or taken away shows. It does not stop someone who rewrites the whole file: it is for the person to
//! see what the instance asked, not a proof against this computer's own administrator.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use aws_lc_rs::digest;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Beyond, the file is put aside and another begins, tied to it.
const LARGEST: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Of the order; 0 for what the person did here.
    pub number: u64,
    pub what: String,
    pub outcome: String,
    /// The hash of the line before.
    pub before: String,
}

#[derive(Debug, Clone)]
pub struct Journal {
    folder: PathBuf,
}

fn hash(line: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, line.as_bytes()))
}

fn file(folder: &Path) -> PathBuf {
    folder.join("journal.jsonl")
}

fn older(folder: &Path) -> PathBuf {
    folder.join("journal.1.jsonl")
}

fn text(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        read => read.context("the journal cannot be read"),
    }
}

impl Journal {
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
        }
    }

    /// The hash of the last line, or nothing at the very beginning.
    fn last(&self) -> Result<String> {
        for path in [file(&self.folder), older(&self.folder)] {
            if let Some(line) = text(&path)?.lines().last() {
                return Ok(hash(line));
            }
        }
        Ok(String::new())
    }

    /// Two programs of this computer may write in it: one at a time, each after what the other wrote.
    pub fn add(&self, number: u64, what: &str, outcome: &str) -> Result<()> {
        crate::create(&self.folder)?;
        let held = fs::File::create(self.folder.join("journal.lock")).context("the journal cannot be written")?;
        held.lock()?;
        let path = file(&self.folder);
        if fs::metadata(&path).is_ok_and(|m| m.len() > LARGEST) {
            fs::rename(&path, older(&self.folder))?;
        }
        let line = serde_json::to_string(&Line {
            at: OffsetDateTime::now_utc(),
            number,
            what: what.to_owned(),
            outcome: outcome.to_owned(),
            before: self.last()?,
        })?;
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut to = options.open(path).context("the journal cannot be written")?;
        to.write_all(format!("{line}\n").as_bytes())?;
        to.sync_data()?;
        Ok(())
    }
}

/// Forgets what is in `folder` but the journal: an instance that closes the session of this computer does not
/// take away the trace of what it asked.
pub fn keep_only(folder: &Path) -> Result<()> {
    let kept = [file(folder), older(folder)];
    for entry in fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        if kept.contains(&path) {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// What the journal says, the oldest first.
#[derive(Debug, PartialEq, Eq)]
pub struct Read {
    pub lines: Vec<Line>,
    /// The first line that does not follow the one before it, counted from 0.
    pub broken: Option<usize>,
}

pub fn read(folder: &Path) -> Result<Read> {
    let whole = text(&older(folder))? + &text(&file(folder))?;
    let (mut lines, mut broken, mut last) = (Vec::new(), None, None);
    for (i, written) in whole.lines().enumerate() {
        match serde_json::from_str::<Line>(written) {
            Ok(line) => {
                // The file before the older one is gone: its first line is taken as it is.
                if last.as_ref().is_some_and(|l| *l != line.before) {
                    broken.get_or_insert(i);
                }
                lines.push(line);
            }
            Err(_) => {
                broken.get_or_insert(i);
            }
        }
        last = Some(hash(written));
    }
    Ok(Read { lines, broken })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_line_changed_or_taken_away_shows() {
        let folder = crate::tests::folder("journal");
        let journal = Journal::new(&folder);
        journal.add(1, "read /home/ada/a", "done").unwrap();
        journal.add(2, "delete /home/ada/b", "refused").unwrap();
        // Another program of this computer goes on from there.
        Journal::new(&folder).add(3, "rights", "done").unwrap();
        let good = read(&folder).unwrap();
        assert_eq!((good.lines.len(), good.broken), (3, None));

        let whole = fs::read_to_string(file(&folder)).unwrap();
        fs::write(file(&folder), whole.replace("refused", "done")).unwrap();
        assert_eq!(read(&folder).unwrap().broken, Some(2));
        let without: Vec<&str> = whole
            .lines()
            .enumerate()
            .filter(|(i, _)| *i != 1)
            .map(|(_, l)| l)
            .collect();
        fs::write(file(&folder), without.join("\n") + "\n").unwrap();
        assert_eq!(read(&folder).unwrap().broken, Some(1));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_journal_stays_when_the_rest_is_forgotten() {
        let folder = crate::tests::folder("journal-kept");
        Journal::new(&folder).add(1, "rights", "done").unwrap();
        fs::write(folder.join("rights.json"), "{}").unwrap();
        fs::create_dir(folder.join("window")).unwrap();
        keep_only(&folder).unwrap();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert_eq!(read(&folder).unwrap().lines.len(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_long_journal_goes_on_in_another_file() {
        let folder = crate::tests::folder("journal-long");
        let journal = Journal::new(&folder);
        journal.add(1, &"x".repeat(LARGEST as usize), "done").unwrap();
        journal.add(2, "rights", "done").unwrap();
        assert!(older(&folder).exists());
        let all = read(&folder).unwrap();
        assert_eq!((all.lines.len(), all.broken), (2, None));
        fs::remove_dir_all(&folder).unwrap();
    }
}
