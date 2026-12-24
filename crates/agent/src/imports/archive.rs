//! Unpacking an archive (zip, tar or tar.gz) into a private directory, refusing paths that leave it and
//! archives that unpack to far more than they weigh or than this server has room for (ADR-0055, ADR-0135).
//! Links are never followed nor made: a live home has some, so each is named among what is left.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use bragnan_core::error::{Error, ErrorKind};

use super::aside::{self, Left};
use super::scan::Noted;

/// Entries an archive may hold (folders included).
pub const MAX_ENTRIES: usize = 500_000;
/// Bytes an archive may unpack to: years of conversations and files. The room left on the disk may allow less.
pub const MAX_UNPACKED: u64 = 50 * 1024 * 1024 * 1024;
/// What is always left free on the disk.
const KEEP_FREE: u64 = 3 * 1024 * 1024 * 1024;
/// Links named one by one; the rest are counted.
const MAX_LINKS: usize = 500;
/// An archive may unpack to this many times its size (plus a small allowance).
const MAX_RATIO: u64 = 100;
const RATIO_ALLOWANCE: u64 = 16 * 1024 * 1024;

/// An error about the uploaded file, with the code the web app translates.
pub(crate) fn file_error(kind: ErrorKind, code: &str, m: impl Into<String>) -> Error {
    let mut e = Error::new(kind, m);
    e.fields.push(bragnan_core::error::FieldError {
        field: "file".into(),
        code: code.into(),
    });
    e
}

fn bad(m: impl Into<String>) -> Error {
    file_error(ErrorKind::Validation, "unsafe_archive", m)
}

fn too_large(m: impl Into<String>) -> Error {
    file_error(ErrorKind::PayloadTooLarge, "too_large", m)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Zip,
    Tar,
    TarGz,
    /// Not an archive: the one file some assistants give, under a name that says how to read it.
    File(&'static str),
}

/// A file given on its own: a database, or JSON, whole or line by line.
fn alone(head: &[u8]) -> Option<Kind> {
    if head.starts_with(b"SQLite format 3\0") {
        return Some(Kind::File("export.sqlite3"));
    }
    let text = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head);
    let start = text.iter().find(|b| !b.is_ascii_whitespace())?;
    let first = text.split(|b| *b == b'\n').next()?;
    let lines = *start == b'{'
        && first.len() < text.len()
        && serde_json::from_slice::<serde::de::IgnoredAny>(first).is_ok();
    match (start, lines) {
        (_, true) => Some(Kind::File("export.jsonl")),
        (b'[' | b'{', _) => Some(Kind::File("export.json")),
        _ => None,
    }
}

/// The archive's format, from its first bytes.
pub fn kind(head: &[u8]) -> Option<Kind> {
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        Some(Kind::Zip)
    } else if head.starts_with(&[0x1f, 0x8b]) {
        Some(Kind::TarGz)
    } else if head.len() >= 262 && &head[257..262] == b"ustar" {
        Some(Kind::Tar)
    } else {
        alone(head)
    }
}

/// A path inside the archive made safe: forward slashes, no root, no `..`, no empty or `.`
/// segments. `None` for names to ignore (macOS metadata); an error for a path that leaves.
fn safe_path(raw: &str) -> Result<Option<String>, Error> {
    let name = raw.replace('\\', "/");
    if name.starts_with('/') || name.as_bytes().get(1) == Some(&b':') {
        return Err(bad("The archive has a path that leaves it."));
    }
    let mut parts = Vec::new();
    for seg in name.split('/') {
        match seg {
            "" | "." => {}
            ".." => return Err(bad("The archive has a path that leaves it.")),
            s if s.chars().any(char::is_control) => return Err(bad("The archive has an unreadable name.")),
            s => parts.push(s),
        }
    }
    if parts.is_empty()
        || parts.first() == Some(&"__MACOSX")
        || parts
            .last()
            .is_some_and(|p| *p == ".DS_Store" || p.starts_with("._"))
    {
        return Ok(None);
    }
    Ok(Some(parts.join("/")))
}

struct Budget {
    entries: usize,
    total: u64,
    limit: u64,
    /// The limit is what the disk has room for.
    for_room: bool,
}

/// How much more this server may write where `dir` is. `None` when it cannot tell.
pub fn room(dir: &Path) -> Option<u64> {
    bragnan_memory::local_models::disk_free(dir).map(|free| free.saturating_sub(KEEP_FREE))
}

/// What came out of an archive.
#[derive(Debug, Default)]
pub struct Unpacked {
    /// Every file, by its path.
    pub files: Vec<String>,
    /// What was not unpacked, and why.
    pub left: Vec<Noted>,
}

