//! App packages (`.bragnan` files): a zip with `manifest.json`, the app's files, an index of
//! their SHA-256 digests (`META/index.json`) and, when published, an Ed25519 signature of that
//! index (`META/signature.json`).
//!
//! The checksum of a package is the digest of its index, so it names the content whatever the zip
//! compression. Reading checks sizes before inflating, every digest, and that the manifest's files
//! are all there. A signature proves who published the package and that it was not changed; it
//! does not prove the app is safe.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    AppError,
    manifest::{Kind, Manifest, SKILL},
};

pub const EXTENSION: &str = "bragnan";
pub const MAX_PACKAGE_BYTES: usize = 50 * 1024 * 1024;
const MAX_FILES: usize = 500;
const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 100 * 1024 * 1024;
const INDEX: &str = "META/index.json";
const SIGNATURE: &str = "META/signature.json";
const MANIFEST: &str = "manifest.json";

/// File types a package may carry: what the host can serve or run, nothing executable natively.
const ALLOWED_EXTENSIONS: &[&str] = &[
    "json", "wasm", "html", "js", "mjs", "py", "css", "svg", "png", "jpg", "jpeg", "webp", "sql", "md",
    "txt", "woff2",
];
const ALLOWED_NAMES: &[&str] = &["LICENSE", "NOTICE"];
/// What a skill package may carry on top, under `references/` and `scripts/` only: text.
const SKILL_EXTENSIONS: &[&str] = &["sh", "cjs", "csv", "tsv", "yaml", "yml", "toml", "xml"];
/// A skill's own files, at most, and how large each may be (what `bragnan-agent` installs).
const MAX_SKILL_FILES: usize = 16;
const MAX_SKILL_FILE_BYTES: usize = 128 * 1024;
const MAX_SKILL_MD_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema: u32,
    files: BTreeMap<String, FileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignatureFile {
    algorithm: String,
    /// Publisher public key (base64, 32 bytes).
    key: String,
    /// Signature of the exact `META/index.json` bytes (base64).
    signature: String,
}

/// A package whose content matches its index (and its signature, when it has one).
#[derive(Debug, Clone)]
pub struct Package {
    pub manifest: Manifest,
    /// Hex SHA-256 of the index: names this exact content.
    pub checksum: String,
    /// Publisher key (base64) whose signature was verified; `None` for unsigned packages.
    pub signer: Option<String>,
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Package {
    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }

    pub fn module(&self) -> Option<&[u8]> {
        self.manifest.module.as_deref().and_then(|m| self.file(m))
    }

    /// The JavaScript script, for apps that have one instead of a module.
    pub fn script(&self) -> Option<&[u8]> {
        self.manifest.script.as_deref().and_then(|s| self.file(s))
    }

