//! What a folder of another assistant holds and is not the person's: its own program, the libraries it
//! installed, its logs, its older copies of the same data. None of it goes to Files, each is named once in
//! the preview, and over SSH the heavy ones stay on the server (ADR-0135).

use std::collections::BTreeSet;

use super::remote::Folder;
use super::scan::{Noted, Platform};

/// Folders that are the same whoever made them, at any depth.
const ANYWHERE: [(&str, &str); 6] = [
    ("node_modules", "installed"),
    (".venv", "installed"),
    ("venv", "installed"),
    ("__pycache__", "installed"),
    (".cache", "installed"),
    (".git", "git_history"),
];

/// Folders at the top of each assistant's own.
fn top(platform: Platform) -> &'static [(&'static str, &'static str)] {
    match platform {
        Platform::Hermes => &[
            ("hermes-agent", "installed"),
            ("node", "installed"),
            ("models", "installed"),
            ("runtimes", "installed"),
            ("installs", "installed"),
            ("tools", "installed"),
            ("bin", "installed"),
            ("sandboxes", "installed"),
            ("cache", "installed"),
            ("lazy-packages", "installed"),
            ("backups", "older_copies"),
            ("checkpoints", "older_copies"),
            ("state-snapshots", "older_copies"),
            ("logs", "logs"),
            ("browser-profile", "login_state"),
            ("browser-profiles", "login_state"),
        ],
        Platform::Openclaw => &[
            ("npm", "installed"),
            ("tools", "installed"),
            ("tmp", "logs"),
            ("logs", "logs"),
        ],
        Platform::ClaudeCode => &[
            ("local", "installed"),
            ("cache", "installed"),
            ("backups", "older_copies"),
            ("debug", "logs"),
            ("statsig", "logs"),
            ("telemetry", "logs"),
            ("shell-snapshots", "logs"),
        ],
        // The programs that live in the folder of the claws.
        Platform::Nanobot | Platform::Zeroclaw | Platform::Nullclaw | Platform::Picoclaw => {
            &[("logs", "logs"), ("bin", "installed")]
        }
        _ => &[],
    }
}

/// The folder at the first of `names` in a path, with its reason.
fn anywhere(path: &str) -> Option<(&str, &'static str)> {
    let mut end = 0;
    for part in path.split('/') {
        end += part.len();
        // The last part is the file.
        if end == path.len() {
            return None;
        }
        if let Some((_, why)) = ANYWHERE.iter().find(|(n, _)| *n == part) {
            return Some((&path[..end], why));
        }
        end += 1;
    }
    None
}

/// Whether a path of an archive is not even unpacked.
pub fn never_unpacked(path: &str) -> Option<(&str, &'static str)> {
    anywhere(path)
}

/// Whether a file of the assistant's folder is not the person's: the folder it is in, from `rel`, and why.
pub fn of(platform: Platform, rel: &str) -> Option<(&str, &'static str)> {
    let (first, _) = rel.split_once('/')?;
    top(platform)
        .iter()
        .find(|(n, _)| *n == first)
        .map(|(_, why)| (first, *why))
}

/// Each folder once.
#[derive(Default)]
pub struct Left(BTreeSet<(String, &'static str)>);

impl Left {
    pub fn add(&mut self, folder: &str, why: &'static str) {
        self.0.insert((folder.to_owned(), why));
    }

    pub fn into_notes(self) -> Vec<Noted> {
        self.0
            .into_iter()
            .map(|(folder, why)| Noted {
                path: format!("{folder}/"),
                reason: why.to_owned(),
            })
            .collect()
    }
}

/// What `tar` leaves on the server: the program and its older copies, which can weigh gigabytes. `name` is the
/// folder being archived, `known` the assistant it is of when its name does not say it (`/opt/data` in a container).
/// Nothing here comes from the person: the names are this file's own.
pub fn excludes(folder: Folder, name: &str, known: Option<Platform>) -> String {
    let platform = known.or(match folder {
        Folder::Openclaw => Some(Platform::Openclaw),
        Folder::Hermes => Some(Platform::Hermes),
        Folder::ClaudeCode => Some(Platform::ClaudeCode),
        Folder::Nanobot => Some(Platform::Nanobot),
        Folder::Zeroclaw => Some(Platform::Zeroclaw),
        Folder::Nullclaw => Some(Platform::Nullclaw),
        Folder::Picoclaw => Some(Platform::Picoclaw),
        Folder::Path if name.starts_with(".hermes") => Some(Platform::Hermes),
        Folder::Path if name.starts_with(".openclaw") => Some(Platform::Openclaw),
        Folder::Path if name.starts_with(".claude") => Some(Platform::ClaudeCode),
        // Named by nobody: the assistant asked for a path, or none.
        Folder::Path | Folder::Unknown => None,
    });
    let heavy = |why: &str| matches!(why, "installed" | "older_copies");
    let mut out = String::new();
    for (n, _) in ANYWHERE.iter().filter(|(_, why)| heavy(why)) {
        out.push_str(&format!("--exclude='{n}' "));
    }
    for (n, _) in platform
        .map(top)
        .unwrap_or_default()
        .iter()
        .filter(|(_, why)| heavy(why))
    {
        out.push_str(&format!("--exclude='{name}/{n}' "));
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_program_is_told_from_the_persons_files() {
        let hermes = |p| of(Platform::Hermes, p);
        assert_eq!(hermes("node/bin/node"), Some(("node", "installed")));
        assert_eq!(
            hermes("backups/2026-12-01.zip"),
            Some(("backups", "older_copies"))
        );
        // The same names further down are the person's.
        for theirs in [
            "workspace/tools/a.py",
            "tools",
            "state.db",
            "workspace/logs/x.txt",
        ] {
            assert_eq!(hermes(theirs), None, "{theirs}");
        }
        assert_eq!(
            never_unpacked("a/workspace/app/node_modules/x/index.js"),
            Some(("a/workspace/app/node_modules", "installed"))
        );
        assert_eq!(never_unpacked("a/.git/HEAD"), Some(("a/.git", "git_history")));
        assert_eq!(never_unpacked("a/venv"), None, "a file of that name");
    }

    #[test]
    fn a_folder_whose_name_says_nothing_is_the_one_of_the_assistant_it_is_of() {
        let left = |known| excludes(Folder::Path, "data", known);
        assert!(left(Some(Platform::Hermes)).contains("--exclude='data/lazy-packages' "));
        assert!(!left(None).contains("data/") && left(None).contains("--exclude='.cache' "));
    }

    #[test]
    fn a_folder_is_named_once() {
        let mut left = Left::default();
        left.add("node", "installed");
        left.add("node", "installed");
        let notes = left.into_notes();
        assert_eq!(notes.len(), 1);
        assert_eq!(
            (notes[0].path.as_str(), notes[0].reason.as_str()),
            ("node/", "installed")
        );
    }
}