/// Links and folders seen on the way, that stay in the archive.
#[derive(Default)]
struct Aside {
    folders: Left,
    links: Vec<String>,
}

impl Aside {
    fn link(&mut self, name: &str) {
        self.links.push(name.replace('\\', "/"));
    }

    fn into_notes(self) -> Vec<Noted> {
        let mut out = self.folders.into_notes();
        let more = self.links.len().saturating_sub(MAX_LINKS);
        out.extend(self.links.into_iter().take(MAX_LINKS).map(|path| Noted {
            path,
            reason: "link".into(),
        }));
        if more > 0 {
            out.push(Noted {
                path: format!("… +{more}"),
                reason: "link".into(),
            });
        }
        out
    }
}

impl Budget {
    fn entry(&mut self) -> Result<(), Error> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(too_large("The archive has more than 500,000 entries."));
        }
        Ok(())
    }
}

/// Copies one entry to `dest/path`, counting what it really unpacks to.
fn write_entry(dest: &Path, path: &str, mut from: impl Read, budget: &mut Budget) -> Result<(), Error> {
    let target: PathBuf = dest.join(path);
    if target.is_dir() {
        return Err(bad("The archive is damaged: a file and a folder share a name."));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|_| bad("The archive is damaged: a file and a folder share a name."))?;
    }
    let mut out = fs::File::create(&target).map_err(Error::internal)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = from.read(&mut buf).map_err(|_| bad("The archive is damaged."))?;
        if n == 0 {
            break;
        }
        budget.total += n as u64;
        if budget.total > budget.limit {
            return Err(if budget.for_room {
                file_error(
                    ErrorKind::PayloadTooLarge,
                    "no_room",
                    "This server has no room left to unpack the archive.",
                )
            } else {
                too_large("The archive unpacks to too much data.")
            });
        }
        out.write_all(&buf[..n]).map_err(Error::internal)?;
    }
    Ok(())
}

/// Unpacks `archive` into `dest` (created, and removed again on error).
pub fn unpack(archive: &Path, dest: &Path) -> Result<Unpacked, Error> {
    let r = unpack_inner(archive, dest);
    if r.is_err() {
        let _ = fs::remove_dir_all(dest);
    }
    r
}

fn unpack_inner(archive: &Path, dest: &Path) -> Result<Unpacked, Error> {
    let size = fs::metadata(archive).map_err(Error::internal)?.len();
    // Enough for the first line of a file of lines.
    let mut head = vec![0u8; 256 * 1024];
    let n = {
        let mut f = fs::File::open(archive).map_err(Error::internal)?;
        read_up_to(&mut f, &mut head).map_err(Error::internal)?
    };
    let kind = kind(&head[..n]).ok_or_else(|| {
        file_error(
            ErrorKind::Validation,
            "not_an_archive",
            "This is not a zip or tar.gz archive, nor the file an assistant exports.",
        )
    })?;
    fs::create_dir_all(dest).map_err(Error::internal)?;
    let limit = MAX_UNPACKED.min(size.saturating_mul(MAX_RATIO) + RATIO_ALLOWANCE);
    // The archive itself is kept beside, encrypted.
    let room = room(dest).map_or(u64::MAX, |r| r.saturating_sub(size));
    let mut budget = Budget {
        entries: 0,
        total: 0,
        limit: limit.min(room),
        for_room: room < limit,
    };
    let (mut files, mut left) = (Vec::new(), Aside::default());
    match kind {
        Kind::File(name) => {
            budget.entry()?;
            let file = fs::File::open(archive).map_err(Error::internal)?;
            write_entry(dest, name, file, &mut budget)?;
            files.push(name.to_owned());
        }
        Kind::Zip => {
            let file = fs::File::open(archive).map_err(Error::internal)?;
            let mut zip = zip::ZipArchive::new(file).map_err(|_| bad("This is not a zip archive."))?;
            for i in 0..zip.len() {
                budget.entry()?;
                let entry = zip.by_index(i).map_err(|_| bad("The archive is damaged."))?;
                let name = entry
                    .name()
                    .map_err(|_| bad("The archive has an unreadable name."))?
                    .into_owned();
                if entry.is_symlink() {
                    left.link(&name);
                    continue;
                }
                if entry.is_dir() {
                    continue;
                }
                let Some(path) = safe_path(&name)? else { continue };
                if let Some((folder, why)) = aside::never_unpacked(&path) {
                    left.folders.add(folder, why);
                    continue;
                }
                write_entry(dest, &path, entry, &mut budget)?;
                files.push(path);
            }
        }
        Kind::Tar | Kind::TarGz => {
            let file = fs::File::open(archive).map_err(Error::internal)?;
            let reader: Box<dyn Read> = if kind == Kind::TarGz {
                Box::new(flate2::read::GzDecoder::new(io::BufReader::new(file)))
            } else {
                Box::new(io::BufReader::new(file))
            };
            let mut tar = tar::Archive::new(reader);
            let entries = tar.entries().map_err(|_| bad("The archive is damaged."))?;
            for entry in entries {
                budget.entry()?;
                let entry = entry.map_err(|_| bad("The archive is damaged."))?;
                let kind = entry.header().entry_type();
                let link = kind.is_symlink() || kind.is_hard_link();
                if !kind.is_file() && !link {
                    continue;
                }
                let name = String::from_utf8(entry.path_bytes().into_owned())
                    .map_err(|_| bad("The archive has an unreadable name."))?;
                if link {
                    left.link(&name);
                    continue;
                }
                let Some(path) = safe_path(&name)? else { continue };
                if let Some((folder, why)) = aside::never_unpacked(&path) {
                    left.folders.add(folder, why);
                    continue;
                }
                write_entry(dest, &path, entry, &mut budget)?;
                files.push(path);
            }
        }
    }
    files.sort();
    files.dedup();
    Ok(Unpacked {
        files,
        left: left.into_notes(),
    })
}

