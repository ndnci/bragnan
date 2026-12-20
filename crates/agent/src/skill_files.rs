//! Skill folders (ADR-0053, amending ADR-0019): a skill may carry `references/` (text the agent
//! reads with `use_skill`) and `scripts/` (programs it may ask to run in the code sandbox, asked
//! every time). They are imported and exported with the skill as a zip folder in the common
//! agentskills.io layout; anything else in the folder is skipped and listed.

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_sandbox::Language;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::skills::{self, Parsed, Skill};

/// Files a skill carries, at most (they also travel as sandbox input files, 20 at most).
pub const MAX_FILES: usize = 16;
/// Largest file of a skill.
pub const MAX_FILE: usize = 128 * 1024;
/// A skill's `SKILL.md` and files together, at most.
pub const MAX_SKILL_BYTES: usize = 1024 * 1024;
/// Largest archive imported.
pub const MAX_ARCHIVE_BYTES: usize = 1024 * 1024;
/// Entries an archive may list (folders and skipped files included).
const MAX_ENTRIES: usize = 200;
const MAX_PATH: usize = 90;

/// A file of a skill: `references/…` or `scripts/…`, UTF-8 text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillFile {
    pub path: String,
    pub content: String,
}

/// A path a skill file may have: under `references/` or `scripts/`, plain characters, no `..`.
pub fn valid_path(path: &str) -> bool {
    let Some(rest) = path
        .strip_prefix("references/")
        .or_else(|| path.strip_prefix("scripts/"))
    else {
        return false;
    };
    !rest.is_empty()
        && path.len() <= MAX_PATH
        && !rest.ends_with('/')
        && rest
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '/'))
}

/// `script` or `reference`.
pub fn kind(path: &str) -> &'static str {
    if path.starts_with("scripts/") {
        "script"
    } else {
        "reference"
    }
}

/// The language a script runs in, from its extension; `None` for anything else.
pub fn language(path: &str) -> Option<Language> {
    if !path.starts_with("scripts/") {
        return None;
    }
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    match ext.as_str() {
        "py" => Some(Language::Python),
        "js" | "mjs" | "cjs" => Some(Language::Node),
        "sh" => Some(Language::Bash),
        _ => None,
    }
}

fn too_large(m: impl Into<String>) -> Error {
    Error::new(ErrorKind::PayloadTooLarge, m)
}

fn bad(m: impl Into<String>) -> Error {
    Error::new(ErrorKind::Validation, m.into())
}

/// Checks a skill's files: paths, count, sizes (with `instructions`), and no secrets.
pub fn check(files: &[SkillFile], instructions: &str) -> Result<(), Error> {
    if files.len() > MAX_FILES {
        return Err(bad(format!("A skill carries at most {MAX_FILES} files.")));
    }
    let mut total = instructions.len();
    let mut seen = std::collections::BTreeSet::new();
    for f in files {
        if !valid_path(&f.path) {
            return Err(bad(format!(
                "“{}” is not a skill file path (references/… or scripts/…).",
                f.path
            )));
        }
        if !seen.insert(f.path.as_str()) {
            return Err(bad(format!("“{}” appears twice.", f.path)));
        }
        if f.content.len() > MAX_FILE {
            return Err(too_large(format!("“{}” is larger than 128 KB.", f.path)));
        }
        total += f.content.len();
        if bragnan_core::redact::looks_like_secret(&f.content) {
            return Err(Error::field("files", "secret"));
        }
    }
    if total > MAX_SKILL_BYTES {
        return Err(too_large("A skill and its files are at most 1 MB."));
    }
    Ok(())
}

/// A skill folder read from an archive.
#[derive(Debug, Clone)]
pub struct Folder {
    pub parsed: Parsed,
    pub files: Vec<SkillFile>,
    /// Paths (inside the skill folder) that were not kept: other folders, binary files.
    pub skipped: Vec<String>,
}

/// Whether the bytes are a zip archive (rather than a `SKILL.md`).
pub fn is_archive(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
}

