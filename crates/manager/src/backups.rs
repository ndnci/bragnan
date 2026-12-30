//! The backups of the install, as the installer names them: `backups/bragnan-<time>.tar`, or
//! `.tar.age` when they are encrypted, each with its `.sha256`.

use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime};
use utoipa::ToSchema;

/// Room a restore needs, in sizes of the backup: the backup made first, the unpacked one, the
/// database it holds, which is compressed in it, and the copy of the present files.
const ROOM: u64 = 5;

/// Why a backup of the list cannot be restored from the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = BackupBlock)]
pub enum Block {
    /// What decrypts it is not on this server, and must not be.
    Encrypted,
    /// Its checksum is missing: nothing says that the file is whole.
    NoChecksum,
    /// The disk has no room for the restore.
    NoRoom,
}

/// One backup of the instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = InstanceBackup)]
pub struct BackupFile {
    pub file: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub made_at: OffsetDateTime,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Block>,
    /// The version of Bragnan that made it; unknown when it is encrypted, or when it was made by a build that no
    /// release has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The largest manifest that is read: it is one short line.
const MAX_MANIFEST: u64 = 4096;

/// Which version made a plain backup, as the manifest in it says. The database and the files in it are passed over.
fn version_of(path: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct Manifest {
        bragnan_version: String,
    }
    let mut archive = tar::Archive::new(std::fs::File::open(path).ok()?);
    let manifest = archive
        .entries_with_seek()
        .ok()?
        .map_while(Result::ok)
        .find(|e| {
            e.path()
                .is_ok_and(|p| p.file_name().is_some_and(|n| n == "manifest.json"))
        })?;
    let mut said = String::new();
    manifest.take(MAX_MANIFEST).read_to_string(&mut said).ok()?;
    let version = serde_json::from_str::<Manifest>(&said).ok()?.bragnan_version;
    semver::Version::parse(&version).ok().map(|v| v.to_string())
}

/// When a backup was made, from the name of its file; `None` for any other name.
pub fn made_at(file: &str) -> Option<OffsetDateTime> {
    let name = file.strip_prefix("bragnan-")?;
    let at = name
        .strip_suffix(".tar")
        .or_else(|| name.strip_suffix(".tar.age"))?;
    let format = format_description!("[year][month][day]T[hour][minute][second]Z");
    PrimitiveDateTime::parse(at, format)
        .ok()
        .map(PrimitiveDateTime::assume_utc)
}

/// The backups of a folder, newest first. `free`: what is left on its disk, 0 when unknown.
pub fn list(dir: &Path, free: u64) -> Vec<BackupFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new(); // No backup was ever made.
    };
    let mut found: Vec<BackupFile> = entries
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let made_at = made_at(&file)?;
            // Not followed: a link is not a backup the installer made.
            let meta = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
            let bytes = meta.len();
            let blocked = if file.ends_with(".age") {
                Some(Block::Encrypted)
            } else if !dir.join(format!("{file}.sha256")).is_file() {
                Some(Block::NoChecksum)
            } else if free > 0 && free < bytes.saturating_mul(ROOM) {
                Some(Block::NoRoom)
            } else {
                None
            };
            let version = (blocked != Some(Block::Encrypted))
                .then(|| version_of(&dir.join(&file)))
                .flatten();
            Some(BackupFile {
                file,
                made_at,
                bytes,
                blocked,
                version,
            })
        })
        .collect();
    found.sort_by_key(|b| std::cmp::Reverse(b.made_at));
    found
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_backups_are_listed_newest_first_with_what_stops_a_restore() {
        let dir = std::env::temp_dir().join(format!("bragnan-backups-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("bragnan-20270101T000000Z.tar")).unwrap();
        for (file, size) in [
            ("bragnan-20270110T031500Z.tar", 10),
            ("bragnan-20270110T031500Z.tar.sha256", 1),
            ("bragnan-20270112T031500Z.tar", 10),
            ("bragnan-20270111T031500Z.tar.age", 10),
            ("bragnan-20270113T031500Z.tar", 100),
            ("bragnan-20270113T031500Z.tar.sha256", 1),
            ("notes.txt", 1),
        ] {
            std::fs::write(dir.join(file), vec![0; size]).unwrap();
        }
        let blocks = |free| {
            list(&dir, free)
                .into_iter()
                .map(|b| b.blocked)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            blocks(499),
            [
                Some(Block::NoRoom),
                Some(Block::NoChecksum),
                Some(Block::Encrypted),
                None
            ]
        );
        assert_eq!(blocks(500)[0], None);
        assert_eq!(blocks(0)[0], None);
        assert_eq!(list(&dir, 0)[0].file, "bragnan-20270113T031500Z.tar");
        assert!(list(&dir.join("none"), 0).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_backup_says_which_version_made_it() {
        let dir = std::env::temp_dir().join(format!("bragnan-backups-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        // As the installer makes it: the folder itself, then its files, the manifest after a large one.
        let made_by = |manifest: &str| {
            let mut tar = tar::Builder::new(Vec::new());
            for (name, bytes) in [
                ("./database.dump", vec![7_u8; 100_000]),
                ("./manifest.json", manifest.into()),
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_size(bytes.len() as u64);
                header.set_mode(0o600);
                tar.append_data(&mut header, name, bytes.as_slice()).unwrap();
            }
            let file = dir.join("bragnan-20270110T031500Z.tar");
            std::fs::write(&file, tar.into_inner().unwrap()).unwrap();
            version_of(&file)
        };
        assert_eq!(
            made_by(r#"{"format":1,"created_at":"20270110T031500Z","bragnan_version":"0.27.0"}"#).as_deref(),
            Some("0.27.0")
        );
        for unknown in [
            r#"{"bragnan_version":"latest"}"#,
            r#"{"bragnan_version":"../../0.27.0"}"#,
            r#"{"format":1}"#,
            "",
        ] {
            assert_eq!(made_by(unknown), None, "{unknown}");
        }
        std::fs::write(dir.join("other.tar"), "not an archive").unwrap();
        assert_eq!(version_of(&dir.join("other.tar")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_backup_is_known_by_its_name() {
        assert_eq!(
            made_at("bragnan-20270110T031500Z.tar.age"),
            Some(time::macros::datetime!(2027-01-10 03:15 UTC))
        );
        for no in [
            "bragnan-.tar",
            "bragnan-20271310T031500Z.tar",
            "bragnan-20270110T031500Z.tar/../x",
        ] {
            assert_eq!(made_at(no), None, "{no}");
        }
    }
}