    /// Size of the app's files, for quotas.
    pub fn size(&self) -> u64 {
        self.files.values().map(|f| f.len() as u64).sum()
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::Package(msg.into())
}

fn allowed_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    ALLOWED_NAMES.contains(&name)
        || name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ALLOWED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// A file of a skill: under `references/` or `scripts/`.
pub fn skill_path(path: &str) -> bool {
    path.starts_with("references/") || path.starts_with("scripts/")
}

fn skill_file(path: &str) -> bool {
    skill_path(path)
        && path
            .rsplit_once('.')
            .is_some_and(|(_, ext)| SKILL_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// What only one kind of package may carry: an app has no shell script, and a skill is its
/// `SKILL.md`, the text files beside it and the pictures of its page (ADR-0088).
fn check_kind(manifest: &Manifest, files: &BTreeMap<String, Vec<u8>>) -> Result<(), AppError> {
    if manifest.kind != Kind::Skill {
        return match files.keys().find(|p| !allowed_file(p)) {
            Some(p) => Err(bad(format!("\"{p}\" is not allowed in a package"))),
            None => Ok(()),
        };
    }
    let skill = files.get(SKILL).map(Vec::as_slice).unwrap_or_default();
    if skill.len() > MAX_SKILL_MD_BYTES || std::str::from_utf8(skill).map_or(true, |t| t.trim().is_empty()) {
        return Err(bad("SKILL.md must be UTF-8 text of at most 64 KB, and not empty"));
    }
    let named = manifest.referenced_files();
    let mut own = 0;
    for (path, data) in files {
        if skill_path(path) {
            own += 1;
            if data.len() > MAX_SKILL_FILE_BYTES {
                return Err(bad(format!("{path} is larger than 128 KB")));
            }
            if std::str::from_utf8(data).map_or(true, |t| t.contains('\0')) {
                return Err(bad(format!("{path} must be text")));
            }
        } else if path != MANIFEST
            && !named.contains(&path.as_str())
            && !ALLOWED_NAMES.contains(&path.as_str())
        {
            return Err(bad(format!(
                "\"{path}\" is not allowed in a skill: its files are in references/ and scripts/"
            )));
        }
    }
    if own > MAX_SKILL_FILES {
        return Err(bad(format!("a skill carries at most {MAX_SKILL_FILES} files")));
    }
    Ok(())
}

/// The notes of one version in a changelog written as `## <version>` sections (an optional `[ ]`
/// around the version and a date after it are allowed), without the heading.
pub fn changelog_entry(changelog: &str, version: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in changelog.lines() {
        if let Some(head) = line.strip_prefix("## ") {
            if inside {
                break;
            }
            let v = head
                .trim()
                .trim_start_matches('[')
                .split([']', ' '])
                .next()
                .unwrap_or_default();
            inside = v.trim_start_matches('v') == version;
            continue;
        }
        if inside {
            out.push(line);
        }
    }
    out.join("\n").trim().chars().take(8000).collect()
}

/// The README of a schema 2 package is shown on its catalog page.
pub const MAX_README_BYTES: usize = 256 * 1024;

/// Reads and checks a package. Unsigned packages are returned with `signer: None`; a signature
/// that does not verify is an error.
pub fn read(bytes: &[u8]) -> Result<Package, AppError> {
    if bytes.len() > MAX_PACKAGE_BYTES {
        return Err(bad("the package is larger than 50 MB"));
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad("not a zip file"))?;
    if archive.len() > MAX_FILES + 2 {
        return Err(bad(format!("more than {MAX_FILES} files")));
    }
    let mut raw: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|_| bad("unreadable zip entry"))?;
        if entry.is_dir() {
            continue;
        }
        if entry.is_symlink() {
            return Err(bad("packages cannot contain links"));
        }
        let name = entry.name().map_err(|_| bad("unreadable file name"))?.to_string();
        let meta = name == INDEX || name == SIGNATURE;
        if !meta && (!crate::manifest::valid_path(&name) || !(allowed_file(&name) || skill_file(&name))) {
            return Err(bad(format!("\"{name}\" is not allowed in a package")));
        }
        // Declared sizes are checked before inflating, then enforced while reading.
        if entry.size() > MAX_FILE_BYTES {
            return Err(bad(format!("{name} is larger than 20 MB")));
        }
        total += entry.size();
        if total > MAX_TOTAL_BYTES {
            return Err(bad("the package unpacks to more than 100 MB"));
        }
        let mut buf = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
        (&mut entry)
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|_| bad(format!("{name} is damaged")))?;
        if buf.len() as u64 != entry.size() {
            return Err(bad(format!("{name} is damaged")));
        }
        if raw.insert(name.clone(), buf).is_some() {
            return Err(bad(format!("{name} appears twice")));
        }
    }