fn read_up_to(f: &mut fs::File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        let m = f.read(&mut buf[n..])?;
        if m == 0 {
            break;
        }
        n += m;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bragnan-unpack-{name}-{}", uuid::Uuid::now_v7()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for (name, data) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn targz_of(entries: &[(&str, &[u8])], link: Option<&str>) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut b = tar::Builder::new(gz);
        for (name, data) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, name, *data).unwrap();
        }
        if let Some(l) = link {
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(tar::EntryType::Symlink);
            h.set_size(0);
            b.append_link(&mut h, l, "/etc/passwd").unwrap();
        }
        b.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn unpacks_zip_and_tar_gz_and_ignores_macos_metadata() {
        let dir = tmp("ok");
        for (i, bytes) in [
            zip_of(&[
                ("a/SOUL.md", b"be kind"),
                ("__MACOSX/._x", b"x"),
                ("a/b/c.txt", b"c"),
            ]),
            targz_of(
                &[
                    ("./a/SOUL.md", b"be kind"),
                    ("a/b/c.txt", b"c"),
                    ("a/.DS_Store", b"x"),
                ],
                None,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let archive = dir.join(format!("x{i}"));
            fs::write(&archive, bytes).unwrap();
            let dest = dir.join(format!("out{i}"));
            let files = unpack(&archive, &dest).unwrap().files;
            assert_eq!(files, vec!["a/SOUL.md", "a/b/c.txt"]);
            assert_eq!(fs::read_to_string(dest.join("a/SOUL.md")).unwrap(), "be kind");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn links_and_libraries_stay_in_the_archive_and_are_named() {
        let dir = tmp("links");
        let archive = dir.join("x");
        fs::write(
            &archive,
            targz_of(
                &[
                    (".openclaw/openclaw.json", b"{}"),
                    (".openclaw/workspace/app/node_modules/a/index.js", b"x"),
                    (".openclaw/workspace/app/node_modules/b/index.js", b"x"),
                ],
                Some(".openclaw/link"),
            ),
        )
        .unwrap();
        let dest = dir.join("out");
        let out = unpack(&archive, &dest).unwrap();
        assert_eq!(out.files, vec![".openclaw/openclaw.json"]);
        let left: Vec<(&str, &str)> = out
            .left
            .iter()
            .map(|n| (n.path.as_str(), n.reason.as_str()))
            .collect();
        assert_eq!(
            left,
            [
                (".openclaw/workspace/app/node_modules/", "installed"),
                (".openclaw/link", "link")
            ]
        );
        assert!(!dest.join(".openclaw/link").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_paths_that_leave_and_bombs() {
        let dir = tmp("bad");
        let cases: Vec<(Vec<u8>, ErrorKind)> = vec![
            (zip_of(&[("../evil", b"x")]), ErrorKind::Validation),
            (zip_of(&[("/etc/evil", b"x")]), ErrorKind::Validation),
            (b"not an archive at all".to_vec(), ErrorKind::Validation),
            (
                zip_of(&[("zeros.bin", &vec![0u8; 20 * 1024 * 1024])]),
                ErrorKind::PayloadTooLarge,
            ),
        ];
        for (i, (bytes, expected)) in cases.into_iter().enumerate() {
            let archive = dir.join(format!("x{i}"));
            fs::write(&archive, bytes).unwrap();
            let dest = dir.join(format!("out{i}"));
            let e = unpack(&archive, &dest).unwrap_err();
            assert_eq!(e.kind, expected, "case {i}: {}", e.message);
            assert!(!dest.exists(), "case {i} leaves nothing behind");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