/// Reads a skill folder from a zip archive: `SKILL.md` at the root or in a single top folder,
/// `references/` and `scripts/` kept as text, anything else skipped and listed.
pub fn read_archive(bytes: &[u8]) -> Result<Folder, Error> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(too_large("A skill archive is at most 1 MB."));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad("This is not a zip archive."))?;
    if zip.len() > MAX_ENTRIES {
        return Err(bad("The archive has too many entries for a skill."));
    }
    let mut raw: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|_| bad("The archive is damaged."))?;
        let name = entry
            .name()
            .map_err(|_| bad("The archive has an unreadable name."))?
            .replace('\\', "/");
        if name.starts_with("__MACOSX/") || entry.is_dir() {
            continue;
        }
        if entry.is_symlink() {
            return Err(bad("A skill archive cannot contain links."));
        }
        if name.starts_with('/') || name.split('/').any(|s| s == "..") {
            return Err(bad(format!(
                "“{}” points outside the skill folder.",
                name.chars().take(100).collect::<String>()
            )));
        }
        if entry.size() > MAX_FILE as u64 {
            if name.ends_with("SKILL.md") || name.contains("references/") || name.contains("scripts/") {
                return Err(too_large(format!("“{name}” is larger than 128 KB.")));
            }
            raw.insert(name, Vec::new());
            continue;
        }
        total += entry.size();
        if total > MAX_SKILL_BYTES as u64 {
            return Err(too_large("The archive unpacks to more than 1 MB."));
        }
        let mut buf = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
        (&mut entry)
            .take(MAX_FILE as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|_| bad(format!("“{name}” is damaged.")))?;
        if buf.len() as u64 != entry.size() {
            return Err(bad(format!("“{name}” is damaged.")));
        }
        raw.insert(name, buf);
    }
    from_entries(raw)
}

/// Reads a skill folder from its files by path (an empty content stands for a file too large to
/// keep): `SKILL.md` at the root or in one top folder, as in an archive.
pub fn from_entries(mut raw: BTreeMap<String, Vec<u8>>) -> Result<Folder, Error> {
    // The folder: where SKILL.md is, at the root or in one top folder.
    let roots: Vec<&String> = raw
        .keys()
        .filter(|k| *k == "SKILL.md" || (k.ends_with("/SKILL.md") && k.matches('/').count() == 1))
        .collect();
    let prefix = match roots.as_slice() {
        [one] => one.trim_end_matches("SKILL.md").to_owned(),
        [] => return Err(bad("The archive has no SKILL.md.")),
        _ => {
            return Err(bad(
                "The archive holds several skills: import them one at a time.",
            ));
        }
    };
    let skill_md = raw.remove(&format!("{prefix}SKILL.md")).unwrap_or_default();
    let text = String::from_utf8(skill_md).map_err(|_| bad("SKILL.md is not UTF-8 text."))?;
    let parsed = skills::parse(&text)?;
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    for (name, data) in raw {
        let Some(path) = name.strip_prefix(&prefix) else {
            skipped.push(name);
            continue;
        };
        let text = (!data.is_empty() || name.ends_with(".md"))
            .then(|| String::from_utf8(data).ok())
            .flatten()
            .filter(|t| !t.contains('\0'));
        match text {
            Some(content) if valid_path(path) => files.push(SkillFile {
                path: path.to_owned(),
                content,
            }),
            _ => skipped.push(path.to_owned()),
        }
    }
    check(&files, &parsed.draft.instructions)?;
    Ok(Folder {
        parsed,
        files,
        skipped,
    })
}

/// The skill as a zip folder: `<name>/SKILL.md` and its files.
pub fn export_archive(skill: &Skill, files: &[SkillFile]) -> Result<Vec<u8>, Error> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o644);
    let fail = |e: &dyn std::fmt::Display| Error::new(ErrorKind::Internal, e.to_string());
    let mut add = |name: String, data: &[u8]| -> Result<(), Error> {
        zip.start_file(name, opts).map_err(|e| fail(&e))?;
        zip.write_all(data).map_err(|e| fail(&e))
    };
    add(
        format!("{}/SKILL.md", skill.name),
        skills::export(skill).as_bytes(),
    )?;
    for f in files {
        add(format!("{}/{}", skill.name, f.path), f.content.as_bytes())?;
    }
    Ok(zip.finish().map_err(|e| fail(&e))?.into_inner())
}

// ── Storage ─────────────────────────────────────────────────────────────────

/// A skill's files, by path (RLS: the person's own).
pub async fn list(tx: &mut Tx, skill_id: Uuid) -> Result<Vec<SkillFile>, Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT path, content FROM skill_files WHERE skill_id = $1 ORDER BY path")
            .bind(skill_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(path, content)| SkillFile { path, content })
        .collect())
}

