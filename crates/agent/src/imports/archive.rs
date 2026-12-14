//! Unpacking an uploaded archive (zip, tar or tar.gz) into a private directory, refusing links,
//! paths that leave it and archives that unpack to far more than they weigh (ADR-0055).

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use bragnan_core::error::{Error, ErrorKind};

/// Entries an archive may hold (folders included).
pub const MAX_ENTRIES: usize = 50_000;
/// Bytes an archive may unpack to.
pub const MAX_UNPACKED: u64 = 2 * 1024 * 1024 * 1024;
/// Largest file in an archive.
pub const MAX_FILE: u64 = 200 * 1024 * 1024;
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
        None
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
}

impl Budget {
    fn entry(&mut self) -> Result<(), Error> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(too_large("The archive has more than 50,000 entries."));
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
    let mut size: u64 = 0;
    loop {
        let n = from.read(&mut buf).map_err(|_| bad("The archive is damaged."))?;
        if n == 0 {
            break;
        }
        size += n as u64;
        budget.total += n as u64;
        if size > MAX_FILE {
            return Err(too_large(format!(
                "“{}” is larger than 200 MB.",
                path.chars().take(100).collect::<String>()
            )));
        }
        if budget.total > budget.limit {
            return Err(too_large("The archive unpacks to too much data."));
        }
        out.write_all(&buf[..n]).map_err(Error::internal)?;
    }
    Ok(())
}

/// Unpacks `archive` into `dest` (created, and removed again on error). Returns the files'
/// paths, relative to `dest`, sorted.
pub fn unpack(archive: &Path, dest: &Path) -> Result<Vec<String>, Error> {
    unpack_with(archive, dest, Links::Refuse)
}

/// What to do with a link in an archive. An uploaded archive with links is refused; a folder
/// the instance fetched over SSH (ADR-0057) is a live home directory, where links are common:
/// they are left out, never followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links {
    Refuse,
    Skip,
}

/// Unpacks like [`unpack`], with the given rule for links.
pub fn unpack_with(archive: &Path, dest: &Path, links: Links) -> Result<Vec<String>, Error> {
    let r = unpack_inner(archive, dest, links);
    if r.is_err() {
        let _ = fs::remove_dir_all(dest);
    }
    r
}

fn unpack_inner(archive: &Path, dest: &Path, links: Links) -> Result<Vec<String>, Error> {
    let size = fs::metadata(archive).map_err(Error::internal)?.len();
    let mut head = [0u8; 512];
    let n = {
        let mut f = fs::File::open(archive).map_err(Error::internal)?;
        read_up_to(&mut f, &mut head).map_err(Error::internal)?
    };
    let kind = kind(&head[..n]).ok_or_else(|| {
        file_error(
            ErrorKind::Validation,
            "not_an_archive",
            "This is not a zip or tar.gz archive.",
        )
    })?;
    fs::create_dir_all(dest).map_err(Error::internal)?;
    let mut budget = Budget {
        entries: 0,
        total: 0,
        limit: MAX_UNPACKED.min(size.saturating_mul(MAX_RATIO) + RATIO_ALLOWANCE),
    };
    let mut files = Vec::new();
    match kind {
        Kind::Zip => {
            let file = fs::File::open(archive).map_err(Error::internal)?;
            let mut zip = zip::ZipArchive::new(file).map_err(|_| bad("This is not a zip archive."))?;
            for i in 0..zip.len() {
                budget.entry()?;
                let entry = zip.by_index(i).map_err(|_| bad("The archive is damaged."))?;
                if entry.is_symlink() {
                    if links == Links::Skip {
                        continue;
                    }
                    return Err(bad("The archive holds links, which are not imported."));
                }
                let name = entry
                    .name()
                    .map_err(|_| bad("The archive has an unreadable name."))?
                    .into_owned();
                if entry.is_dir() {
                    continue;
                }
                let Some(path) = safe_path(&name)? else { continue };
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
                if kind.is_symlink() || kind.is_hard_link() {
                    if links == Links::Skip {
                        continue;
                    }
                    return Err(bad("The archive holds links, which are not imported."));
                }
                if !kind.is_file() {
                    continue;
                }
                let name = String::from_utf8(entry.path_bytes().into_owned())
                    .map_err(|_| bad("The archive has an unreadable name."))?;
                let Some(path) = safe_path(&name)? else { continue };
                write_entry(dest, &path, entry, &mut budget)?;
                files.push(path);
            }
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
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
            let files = unpack(&archive, &dest).unwrap();
            assert_eq!(files, vec!["a/SOUL.md", "a/b/c.txt"]);
            assert_eq!(fs::read_to_string(dest.join("a/SOUL.md")).unwrap(), "be kind");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_fetched_over_ssh_skips_its_links_instead_of_failing() {
        let dir = tmp("links");
        let archive = dir.join("x");
        fs::write(
            &archive,
            targz_of(&[(".openclaw/openclaw.json", b"{}")], Some(".openclaw/link")),
        )
        .unwrap();
        let dest = dir.join("out");
        let files = unpack_with(&archive, &dest, Links::Skip).unwrap();
        assert_eq!(files, vec![".openclaw/openclaw.json"]);
        assert!(!dest.join(".openclaw/link").exists());
        let refused = dir.join("refused");
        assert!(unpack_with(&archive, &refused, Links::Refuse).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_paths_that_leave_links_and_bombs() {
        let dir = tmp("bad");
        let cases: Vec<(Vec<u8>, ErrorKind)> = vec![
            (zip_of(&[("../evil", b"x")]), ErrorKind::Validation),
            (zip_of(&[("/etc/evil", b"x")]), ErrorKind::Validation),
            (targz_of(&[("ok.txt", b"x")], Some("link")), ErrorKind::Validation),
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