    let index_bytes = raw
        .remove(INDEX)
        .ok_or_else(|| bad("META/index.json is missing"))?;
    let index: Index = serde_json::from_slice(&index_bytes).map_err(|_| bad("META/index.json is invalid"))?;
    if index.schema != 1 {
        return Err(bad("unknown index schema"));
    }
    let signer = match raw.remove(SIGNATURE) {
        Some(sig) => Some(verify(&index_bytes, &sig)?),
        None => None,
    };
    for (path, data) in &raw {
        let entry = index
            .files
            .get(path)
            .ok_or_else(|| bad(format!("{path} is not in the index")))?;
        if entry.size != data.len() as u64 || entry.sha256 != sha256_hex(data) {
            return Err(bad(format!("{path} does not match its checksum")));
        }
    }
    if let Some(missing) = index.files.keys().find(|p| !raw.contains_key(*p)) {
        return Err(bad(format!("{missing} is listed but missing")));
    }
    let manifest = Manifest::parse(raw.get(MANIFEST).ok_or_else(|| bad("manifest.json is missing"))?)?;
    if let Some(missing) = manifest
        .referenced_files()
        .into_iter()
        .find(|p| !raw.contains_key(*p))
    {
        return Err(bad(format!(
            "the manifest points at {missing}, which is not in the package"
        )));
    }
    if manifest.schema >= 2 {
        let readme = raw
            .get(crate::manifest::README)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if readme.len() > MAX_README_BYTES || std::str::from_utf8(readme).is_err() {
            return Err(bad("README.md must be UTF-8 text of at most 256 KB"));
        }
        if std::str::from_utf8(readme).is_ok_and(|t| t.trim().is_empty()) {
            return Err(bad("README.md is empty: say what the app does and how to use it"));
        }
    }
    check_kind(&manifest, &raw)?;
    crate::page::check_package(&manifest, |path| {
        let text = raw.get(path).and_then(|b| std::str::from_utf8(b).ok());
        text.map(str::to_owned)
    })?;
    Ok(Package {
        manifest,
        checksum: sha256_hex(&index_bytes),
        signer,
        files: raw,
    })
}

fn verify(index: &[u8], signature_file: &[u8]) -> Result<String, AppError> {
    let s: SignatureFile =
        serde_json::from_slice(signature_file).map_err(|_| bad("META/signature.json is invalid"))?;
    if s.algorithm != "ed25519" {
        return Err(bad("unknown signature algorithm"));
    }
    let key = STANDARD
        .decode(&s.key)
        .map_err(|_| bad("invalid publisher key"))?;
    let sig = STANDARD
        .decode(&s.signature)
        .map_err(|_| bad("invalid signature"))?;
    if key.len() != 32 {
        return Err(bad("invalid publisher key"));
    }
    UnparsedPublicKey::new(&ED25519, &key)
        .verify(index, &sig)
        .map_err(|_| AppError::Signature)?;
    Ok(s.key)
}

/// A new publisher key pair: (private key as PKCS#8 base64, public key base64).
pub fn generate_key() -> Result<(zeroize::Zeroizing<String>, String), AppError> {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new())
        .map_err(|_| bad("key generation failed"))?;
    let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| bad("key generation failed"))?;
    Ok((
        zeroize::Zeroizing::new(STANDARD.encode(pkcs8.as_ref())),
        STANDARD.encode(key.public_key().as_ref()),
    ))
}

/// Builds a package from a directory: every non-hidden file, the index, and a signature when a
/// key (PKCS#8, base64) is given. The output is the same for the same input.
pub fn build(dir: &Path, signing_key: Option<&str>) -> Result<(Vec<u8>, Package), AppError> {
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    collect(dir, dir, &mut files)?;
    pack(files, signing_key)
}

