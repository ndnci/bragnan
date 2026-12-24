//! What was done on this computer, kept on it. Each line holds the hash of the one before, and the end is kept
//! apart: a line changed, added or taken away shows. It does not stop someone who can write as the person on
//! this computer and rewrites it all: it is for the person to see what the instance asked.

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
/// The files put aside that are kept.
const OLDER: usize = 5;
/// The longest line: what an order says of itself is cut there, and it is said.
const LONGEST: usize = 64 * 1024;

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

/// Where the journal begins and ends, kept beside it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Ends {
    /// What the first line that is kept says of the one before it.
    first: String,
    /// The hash of the last line.
    last: String,
    /// Lines so old that they were let go.
    gone: u64,
}

#[derive(Debug, Clone)]
pub struct Journal {
    folder: PathBuf,
}

fn hash(line: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, line.as_bytes()))
}

/// 0 is the one that is written, then the last put aside.
fn file(folder: &Path, age: usize) -> PathBuf {
    match age {
        0 => folder.join("journal.jsonl"),
        n => folder.join(format!("journal.{n}.jsonl")),
    }
}

fn ends_file(folder: &Path) -> PathBuf {
    folder.join("journal.ends")
}

fn text(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        read => read.context("the journal cannot be read"),
    }
}

/// None when there is no journal yet, or when the file does not say.
fn ends(folder: &Path) -> Option<Ends> {
    serde_json::from_str(&text(&ends_file(folder)).ok()?).ok()
}

fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let mut at = most;
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    format!("{}… (cut: {} bytes)", &text[..at], text.len())
}