/// Paths and sizes of a skill's files, without their content.
pub async fn index(tx: &mut Tx, skill_id: Uuid) -> Result<Vec<(String, i64)>, Error> {
    sqlx::query_as(
        "SELECT path, octet_length(content)::bigint FROM skill_files WHERE skill_id = $1 ORDER BY path",
    )
    .bind(skill_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The same for every skill of the person, by skill.
pub async fn index_all(tx: &mut Tx) -> Result<HashMap<Uuid, Vec<(String, i64)>>, Error> {
    let rows: Vec<(Uuid, String, i64)> =
        sqlx::query_as("SELECT skill_id, path, octet_length(content)::bigint FROM skill_files ORDER BY path")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    let mut out: HashMap<Uuid, Vec<(String, i64)>> = HashMap::new();
    for (id, path, size) in rows {
        out.entry(id).or_default().push((path, size));
    }
    Ok(out)
}

/// One file of a skill.
pub async fn get(tx: &mut Tx, skill_id: Uuid, path: &str) -> Result<Option<SkillFile>, Error> {
    let row: Option<String> =
        sqlx::query_scalar("SELECT content FROM skill_files WHERE skill_id = $1 AND path = $2")
            .bind(skill_id)
            .bind(path)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(row.map(|content| SkillFile {
        path: path.to_owned(),
        content,
    }))
}

/// Replaces a skill's files (after [`check`]).
pub async fn set(tx: &mut Tx, scope: Scope, skill_id: Uuid, files: &[SkillFile]) -> Result<(), Error> {
    sqlx::query("DELETE FROM skill_files WHERE skill_id = $1")
        .bind(skill_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for f in files {
        sqlx::query(
            "INSERT INTO skill_files (skill_id, tenant_id, user_id, path, content) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(skill_id)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(&f.path)
        .bind(&f.content)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

/// Stores an imported skill folder: in `review`, with its files, and what was skipped in its
/// provenance.
pub async fn import(
    tx: &mut Tx,
    scope: Scope,
    folder: Folder,
    file_name: Option<&str>,
) -> Result<Skill, Error> {
    let Folder {
        mut parsed,
        files,
        skipped,
    } = folder;
    check(&files, &parsed.draft.instructions)?;
    if let Some(name) = file_name {
        parsed.origin["file"] = Value::String(name.chars().take(200).collect());
    }
    if !skipped.is_empty() {
        parsed.origin["skipped"] = Value::from(skipped.iter().take(50).cloned().collect::<Vec<_>>());
    }
    let skill = skills::create(tx, scope, parsed.draft, "import", parsed.origin).await?;
    set(tx, scope, skill.id, &files).await?;
    Ok(skill)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::io::Write;

    const SKILL: &str = "---\nname: pdf-report\ndescription: Make a PDF report from a CSV\nlicense: MIT\n---\n\n\
                         1. Read references/format.md.\n2. Run scripts/report.py with the CSV.\n";

    fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in entries {
            if name.ends_with('/') {
                z.add_directory(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
            } else {
                z.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                z.write_all(data).unwrap();
            }
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn paths_stay_inside_references_and_scripts() {
        for ok in ["references/format.md", "scripts/report.py", "scripts/lib/util.py"] {
            assert!(valid_path(ok), "{ok}");
        }
        for bad in [
            "SKILL.md",
            "assets/logo.png",
            "references/",
            "references/../x",
            "/scripts/a.py",
            "scripts//a.py",
            "scripts/a b.py",
            &format!("references/{}", "a".repeat(90)),
        ] {
            assert!(!valid_path(bad), "{bad}");
        }
        assert_eq!(kind("scripts/report.py"), "script");
        assert_eq!(kind("references/format.md"), "reference");
    }

    #[test]
    fn reads_a_folder_at_the_root_or_in_one_top_folder() {
        for prefix in ["", "pdf-report/"] {
            let bytes = zip(&[
                (&format!("{prefix}SKILL.md"), SKILL.as_bytes()),
                (&format!("{prefix}references/"), b""),
                (
                    &format!("{prefix}references/format.md"),
                    b"# Format\nTwo columns.",
                ),
                (
                    &format!("{prefix}scripts/report.py"),
                    b"import sys\nprint(sys.argv[1:])\n",
                ),
                (&format!("{prefix}assets/logo.png"), b"\x89PNG\r\n\x1a\n\xff\xfe"),
                (&format!("{prefix}scripts/tool.bin"), b"\xff\xfe\x00"),
                ("__MACOSX/._SKILL.md", b"x"),
            ]);
            let f = read_archive(&bytes).unwrap();
            assert_eq!(f.parsed.draft.name, "pdf-report");
            assert_eq!(f.parsed.origin["license"], "MIT");
            let paths: Vec<&str> = f.files.iter().map(|x| x.path.as_str()).collect();
            assert_eq!(paths, vec!["references/format.md", "scripts/report.py"]);
            assert_eq!(f.skipped, vec!["assets/logo.png", "scripts/tool.bin"]);
        }
    }

    #[test]
    fn refuses_unsafe_or_oversized_archives() {
        let no_skill = zip(&[("references/a.md", b"x")]);
        assert!(read_archive(&no_skill).is_err());
        let two_tops = zip(&[("a/SKILL.md", SKILL.as_bytes()), ("b/SKILL.md", SKILL.as_bytes())]);
        assert!(read_archive(&two_tops).is_err());
        let escape = zip(&[("SKILL.md", SKILL.as_bytes()), ("../scripts/x.py", b"x")]);
        assert!(read_archive(&escape).is_err());
        let big = vec![b'a'; MAX_FILE + 1];
        let large = zip(&[("SKILL.md", SKILL.as_bytes()), ("references/big.md", &big)]);
        assert_eq!(read_archive(&large).unwrap_err().kind, ErrorKind::PayloadTooLarge);
        let many: Vec<(String, Vec<u8>)> = (0..=MAX_FILES)
            .map(|i| (format!("references/{i}.md"), b"x".to_vec()))
            .collect();
        let mut entries: Vec<(&str, &[u8])> = vec![("SKILL.md", SKILL.as_bytes())];
        entries.extend(many.iter().map(|(n, d)| (n.as_str(), d.as_slice())));
        assert!(read_archive(&zip(&entries)).is_err());
        let chunk = vec![b'a'; MAX_FILE];
        let names: Vec<String> = (0..9).map(|i| format!("references/{i}.md")).collect();
        let mut entries: Vec<(&str, &[u8])> = vec![("SKILL.md", SKILL.as_bytes())];
        entries.extend(names.iter().map(|n| (n.as_str(), chunk.as_slice())));
        assert_eq!(
            read_archive(&zip(&entries)).unwrap_err().kind,
            ErrorKind::PayloadTooLarge
        );
        assert!(read_archive(b"not a zip").is_err());
        let secret = zip(&[
            ("SKILL.md", SKILL.as_bytes()),
            (
                "scripts/a.py",
                b"KEY = 'sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789'",
            ),
        ]);
        assert!(read_archive(&secret).is_err());
    }

    #[test]
    fn exports_a_folder_that_reads_back_the_same() {
        let f = read_archive(&zip(&[
            ("SKILL.md", SKILL.as_bytes()),
            ("references/format.md", b"# Format"),
            ("scripts/report.py", b"print(1)\n"),
        ]))
        .unwrap();
        let skill = crate::skills::Skill {
            id: Uuid::nil(),
            name: f.parsed.draft.name.clone(),
            description: f.parsed.draft.description.clone(),
            instructions: f.parsed.draft.instructions.clone(),
            tools: Vec::new(),
            source: "import".into(),
            origin: f.parsed.origin.clone(),
            status: crate::skills::Status::Active,
            version: 1,
            created_at: time::OffsetDateTime::UNIX_EPOCH,
            updated_at: time::OffsetDateTime::UNIX_EPOCH,
            reviewed_at: None,
            changed_by: "user".into(),
            change_reason: None,
            restored_from: None,
            changed_at: time::OffsetDateTime::UNIX_EPOCH,
        };
        let bytes = export_archive(&skill, &f.files).unwrap();
        let names: Vec<String> = {
            let z = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
            z.file_names().map(|n| n.unwrap().to_string()).collect()
        };
        assert!(names.contains(&"pdf-report/SKILL.md".to_owned()), "{names:?}");
        let again = read_archive(&bytes).unwrap();
        assert_eq!(again.parsed.draft, f.parsed.draft);
        assert_eq!(again.files, f.files);
        assert!(again.skipped.is_empty());
    }

    #[test]
    fn scripts_run_by_their_extension() {
        assert_eq!(language("scripts/a.py"), Some(bragnan_sandbox::Language::Python));
        assert_eq!(language("scripts/a.mjs"), Some(bragnan_sandbox::Language::Node));
        assert_eq!(language("scripts/a.sh"), Some(bragnan_sandbox::Language::Bash));
        assert_eq!(language("scripts/a.rb"), None);
        assert_eq!(language("references/a.py"), None);
    }
}