/// Builds a package from its files (path → content), with the same checks as [`build`].
pub fn pack(
    files: BTreeMap<String, Vec<u8>>,
    signing_key: Option<&str>,
) -> Result<(Vec<u8>, Package), AppError> {
    if let Some(p) = files
        .iter()
        .find(|(p, d)| {
            !crate::manifest::valid_path(p)
                || !(allowed_file(p) || skill_file(p))
                || d.len() as u64 > MAX_FILE_BYTES
        })
        .map(|(p, _)| p)
    {
        return Err(bad(format!(
            "{p} cannot be packaged (unsupported file type or name, or larger than 20 MB)"
        )));
    }
    if files.len() > MAX_FILES {
        return Err(bad(format!("more than {MAX_FILES} files")));
    }
    let manifest = Manifest::parse(
        files
            .get(MANIFEST)
            .ok_or_else(|| bad("manifest.json is missing"))?,
    )?;
    manifest.check_license()?;
    if let Some(missing) = manifest
        .referenced_files()
        .into_iter()
        .find(|p| !files.contains_key(*p))
    {
        return Err(bad(format!(
            "the manifest points at {missing}, which is not in the folder"
        )));
    }
    let index = Index {
        schema: 1,
        files: files
            .iter()
            .map(|(p, d)| {
                (
                    p.clone(),
                    FileEntry {
                        sha256: sha256_hex(d),
                        size: d.len() as u64,
                    },
                )
            })
            .collect(),
    };
    let index_bytes = serde_json::to_vec_pretty(&index).map_err(|e| bad(e.to_string()))?;
    let signature = signing_key
        .map(|k| {
            let pkcs8 = STANDARD
                .decode(k.trim())
                .map_err(|_| bad("the key is not base64"))?;
            let key = Ed25519KeyPair::from_pkcs8(&pkcs8).map_err(|_| bad("the key is not an Ed25519 key"))?;
            serde_json::to_vec_pretty(&SignatureFile {
                algorithm: "ed25519".into(),
                key: STANDARD.encode(key.public_key().as_ref()),
                signature: STANDARD.encode(key.sign(&index_bytes).as_ref()),
            })
            .map_err(|e| bad(e.to_string()))
        })
        .transpose()?;

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    let mut add = |name: &str, data: &[u8]| -> Result<(), AppError> {
        zip.start_file(name, opts).map_err(|e| bad(e.to_string()))?;
        zip.write_all(data).map_err(|e| bad(e.to_string()))
    };
    add(INDEX, &index_bytes)?;
    if let Some(sig) = &signature {
        add(SIGNATURE, sig)?;
    }
    for (p, d) in &files {
        add(p, d)?;
    }
    let bytes = zip.finish().map_err(|e| bad(e.to_string()))?.into_inner();
    let package = read(&bytes)?;
    Ok((bytes, package))
}