impl Journal {
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
        }
    }

    /// The hash of the last line and what it says of the one before it; nothing at the very beginning.
    fn last(&self) -> Result<(String, String)> {
        for age in 0..=OLDER {
            if let Some(line) = text(&file(&self.folder, age))?.lines().last() {
                let before = serde_json::from_str::<Line>(line).map(|l| l.before);
                return Ok((hash(line), before.unwrap_or_default()));
            }
        }
        Ok(Default::default())
    }

    /// Puts the file aside, and lets go of the oldest one: how much went is kept.
    fn put_aside(&self, ends: &mut Ends) -> Result<()> {
        let oldest = text(&file(&self.folder, OLDER))?;
        if let Some(last) = oldest.lines().last() {
            ends.first = hash(last);
            ends.gone += oldest.lines().count() as u64;
        }
        for age in (0..OLDER).rev() {
            match fs::rename(file(&self.folder, age), file(&self.folder, age + 1)) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Two programs of this computer may write in it: one at a time, each after what the other wrote.
    pub fn add(&self, number: u64, what: &str, outcome: &str) -> Result<()> {
        crate::create(&self.folder)?;
        let held =
            fs::File::create(self.folder.join("journal.lock")).context("the journal cannot be written")?;
        held.lock()?;
        let path = file(&self.folder, 0);
        let (before, one_before) = self.last()?;
        let mut ends = ends(&self.folder).unwrap_or_default();
        // Changed since: the new line follows what was there, and what was changed stays to be seen. The power
        // may only have gone between the last line and what is kept of it.
        let broken = !ends.last.is_empty() && ends.last != before && ends.last != one_before;
        if fs::metadata(&path).is_ok_and(|m| m.len() > LARGEST) {
            self.put_aside(&mut ends)?;
        }
        let line = serde_json::to_string(&Line {
            at: OffsetDateTime::now_utc(),
            number,
            what: cut(what, LONGEST),
            outcome: cut(outcome, LONGEST),
            before: if broken { ends.last.clone() } else { before },
        })?;
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut to = options.open(path).context("the journal cannot be written")?;
        to.write_all(format!("{line}\n").as_bytes())?;
        to.sync_data()?;
        ends.last = hash(&line);
        crate::write_whole(&ends_file(&self.folder), serde_json::to_string(&ends)?.as_bytes())
    }
}

/// Forgets what is in `folder` but the journal: an instance that closes the session of this computer does not
/// take away the trace of what it asked.
pub fn keep_only(folder: &Path) -> Result<()> {
    let mut kept: Vec<PathBuf> = (0..=OLDER).map(|age| file(folder, age)).collect();
    kept.push(ends_file(folder));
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
    /// The first line that does not follow the one before it, counted from 0; the number of lines when it is
    /// the end that is not there any more.
    pub broken: Option<usize>,
    /// Older lines that were let go, because there were too many.
    pub gone: u64,
}

pub fn read(folder: &Path) -> Result<Read> {
    let mut whole = String::new();
    for age in (0..=OLDER).rev() {
        whole += &text(&file(folder, age))?;
    }
    let ends = ends(folder);
    let (mut lines, mut broken) = (Vec::new(), None);
    let mut last = ends.as_ref().map_or_else(String::new, |e| e.first.clone());
    let mut one_before = String::new();
    let count = whole.lines().count();
    for (i, written) in whole.lines().enumerate() {
        match serde_json::from_str::<Line>(written) {
            Ok(line) => {
                if last != line.before {
                    broken.get_or_insert(i);
                }
                lines.push(line);
            }
            Err(_) => {
                broken.get_or_insert(i);
            }
        }
        one_before = std::mem::replace(&mut last, hash(written));
    }
    let end = ends.as_ref().map_or("", |e| &e.last);
    // The power may go between the last line and what is kept of it.
    if end != last && (end != one_before || count == 0) {
        broken.get_or_insert(count);
    }
    Ok(Read {
        lines,
        broken,
        gone: ends.map_or(0, |e| e.gone),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_line_changed_or_taken_away_shows() {
        let folder = crate::tests::folder("journal");
        assert_eq!(read(&folder).unwrap().broken, None, "nothing yet");
        let journal = Journal::new(&folder);
        journal.add(1, "read /home/ada/a", "done").unwrap();
        journal.add(2, "delete /home/ada/b", "refused").unwrap();
        // Another program of this computer goes on from there.
        Journal::new(&folder).add(3, "rights", "done").unwrap();
        let good = read(&folder).unwrap();
        assert_eq!((good.lines.len(), good.broken), (3, None));

        let now = file(&folder, 0);
        let whole = fs::read_to_string(&now).unwrap();
        fs::write(&now, whole.replace("refused", "done")).unwrap();
        assert_eq!(read(&folder).unwrap().broken, Some(2));
        let without = |gone: &[usize]| {
            let kept: Vec<&str> = whole
                .lines()
                .enumerate()
                .filter(|(i, _)| !gone.contains(i))
                .map(|(_, l)| l)
                .collect();
            fs::write(&now, kept.join("\n") + "\n").unwrap();
            read(&folder).unwrap().broken
        };
        assert_eq!(without(&[1]), Some(1));
        assert_eq!(without(&[0]), Some(0), "the beginning");
        assert_eq!(without(&[1, 2]), Some(1), "the end");
        fs::remove_file(&now).unwrap();
        assert_eq!(read(&folder).unwrap().broken, Some(0), "all of it");
        // What is written after does not hide it.
        journal.add(4, "rights", "done").unwrap();
        assert_eq!(read(&folder).unwrap().broken, Some(0));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_journal_stays_when_the_rest_is_forgotten() {
        let folder = crate::tests::folder("journal-kept");
        Journal::new(&folder).add(1, "rights", "done").unwrap();
        fs::write(folder.join("rights.json"), "{}").unwrap();
        fs::create_dir(folder.join("window")).unwrap();
        keep_only(&folder).unwrap();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        let all = read(&folder).unwrap();
        assert_eq!((all.lines.len(), all.broken), (1, None));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_long_journal_goes_on_in_another_file() {
        let folder = crate::tests::folder("journal-long");
        let journal = Journal::new(&folder);
        // A line is never what fills a file.
        journal.add(1, &"x".repeat(LARGEST as usize), "done").unwrap();
        assert!(read(&folder).unwrap().lines[0].what.len() < 2 * LONGEST);
        let fill = || {
            // A line that is only long, tied to the one before: what counts here is the size of the file.
            let (last, _) = journal.last().unwrap();
            let line = Line {
                at: OffsetDateTime::now_utc(),
                number: 1,
                what: "x".repeat(LARGEST as usize),
                outcome: "done".into(),
                before: last,
            };
            let line = serde_json::to_string(&line).unwrap();
            let mut to = OpenOptions::new()
                .append(true)
                .create(true)
                .open(file(&folder, 0))
                .unwrap();
            to.write_all(format!("{line}\n").as_bytes()).unwrap();
            let kept = Ends {
                last: hash(&line),
                ..ends(&folder).unwrap()
            };
            fs::write(ends_file(&folder), serde_json::to_string(&kept).unwrap()).unwrap();
        };
        fill();
        journal.add(2, "rights", "done").unwrap();
        assert!(file(&folder, 1).exists());
        let all = read(&folder).unwrap();
        assert_eq!((all.lines.len(), all.broken, all.gone), (3, None, 0));
        // So long that the oldest goes: it is said.
        for n in 0..OLDER as u64 {
            fill();
            journal.add(3 + n, "rights", "done").unwrap();
        }
        let all = read(&folder).unwrap();
        assert_eq!((all.broken, all.gone), (None, 2));
        fs::remove_dir_all(&folder).unwrap();
    }
}