fn collect(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), AppError> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| bad(format!("cannot read {}: {e}", dir.display())))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let ty = e.file_type().map_err(|err| bad(err.to_string()))?;
        let path = e.path();
        if ty.is_symlink() {
            return Err(bad(format!(
                "{} is a link; packages cannot contain links",
                path.display()
            )));
        }
        if ty.is_dir() {
            collect(root, &path, out)?;
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .map_err(|err| bad(err.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        // What the pictures and the tests of a draft are made from is not part of the app.
        if [crate::drafts::PREVIEW, crate::drafts::TESTS].contains(&rel.as_str()) {
            continue;
        }
        if !crate::manifest::valid_path(&rel) || !(allowed_file(&rel) || skill_file(&rel)) {
            return Err(bad(format!(
                "{rel} cannot be packaged (unsupported file type or name)"
            )));
        }
        let data = std::fs::read(&path).map_err(|err| bad(format!("cannot read {rel}: {err}")))?;
        if data.len() as u64 > MAX_FILE_BYTES {
            return Err(bad(format!("{rel} is larger than 20 MB")));
        }
        out.insert(rel, data);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A package folder for the sample manifest, in a fresh temporary directory.
    pub fn sample_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bragnan-app-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["migrations", "screenshots"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let manifest = serde_json::to_vec_pretty(&crate::manifest::tests::sample()).unwrap();
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        std::fs::write(dir.join("icon.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        std::fs::write(dir.join("app.wasm"), b"\0asm\x01\0\0\0").unwrap();
        std::fs::write(
            dir.join("migrations/0001_places.sql"),
            "CREATE TABLE places(name TEXT);",
        )
        .unwrap();
        std::fs::write(dir.join("screenshots/forecast.png"), b"\x89PNG").unwrap();
        std::fs::write(dir.join(".DS_Store"), b"ignored").unwrap();
        dir
    }

    pub fn key() -> String {
        generate_key().unwrap().0.to_string()
    }

    fn rezip(bytes: &[u8], edit: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>) -> Vec<u8> {
        let mut src = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..src.len() {
            let mut e = src.by_index(i).unwrap();
            let name = e.name().unwrap().to_string();
            let mut data = Vec::new();
            e.read_to_end(&mut data).unwrap();
            if let Some(data) = edit(&name, data) {
                out.start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                out.write_all(&data).unwrap();
            }
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn signed_package_round_trips_and_is_deterministic() {
        let dir = sample_dir("roundtrip");
        let k = key();
        let (bytes, pkg) = build(&dir, Some(&k)).unwrap();
        assert_eq!(pkg.manifest.id, "org.example.weather");
        assert!(pkg.signer.is_some());
        assert!(!pkg.files.contains_key(".DS_Store"));
        assert_eq!(pkg.module(), Some(&b"\0asm\x01\0\0\0"[..]));
        let (again, _) = build(&dir, Some(&k)).unwrap();
        assert_eq!(bytes, again, "same folder, same key: same bytes");
        let unsigned = build(&dir, None).unwrap().1;
        assert_eq!(unsigned.signer, None);
        assert_eq!(unsigned.checksum, pkg.checksum, "the checksum names the content");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tampering_is_detected() {
        let dir = sample_dir("tamper");
        let (bytes, _) = build(&dir, Some(&key())).unwrap();
        std::fs::remove_dir_all(dir).unwrap();

        let changed = rezip(&bytes, |n, d| {
            Some(if n == "app.wasm" { b"evil".to_vec() } else { d })
        });
        assert!(read(&changed).unwrap_err().to_string().contains("checksum"));

        let extra = {
            let mut b = rezip(&bytes, |_, d| Some(d));
            let mut z = zip::ZipWriter::new_append(Cursor::new(&mut b)).unwrap();
            z.start_file("extra.js", zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"1").unwrap();
            z.finish().unwrap();
            b
        };
        assert!(read(&extra).unwrap_err().to_string().contains("not in the index"));

        let reindexed = rezip(&bytes, |n, d| {
            Some(if n == INDEX {
                String::from_utf8(d)
                    .unwrap()
                    .replace("\"size\": 8", "\"size\": 9")
                    .into_bytes()
            } else {
                d
            })
        });
        assert!(matches!(read(&reindexed), Err(AppError::Signature)));

        let missing = rezip(&bytes, |n, d| (n != "icon.svg").then_some(d));
        assert!(read(&missing).unwrap_err().to_string().contains("missing"));
    }

    #[test]
    fn unsafe_entries_are_refused() {
        let dir = sample_dir("unsafe");
        let (bytes, _) = build(&dir, None).unwrap();
        std::fs::write(dir.join("run.sh"), "#!/bin/sh").unwrap();
        assert!(build(&dir, None).unwrap_err().to_string().contains("run.sh"));
        std::fs::remove_dir_all(dir).unwrap();

        for name in ["../escape.json", "/abs.json", "bin/tool.exe"] {
            let mut b = bytes.clone();
            let mut z = zip::ZipWriter::new_append(Cursor::new(&mut b)).unwrap();
            z.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
            assert!(
                read(&b).unwrap_err().to_string().contains("not allowed"),
                "{name}"
            );
        }
        assert!(read(b"not a zip").is_err());
    }

    #[test]
    fn a_schema_2_package_carries_its_readme() {
        let dir = sample_dir("v2");
        let manifest = serde_json::to_vec_pretty(&crate::manifest::tests::sample_v2()).unwrap();
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        std::fs::write(dir.join("cover.png"), b"\x89PNG").unwrap();
        std::fs::write(dir.join("CHANGELOG.md"), "## 1.2.0\n\n- Hourly forecasts\n").unwrap();
        let err = build(&dir, None).unwrap_err().to_string();
        assert!(err.contains("README.md"), "{err}");
        std::fs::write(dir.join("README.md"), "  \n").unwrap();
        assert!(build(&dir, None).unwrap_err().to_string().contains("empty"));
        std::fs::write(dir.join("README.md"), "# Weather\n\nForecasts for your places.\n").unwrap();
        let (_, pkg) = build(&dir, None).unwrap();
        assert_eq!(pkg.manifest.schema, 2);
        assert!(pkg.file("README.md").is_some());
        std::fs::write(dir.join("README.md"), vec![b'a'; MAX_README_BYTES + 1]).unwrap();
        assert!(build(&dir, None).unwrap_err().to_string().contains("256 KB"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_version_s_notes_are_read_from_the_changelog() {
        let text = "# Changes\n\n## [1.3.0] - 2026-12-01\n\n- Hourly forecasts\n- Fewer requests\n\n## 1.2.0\n\n- First release\n";
        assert_eq!(
            changelog_entry(text, "1.3.0"),
            "- Hourly forecasts\n- Fewer requests"
        );
        assert_eq!(changelog_entry(text, "1.2.0"), "- First release");
        assert_eq!(changelog_entry(text, "0.9.0"), "");
    }
}
