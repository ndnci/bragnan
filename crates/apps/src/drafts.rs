//! Apps written by the assistant (ADR-0032).
//!
//! A draft is an app in the making, owned by the person who asked for it: its manifest, its code
//! (a JavaScript or Python script with its tests in `tests.json`, or Rust sources `src/*.rs`), its
//! interface, migrations and texts, and sample tool outputs for screenshots (`preview.json`).
//! The caller runs builds (a script in the app runtime, Rust in the code sandbox); this module turns their output into a package, keeps the last build for the current revision only,
//! installs a draft for its author alone, and submits it to the registry this instance serves,
//! signed with the author's own publisher key, only when they ask and only once no line of it
//! looks like a secret.

use std::collections::BTreeMap;
use std::path::Path;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    answer_picture::{self, Answer},
    catalog::{self, Install},
    manifest::{self, Manifest},
    package::{self, Package},
    page,
    publish::{self, Check, Submission},
    review::{self, Review},
    runtime::Runtime,
    store::AppDb,
};

/// AAD purpose of publisher keys in the vault.
pub const PUBLISHER_KEY_PURPOSE: &str = "app.publisher_key";
/// Drafts one person may keep.
pub const MAX_DRAFTS: i64 = 20;
/// Files of a draft, and their total size.
pub const MAX_FILES: usize = 100;
pub const MAX_BYTES: usize = 1024 * 1024;
/// The module a build produces, the bridge the host adds, the sample outputs file.
pub const MODULE: &str = "app.wasm";
pub const BRIDGE: &str = "ui/bragnan-app.js";
pub const PREVIEW: &str = "preview.json";
/// Calls that test a script draft (JavaScript or Python), and what their answers must hold. Not packaged.
pub const TESTS: &str = "tests.json";
/// Most tests in `tests.json`.
pub const MAX_TESTS: usize = 50;
const BRIDGE_JS: &str = include_str!("../../../sdk/js/bragnan-app.js");
/// Screenshots one build takes.
pub const MAX_SCREENS: usize = 4;

/// Text files a draft may hold beside its Rust sources.
const TEXT_EXTENSIONS: &[&str] = &[
    "json", "html", "js", "mjs", "py", "css", "svg", "sql", "md", "txt",
];
const TEXT_NAMES: &[&str] = &["LICENSE", "NOTICE"];

fn bad(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::Validation, msg)
}

fn conflict(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::Conflict, msg)
}

/// The outcome of the last build of a draft.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildReport {
    /// The draft revision that was built.
    pub revision: i32,
    /// `passed` or `failed`.
    pub status: String,
    /// Where it ended: `manifest`, `compile`, `tests`, `module`, `package` or `done`.
    pub stage: String,
    /// The tests' output (its end).
    pub tests: Option<String>,
    /// Compiler or packaging messages (their end).
    pub log: Option<String>,
    /// The checks a registry runs on submissions, run on the built package.
    #[serde(default)]
    pub checks: Vec<Check>,
    /// Screenshots taken from `preview.json`, in the package.
    #[serde(default)]
    pub screenshots: Vec<String>,
    /// What was skipped, and why.
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

impl BuildReport {
    pub fn passed(&self) -> bool {
        self.status == "passed"
    }

    /// A failed build that stopped at `stage`.
    pub fn failed(revision: i32, stage: &str, log: impl Into<String>) -> Self {
        BuildReport {
            revision,
            status: "failed".into(),
            stage: stage.into(),
            tests: None,
            log: Some(log.into()),
            checks: Vec::new(),
            screenshots: Vec::new(),
            notes: Vec::new(),
            at: OffsetDateTime::now_utc(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Draft {
    pub id: Uuid,
    pub app_id: Option<String>,
    pub version: Option<String>,
    pub revision: i32,
    pub files: BTreeMap<String, String>,
    /// The last build, when it is of the current revision.
    pub build: Option<BuildReport>,
    /// Checksum of the package of the last successful build of this revision.
    pub checksum: Option<String>,
    pub submission_id: Option<Uuid>,
    /// The last security review, when it is of the current revision (ADR-0115).
    pub review: Option<Review>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

impl Draft {
    /// Name in the manifest (English, or the first one), when it parses.
    pub fn name(&self) -> Option<String> {
        let m = self.manifest().ok()?;
        Some(manifest::localized(&m.name, "en").to_string())
    }

    pub fn manifest(&self) -> Result<Manifest, String> {
        parse_manifest(&self.files)
    }

    /// Whether the current revision was built and passed.
    pub fn built(&self) -> bool {
        self.build.as_ref().is_some_and(BuildReport::passed) && self.checksum.is_some()
    }
}

pub(crate) fn parse_manifest(files: &BTreeMap<String, String>) -> Result<Manifest, String> {
    let text = files.get("manifest.json").ok_or("manifest.json is missing")?;
    // The build fills `module` and `screenshots`: check what will be packaged.
    let mut v: Value = serde_json::from_str(text).map_err(|e| format!("manifest.json is not JSON: {e}"))?;
    patch_manifest(&mut v, files.contains_key("src/lib.rs"), &[]);
    patch_page(&mut v, |path| files.get(path).map(String::as_str));
    let bytes = serde_json::to_vec(&v).map_err(|e| e.to_string())?;
    let m = Manifest::parse(&bytes).map_err(|e| e.to_string())?;
    m.check_license().map_err(|e| e.to_string())?;
    Ok(m)
}

/// What the build decides in the manifest: the module when there is code, the screenshots it took.
fn patch_manifest(v: &mut Value, has_code: bool, screenshots: &[String]) {
    if let Some(o) = v.as_object_mut() {
        if has_code {
            o.insert("module".into(), json!(MODULE));
        } else {
            o.remove("module");
        }
        if screenshots.is_empty() {
            o.remove("screenshots");
        } else {
            o.insert("screenshots".into(), json!(screenshots));
        }
    }
}

/// What the page asks of its APIs, read from the page itself: people accept it before they install.
fn patch_page<'a>(v: &mut Value, file: impl Fn(&str) -> Option<&'a str>) {
    let text = v["page"]["entry"].as_str().and_then(file);
    let connections = v.pointer_mut("/page/connections").and_then(Value::as_array_mut);
    if let (Some(text), Some(connections)) = (text, connections) {
        page::fill(connections, text);
    }
}

/// Whether a draft may hold this file: a Rust module `src/<name>.rs`, or a text file the package
/// may carry. The module, the bridge and screenshots are made by the build.
pub fn check_path(p: &str) -> Result<(), String> {
    if !manifest::valid_path(p) {
        return Err(format!("{p}: invalid path"));
    }
    if p == MODULE
        || p == BRIDGE
        || p == answer_picture::PAGE
        || p.starts_with("screenshots/")
        || p.starts_with("META/")
    {
        return Err(format!("{p} is made by the build; do not write it"));
    }
    if let Some(name) = p.strip_prefix("src/") {
        let stem = name.strip_suffix(".rs").unwrap_or("");
        let ok = !stem.is_empty()
            && stem.len() <= 40
            && stem
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            && !stem.starts_with(|c: char| c.is_ascii_digit());
        return if ok {
            Ok(())
        } else {
            Err(format!(
                "{p}: Rust sources are src/<name>.rs files, lower case, no folders"
            ))
        };
    }
    let name = p.rsplit('/').next().unwrap_or(p);
    let text = TEXT_NAMES.contains(&name)
        || name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| TEXT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()));
    if text {
        Ok(())
    } else {
        Err(format!(
            "{p}: drafts hold text files only ({}, LICENSE, NOTICE, src/*.rs)",
            TEXT_EXTENSIONS.join(", ")
        ))
    }
}

type Row = (
    Uuid,
    Option<String>,
    Option<String>,
    Value,
    i32,
    Option<Value>,
    Option<String>,
    Option<Uuid>,
    Option<Value>,
    OffsetDateTime,
    OffsetDateTime,
);

const COLUMNS: &str =
    "id, app_id, version, files, revision, build, checksum, submission_id, review, created_at, updated_at";

fn from_row(r: Row) -> Result<Draft, Error> {
    let (
        id,
        app_id,
        version,
        files,
        revision,
        build,
        checksum,
        submission_id,
        review,
        created_at,
        updated_at,
    ) = r;
    let build: Option<BuildReport> = build
        .map(serde_json::from_value)
        .transpose()
        .map_err(Error::internal)?;
    // A build of an older revision says nothing about this one.
    let current = build.filter(|b| b.revision == revision);
    let review: Option<Review> = review
        .map(serde_json::from_value)
        .transpose()
        .map_err(Error::internal)?;
    Ok(Draft {
        id,
        app_id,
        version,
        files: serde_json::from_value(files).map_err(Error::internal)?,
        revision,
        checksum: checksum.filter(|_| current.as_ref().is_some_and(BuildReport::passed)),
        build: current,
        submission_id,
        review: review.filter(|r| r.revision == revision).map(Review::now),
        created_at,
        updated_at,
    })
}

async fn load(tx: &mut Tx, id: Uuid) -> Result<Draft, Error> {
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM app_drafts WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    from_row(row)
}

/// The caller's drafts, last changed first.
pub async fn list(db: &Db, scope: Scope) -> Result<Vec<Draft>, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM app_drafts ORDER BY updated_at DESC"
    )))
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    rows.into_iter().map(from_row).collect()
}

/// What the manifest of a draft calls the app, for a text to its author.
pub(crate) async fn name(pool: &sqlx::PgPool, id: Uuid) -> Result<Option<manifest::Localized>, Error> {
    let manifest: Option<Option<String>> =
        sqlx::query_scalar("SELECT files ->> 'manifest.json' FROM app_drafts WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(db_err)?;
    Ok(manifest
        .flatten()
        .and_then(|m| serde_json::from_str::<Value>(&m).ok())
        .and_then(|m| serde_json::from_value(m["name"].clone()).ok()))
}

pub async fn get(db: &Db, scope: Scope, id: Uuid) -> Result<Draft, Error> {
    let mut tx = db.scoped(scope).await?;
    let d = load(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(d)
}

/// Creates a draft (`id` absent) or changes one: each path is written, or removed when its
/// content is `None`. Every change makes a new revision, which needs a new build.
pub async fn write(
    db: &Db,
    scope: Scope,
    id: Option<Uuid>,
    changes: BTreeMap<String, Option<String>>,
) -> Result<Draft, Error> {
    if changes.is_empty() {
        return Err(bad("Nothing to write."));
    }
    for p in changes.keys() {
        check_path(p).map_err(bad)?;
    }
    let mut tx = db.scoped(scope).await?;
    let (id, mut files, revision) = match id {
        Some(id) => {
            let d = load(&mut tx, id).await?;
            (id, d.files, d.revision + 1)
        }
        None => {
            let n: i64 = sqlx::query_scalar("SELECT count(*) FROM app_drafts")
                .fetch_one(&mut *tx)
                .await
                .map_err(db_err)?;
            if n >= MAX_DRAFTS {
                return Err(conflict(format!(
                    "You already have {MAX_DRAFTS} app drafts; delete one first."
                )));
            }
            (Uuid::now_v7(), BTreeMap::new(), 1)
        }
    };
    for (p, content) in changes {
        match content {
            Some(c) => {
                files.insert(p, c);
            }
            None => {
                files.remove(&p);
            }
        }
    }
    if files.len() > MAX_FILES {
        return Err(bad(format!("A draft holds at most {MAX_FILES} files.")));
    }
    if files.values().map(String::len).sum::<usize>() > MAX_BYTES {
        return Err(bad("A draft holds at most 1 MB of text."));
    }
    let m = parse_manifest(&files).ok();
    sqlx::query(
        "INSERT INTO app_drafts (id, tenant_id, user_id, app_id, version, files, revision)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (id) DO UPDATE SET app_id = $4, version = $5, files = $6, revision = $7, updated_at = now()",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(m.as_ref().map(|m| m.id.clone()))
    .bind(m.as_ref().map(|m| m.version.clone()))
    .bind(serde_json::to_value(&files).map_err(Error::internal)?)
    .bind(revision)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let d = load(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(d)
}

pub async fn remove(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let done = sqlx::query("DELETE FROM app_drafts WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    tx.commit().await.map_err(db_err)
}

/// The Rust sources to build: `src/lib.rs`, then the other modules (name, content).
pub fn sources(d: &Draft) -> Option<(String, Vec<(String, String)>)> {
    let lib = d.files.get("src/lib.rs")?.clone();
    let others = d
        .files
        .iter()
        .filter(|(p, _)| p.starts_with("src/") && p.as_str() != "src/lib.rs")
        .map(|(p, c)| (p.clone(), c.clone()))
        .collect();
    Some((lib, others))
}

/// One screenshot to take: its file name, look and size, and the tool outputs the interface gets.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub name: String,
    pub theme: String,
    pub locale: String,
    pub width: u32,
    pub height: u32,
    pub calls: serde_json::Map<String, Value>,
    /// An answer that uses the app, drawn in place of its interface.
    pub answer: Option<Answer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewFile {
    #[serde(default)]
    calls: serde_json::Map<String, Value>,
    #[serde(default)]
    screens: Vec<ScreenFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScreenFile {
    name: String,
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    locale: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    calls: serde_json::Map<String, Value>,
    #[serde(default)]
    answer: Option<Answer>,
}

/// The screenshots `preview.json` asks for (one light screen with its sample outputs when it
/// names none). Without `preview.json`, none.
pub fn screens(d: &Draft) -> Result<Vec<Screen>, String> {
    match d.files.get(PREVIEW) {
        Some(text) => read_screens(text, parse_manifest(&d.files).ok().as_ref()),
        // A page needs no sample: its picture is made by itself, in the language it is written in.
        None => Ok(parse_manifest(&d.files)
            .ok()
            .filter(|m| m.page.is_some())
            .map(|m| {
                let own = m.name.keys().find(|l| *l != "en").cloned();
                Screen {
                    name: "page".into(),
                    theme: "light".into(),
                    locale: own.unwrap_or_else(|| "en".into()),
                    width: 800,
                    height: 600,
                    calls: serde_json::Map::new(),
                    answer: None,
                }
            })
            .into_iter()
            .collect()),
    }
}

/// The screens of a `preview.json`, checked against the app's manifest when it can be read.
pub fn read_screens(text: &str, m: Option<&Manifest>) -> Result<Vec<Screen>, String> {
    let p: PreviewFile = serde_json::from_str(text).map_err(|e| format!("preview.json: {e}"))?;
    let list = if p.screens.is_empty() {
        vec![ScreenFile {
            name: "main".into(),
            theme: None,
            locale: None,
            width: None,
            height: None,
            calls: serde_json::Map::new(),
            answer: None,
        }]
    } else {
        p.screens
    };
    if list.len() > MAX_SCREENS {
        return Err(format!("preview.json: at most {MAX_SCREENS} screens"));
    }
    let mut out: Vec<Screen> = Vec::new();
    for s in list {
        let ok = !s.name.is_empty()
            && s.name.len() <= 40
            && s.name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !ok || out.iter().any(|o| o.name == s.name) {
            return Err(format!(
                "preview.json: screen names are unique, lower case letters, digits and dashes ({})",
                s.name
            ));
        }
        let theme = s.theme.unwrap_or_else(|| "light".into());
        if theme != "light" && theme != "dark" {
            return Err("preview.json: theme is light or dark".into());
        }
        if let Some(m) = m {
            match &s.answer {
                Some(a) => a.check(m).map_err(|e| format!("preview.json, {}: {e}", s.name))?,
                None if m.ui.is_none() && m.page.is_none() => {
                    return Err(format!(
                        "preview.json, {}: this app has no interface, so its screens are answers: give an \"answer\"",
                        s.name
                    ));
                }
                None => {}
            }
        }
        let mut calls = p.calls.clone();
        calls.extend(s.calls);
        out.push(Screen {
            name: s.name,
            theme,
            locale: s.locale.unwrap_or_else(|| "en".into()),
            width: s.width.unwrap_or(800).clamp(320, 1600),
            height: s.height.unwrap_or(600).clamp(240, 1200),
            calls,
            answer: s.answer,
        });
    }
    Ok(out)
}

/// The interface files of a draft (path → bytes) as the package will serve them, bridge included.
pub fn interface_files(d: &Draft) -> BTreeMap<String, Vec<u8>> {
    let mut out: BTreeMap<String, Vec<u8>> = d
        .files
        .iter()
        .filter(|(p, _)| packaged(p))
        .map(|(p, c)| (p.clone(), c.as_bytes().to_vec()))
        .collect();
    out.insert(BRIDGE.into(), BRIDGE_JS.as_bytes().to_vec());
    out
}

/// Whether a draft file goes into the package: not the sources, not the sample outputs.
fn packaged(p: &str) -> bool {
    !p.starts_with("src/") && p != PREVIEW && p != TESTS
}

/// One test of a script draft: a tool call, and what its answer must hold. The tests of a
/// draft run in order on one empty database, so a test sees what the ones before it stored.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptTest {
    /// What it checks, for the report.
    #[serde(default)]
    pub name: Option<String>,
    pub tool: String,
    #[serde(default)]
    pub args: Option<Value>,
    /// Texts the answer (its content as JSON text, or the error message) must contain.
    #[serde(default)]
    pub expect: Vec<String>,
    /// The call must fail: bad arguments or an error the tool throws.
    #[serde(default)]
    pub fails: bool,
}

/// The tests of a draft (`tests.json`): none when it has no such file.
pub fn script_tests(d: &Draft) -> Result<Vec<ScriptTest>, String> {
    let Some(text) = d.files.get(TESTS) else {
        return Ok(Vec::new());
    };
    let tests: Vec<ScriptTest> = serde_json::from_str(text).map_err(|e| format!("{TESTS}: {e}"))?;
    if tests.len() > MAX_TESTS {
        return Err(format!("{TESTS}: at most {MAX_TESTS} tests"));
    }
    Ok(tests)
}

/// The tools of a draft that no test calls; for a draft in Rust, whose tests are among its sources, all of them when it has
/// none. Nothing when its manifest or its tests cannot be read: the build says what is wrong with them.
pub fn untested(d: &Draft) -> Vec<String> {
    let manifest = d
        .files
        .get("manifest.json")
        .and_then(|m| serde_json::from_str::<Value>(m).ok());
    let tools: Vec<String> = manifest
        .as_ref()
        .and_then(|m| m["tools"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    if d.files.contains_key("src/lib.rs") {
        let some = d
            .files
            .iter()
            .any(|(p, t)| p.starts_with("src/") && t.contains("#[test]"));
        return if some { Vec::new() } else { tools };
    }
    let Ok(tests) = script_tests(d) else {
        return Vec::new();
    };
    tools
        .into_iter()
        .filter(|name| !tests.iter().any(|t| t.tool == *name))
        .collect()
}

/// The package of a build: the draft's files but sources and samples, the module, the bridge when
/// it has an interface, and the screenshots, with the manifest saying so. Unsigned.
pub fn assemble(
    d: &Draft,
    module: Option<&[u8]>,
    screenshots: &[(String, Vec<u8>)],
) -> Result<(Vec<u8>, Package), String> {
    let text = d.files.get("manifest.json").ok_or("manifest.json is missing")?;
    let mut v: Value = serde_json::from_str(text).map_err(|e| format!("manifest.json is not JSON: {e}"))?;
    let has_code = d.files.contains_key("src/lib.rs");
    if has_code != module.is_some() {
        return Err("the module was not built".into());
    }
    let shots: Vec<String> = screenshots.iter().map(|(n, _)| n.clone()).collect();
    patch_manifest(&mut v, has_code, &shots);
    patch_page(&mut v, |path| d.files.get(path).map(String::as_str));
    let mut files: BTreeMap<String, Vec<u8>> = d
        .files
        .iter()
        .filter(|(p, _)| packaged(p))
        .map(|(p, c)| (p.clone(), c.as_bytes().to_vec()))
        .collect();
    files.insert(
        "manifest.json".into(),
        serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?,
    );
    if let Some(m) = module {
        files.insert(MODULE.into(), m.to_vec());
    }
    if v.get("ui").is_some() {
        files.insert(BRIDGE.into(), BRIDGE_JS.as_bytes().to_vec());
    }
    for (name, png) in screenshots {
        files.insert(name.clone(), png.clone());
    }
    package::pack(files, None).map_err(|e| e.to_string())
}

/// Keeps a build's outcome, unless the draft changed while it ran (that build is then stale and
/// dropped: `false`).
pub async fn save_build(
    db: &Db,
    scope: Scope,
    id: Uuid,
    report: &BuildReport,
    package: Option<&[u8]>,
) -> Result<bool, Error> {
    let checksum = match package {
        Some(bytes) => Some(package::read(bytes)?.checksum),
        None => None,
    };
    let mut tx = db.scoped(scope).await?;
    let done = sqlx::query(
        "UPDATE app_drafts SET build = $2, package = $3, checksum = $4 WHERE id = $1 AND revision = $5",
    )
    .bind(id)
    .bind(serde_json::to_value(report).map_err(Error::internal)?)
    .bind(package)
    .bind(checksum)
    .bind(report.revision)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(done.rows_affected() == 1)
}

/// The package of the last successful build of the current revision.
pub async fn built_package(db: &Db, scope: Scope, id: Uuid) -> Result<(Draft, Vec<u8>), Error> {
    let mut tx = db.scoped(scope).await?;
    let d = load(&mut tx, id).await?;
    if !d.built() {
        return Err(conflict(
            "Build this draft first: its current version has not been built and tested.",
        ));
    }
    let bytes: Option<Vec<u8>> = sqlx::query_scalar("SELECT package FROM app_drafts WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let bytes = bytes.ok_or_else(|| conflict("Build this draft first."))?;
    Ok((d, bytes))
}

/// The version a draft is installed as: its own, marked as a draft of this revision
/// (`1.2.0` → `1.2.0-draft.7`), so each build installs as a new version.
pub fn draft_version(version: &str, revision: i32) -> Result<String, Error> {
    let mut v = semver::Version::parse(version).map_err(|e| bad(format!("version: {e}")))?;
    let pre = if v.pre.is_empty() {
        format!("draft.{revision}")
    } else {
        format!("{}.draft.{revision}", v.pre)
    };
    v.pre = semver::Prerelease::new(&pre).map_err(|e| bad(e.to_string()))?;
    v.build = semver::BuildMetadata::EMPTY;
    Ok(v.to_string())
}

/// Puts a draft under another license (SPDX): its manifest and the package it was built into, which
/// stays built, since nothing that runs changed.
pub async fn set_license(db: &Db, scope: Scope, id: Uuid, license: &str) -> Result<(), Error> {
    let license = bragnan_core::reference::license_expression(license)
        .ok_or_else(|| Error::field("license", "invalid_license"))?;
    let (d, bytes) = built_package(db, scope, id).await?;
    let current = d.manifest().map_err(bad)?.license;
    if current == license {
        return Ok(());
    }
    let relicensed = |raw: &[u8]| -> Result<Vec<u8>, Error> {
        let mut v: Value = serde_json::from_slice(raw).map_err(Error::internal)?;
        v["license"] = json!(license);
        serde_json::to_vec_pretty(&v).map_err(Error::internal)
    };
    let missing = || Error::new(ErrorKind::Internal, "manifest.json");
    let mut files = d.files.clone();
    let text = files.get_mut("manifest.json").ok_or_else(missing)?;
    *text = String::from_utf8(relicensed(text.as_bytes())?).map_err(Error::internal)?;
    let mut packed = package::read(&bytes)?.files;
    let raw = packed.get_mut("manifest.json").ok_or_else(missing)?;
    *raw = relicensed(raw)?;
    let (bytes, pkg) = package::pack(packed, None)?;
    let mut build = d.build.clone().ok_or_else(missing)?;
    build.revision = d.revision + 1;
    // What was reviewed is the same too, whatever the review says.
    let reviewed = d.review.clone().map(|r| Review {
        revision: d.revision + 1,
        ..r
    });
    let reviewed = reviewed
        .filter(|r| r.state != review::State::Running)
        .map(serde_json::to_value)
        .transpose()
        .map_err(Error::internal)?;
    let mut tx = db.scoped(scope).await?;
    let done = sqlx::query(
        "UPDATE app_drafts SET files = $2, revision = $3, build = $4, package = $5, checksum = $6, review = $8,
                updated_at = now()
         WHERE id = $1 AND revision = $7",
    )
    .bind(id)
    .bind(serde_json::to_value(&files).map_err(Error::internal)?)
    .bind(build.revision)
    .bind(serde_json::to_value(&build).map_err(Error::internal)?)
    .bind(bytes)
    .bind(pkg.checksum)
    .bind(d.revision)
    .bind(reviewed)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(conflict("The draft changed meanwhile. Look at it again."));
    }
    Ok(())
}

fn repack(
    files: &BTreeMap<String, Vec<u8>>,
    version: Option<&str>,
    key: Option<&str>,
) -> Result<(Vec<u8>, Package), Error> {
    let mut files = files.clone();
    if let Some(version) = version {
        let raw = files
            .get("manifest.json")
            .ok_or_else(|| Error::new(ErrorKind::Internal, "manifest.json"))?;
        let mut v: Value = serde_json::from_slice(raw).map_err(Error::internal)?;
        v["version"] = json!(version);
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec_pretty(&v).map_err(Error::internal)?,
        );
    }
    Ok(package::pack(files, key)?)
}

/// Installs the last build of a draft for its author only, as a private package
/// (`<version>-draft.<revision>`), replacing an earlier install of the same app. `accepted` is the
/// app's permission list, as the author confirmed it.
pub async fn install(
    db: &Db,
    scope: Scope,
    runtime: &Runtime,
    data_root: &Path,
    id: Uuid,
    accepted: &[String],
) -> Result<Install, Error> {
    let (d, bytes) = built_package(db, scope, id).await?;
    let built = package::read(&bytes)?;
    let version = draft_version(&built.manifest.version, d.revision)?;
    let (bytes, pkg) = repack(&built.files, Some(&version), None)?;
    if pkg.manifest.has_code() {
        runtime.load(&pkg)?;
    }
    let m = &pkg.manifest;
    let mut tx = db.scoped(scope).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_packages WHERE checksum = $1)")
        .bind(&pkg.checksum)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if !exists {
        sqlx::query(
            "INSERT INTO app_packages (checksum, app_id, version, manifest, signer, trusted, source, owner, bytes, size, added_by)
             VALUES ($1, $2, $3, $4, NULL, false, 'draft', $5, $6, $7, $5)",
        )
        .bind(&pkg.checksum)
        .bind(&m.id)
        .bind(&m.version)
        .bind(serde_json::to_value(m).map_err(Error::internal)?)
        .bind(scope.user_id)
        .bind(&bytes)
        .bind(bytes.len() as i64)
        .execute(&mut *tx)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(d) if d.is_unique_violation() => conflict(
                "Another package has this exact content or version; change the draft and build it again.",
            ),
            other => db_err(other),
        })?;
    }
    let current = catalog::installs(&mut tx)
        .await?
        .into_iter()
        .find(|i| i.app_id == m.id);
    tx.commit().await.map_err(db_err)?;

    let data = match &m.permissions.storage {
        Some(s) => Some(
            AppDb::new(
                data_root,
                &scope.tenant_id.to_string(),
                &scope.user_id.to_string(),
                &m.id,
                s.max_mb,
            )
            .map_err(|e| Error::new(ErrorKind::Unavailable, e))?,
        ),
        None => None,
    };
    let done = match current {
        Some(i) if i.checksum == pkg.checksum => i,
        Some(_) => catalog::switch_version(db, scope, &m.id, &pkg.checksum, accepted, data.as_ref()).await?,
        None => catalog::install(db, scope, &pkg.checksum, accepted, data.as_ref()).await?,
    };

    let mut tx = db.scoped(scope).await?;
    if let Some(p) = &m.page {
        page::keep_own(&mut tx, scope, &m.id, p).await?;
    }
    // Earlier draft builds nobody uses any more.
    sqlx::query(
        "DELETE FROM app_packages p WHERE p.source = 'draft' AND p.owner = $1 AND p.app_id = $2
           AND NOT EXISTS (SELECT 1 FROM app_installs i WHERE i.checksum = p.checksum OR i.previous_checksum = p.checksum)",
    )
    .bind(scope.user_id)
    .bind(&m.id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app"),
            target_id: Some(m.id.clone()),
            metadata: json!({"draft": id, "version": m.version, "checksum": pkg.checksum}),
            ..AuditEntry::new("app.draft_installed", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(done)
}

/// Lines of a draft that look like a credential (`path:line`): a draft holding one is never
/// signed or submitted. Apps get secrets from the people who install them (`permissions.secrets`).
pub fn secret_lines(d: &Draft) -> Vec<String> {
    secret_lines_in(&d.files)
}

/// [`secret_lines`] of any set of files (path → text): a draft about to leave Bragnan for GitHub.
pub fn secret_lines_in(files: &BTreeMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in files {
        if text.contains("-----BEGIN") && text.contains("PRIVATE KEY") {
            out.push(format!("{path}: a private key"));
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            if line_candidates(line).any(bragnan_core::redact::looks_like_secret) {
                out.push(format!("{path}:{}", n + 1));
            }
        }
    }
    out
}

/// What may hold a secret on a line of code or text: its quoted strings, and its long words. A
/// field named `password` or a sentence about an API key is not one; `"sk-…"` or
/// `"password: hunter22"` is.
fn line_candidates(line: &str) -> impl Iterator<Item = &str> {
    let quoted = line
        .split(['"', '\'', '`'])
        .enumerate()
        .filter(|(i, s)| i % 2 == 1 && !s.is_empty())
        .map(|(_, s)| s);
    let long = line.split_whitespace().filter(|w| w.len() >= 16);
    quoted.chain(long)
}

/// The caller's publisher key (public, base64), if they have one.
pub async fn publisher(db: &Db, scope: Scope) -> Result<Option<String>, Error> {
    let mut tx = db.scoped(scope).await?;
    let key = sqlx::query_scalar("SELECT public_key FROM app_publisher_keys")
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(key)
}

/// A stored publisher key: id, public key, then its sealed private half.
type KeyRow = (Uuid, String, i32, Vec<u8>, Vec<u8>);

/// The caller's publisher key pair, made on first use: (private key, PKCS#8 base64; public key).
pub async fn publisher_key(
    db: &Db,
    env: &Envelope,
    scope: Scope,
) -> Result<(Zeroizing<String>, String), Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<KeyRow> =
        sqlx::query_as("SELECT id, public_key, key_version, wrapped_dek, ciphertext FROM app_publisher_keys")
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    if let Some((id, public, version, wrapped_dek, ciphertext)) = row {
        tx.commit().await.map_err(db_err)?;
        let plain = env.open(
            scope.tenant_id,
            id,
            PUBLISHER_KEY_PURPOSE,
            &Sealed {
                key_version: version as u32,
                wrapped_dek,
                ciphertext,
            },
        )?;
        let key = String::from_utf8(plain.to_vec())
            .map_err(|_| Error::new(ErrorKind::Internal, "publisher key"))?;
        return Ok((Zeroizing::new(key), public));
    }
    let (private, public) = package::generate_key()?;
    let id = Uuid::now_v7();
    let sealed = env.seal(scope.tenant_id, id, PUBLISHER_KEY_PURPOSE, private.as_bytes())?;
    sqlx::query(
        "INSERT INTO app_publisher_keys (id, tenant_id, user_id, public_key, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&public)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("publisher_key"),
            target_id: Some(publish::fingerprint(&public)),
            metadata: json!({}),
            ..AuditEntry::new("app.publisher_key_created", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((private, public))
}

/// What may be published, before anything is signed: the build passed, nothing looks like a
/// secret, and the package has what a registry asks for.
async fn publishable(db: &Db, scope: Scope, id: Uuid) -> Result<(Draft, Package), Error> {
    let (d, bytes) = built_package(db, scope, id).await?;
    let leaks = secret_lines(&d);
    if !leaks.is_empty() {
        return Err(bad(format!(
            "These lines look like secrets, so the draft cannot be published: {}. Remove them; an app asks the people who install it for its secrets (permissions.secrets).",
            leaks.join(", ")
        )));
    }
    let pkg = package::read(&bytes)?;
    pkg.manifest
        .check_publishable()
        .map_err(|e| bad(format!("Not ready to publish: {e}.")))?;
    Ok((d, pkg))
}

/// The package of a draft signed with the caller's publisher key, to submit to another registry.
pub async fn signed_package(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<(Draft, Vec<u8>), Error> {
    let (d, pkg) = publishable(db, scope, id).await?;
    let (key, _) = publisher_key(db, env, scope).await?;
    let (bytes, _) = repack(&pkg.files, None, Some(&key))?;
    Ok((d, bytes))
}

/// Submits the last build of a draft to the registry this instance serves, signed with the
/// caller's publisher key. Callers ask the person first, every time.
pub async fn submit(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    runtime: &Runtime,
    id: Uuid,
    notes: &str,
    keep_personal: bool,
) -> Result<Submission, Error> {
    let (d, bytes) = signed_package(db, env, scope, id).await?;
    review::gate(&d, keep_personal)?;
    let s = publish::submit(db, scope, runtime, &bytes, notes).await?;
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE app_drafts SET submission_id = $2 WHERE id = $1")
        .bind(id)
        .bind(s.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("registry_submission"),
            target_id: Some(s.id.to_string()),
            metadata: json!({"draft": d.id, "app_id": s.app_id, "version": s.version, "checksum": s.checksum}),
            ..AuditEntry::new("app.draft_submitted", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn draft(files: &[(&str, &str)]) -> Draft {
        Draft {
            id: Uuid::nil(),
            app_id: None,
            version: None,
            revision: 3,
            files: files
                .iter()
                .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
                .collect(),
            build: None,
            checksum: None,
            submission_id: None,
            review: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    const MANIFEST: &str = r#"{
      "schema": 1, "id": "org.example.notes", "version": "0.1.0", "api": "^1",
      "name": {"en": "Notes"}, "description": {"en": "Short notes."},
      "author": {"name": "Someone", "url": "https://example.org"}, "license": "MIT",
      "permissions": {"storage": {"max_mb": 2}},
      "tools": [{"name": "add_note", "title": {"en": "Add a note"}, "description": "Adds a note.",
                 "parameters": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"], "additionalProperties": false},
                 "effect": "write"}],
      "ui": {"entry": "ui/index.html"},
      "screenshots": ["screenshots/old.png"]
    }"#;

    #[test]
    fn drafts_hold_sources_and_text_only() {
        assert!(check_path("src/lib.rs").is_ok());
        assert!(check_path("src/storage_v2.rs").is_ok());
        assert!(check_path("ui/index.html").is_ok());
        assert!(check_path("migrations/0001_notes.sql").is_ok());
        assert!(check_path("LICENSE").is_ok());
        assert!(check_path("preview.json").is_ok());
        for refused in [
            "src/deep/mod.rs",
            "src/Lib.rs",
            "src/1st.rs",
            "build.rs",
            "Cargo.toml",
            "app.wasm",
            "ui/bragnan-app.js",
            "screenshots/a.png",
            "icon.png",
            "../x.json",
            ".hidden.json",
        ] {
            assert!(check_path(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_tool_that_no_test_calls_is_named() {
        let with = |more: (&str, &str)| untested(&draft(&[("manifest.json", MANIFEST), more]));
        let all = ["add_note".to_owned()];
        assert_eq!(with(("app.js", "")), all);
        assert_eq!(with(("tests.json", r#"[{"tool": "other"}]"#)), all);
        assert!(with(("tests.json", r#"[{"tool": "add_note"}]"#)).is_empty());
        assert!(with(("tests.json", "not json")).is_empty(), "the build says so");
        assert_eq!(with(("src/lib.rs", "// code")), all);
        assert!(with(("src/lib.rs", "#[test]\nfn adds() {}")).is_empty());
    }

    #[test]
    fn the_build_decides_module_and_screenshots() {
        let d = draft(&[
            ("manifest.json", MANIFEST),
            ("src/lib.rs", "// code"),
            ("ui/index.html", "<p>notes</p>"),
            ("preview.json", "{}"),
            ("LICENSE", "MIT"),
        ]);
        let m = d.manifest().unwrap();
        assert_eq!(m.module.as_deref(), Some(MODULE));
        assert!(m.screenshots.is_empty());

        assert!(assemble(&d, None, &[]).is_err(), "code without a module");
        let wasm = b"\0asm\x01\0\0\0".to_vec();
        let shots = vec![("screenshots/main.png".to_string(), b"\x89PNG".to_vec())];
        let (_, pkg) = assemble(&d, Some(&wasm), &shots).unwrap();
        assert_eq!(pkg.manifest.screenshots, vec!["screenshots/main.png"]);
        assert!(pkg.files.contains_key(MODULE));
        assert!(pkg.files.contains_key(BRIDGE));
        assert!(!pkg.files.contains_key("src/lib.rs"));
        assert!(!pkg.files.contains_key(PREVIEW));
        assert_eq!(interface_files(&d).len(), 4); // manifest, page, licence, bridge
    }

    #[test]
    fn an_app_without_an_interface_shows_an_answer() {
        let manifest = include_str!("../../../examples/apps/shopping/manifest.json");
        let shown =
            |preview: &str| screens(&draft(&[("manifest.json", manifest), ("preview.json", preview)]));
        let s = shown(
            r#"{"screens": [{"name": "list", "answer":
                {"question": "Add bread", "tool": "add_items", "text": "Done."}}]}"#,
        )
        .unwrap();
        assert_eq!(s[0].answer.as_ref().unwrap().tool, "add_items");
        // Neither a screen without an answer, nor a tool the app does not have.
        assert!(shown("{}").unwrap_err().contains("answer"));
        assert!(
            shown(r#"{"screens": [{"name": "a", "answer": {"question": "?", "tool": "fly", "text": "."}}]}"#)
                .is_err()
        );
        assert!(check_path(answer_picture::PAGE).is_err());
    }

    #[test]
    fn previews_name_their_screens() {
        let d = draft(&[(
            "preview.json",
            r#"{"calls": {"list": [1]}, "screens": [{"name": "main"}, {"name": "dark", "theme": "dark", "calls": {"list": []}, "width": 99999}]}"#,
        )]);
        let s = screens(&d).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].calls["list"], json!([1]));
        assert_eq!(s[1].calls["list"], json!([]));
        assert_eq!(s[1].width, 1600);
        assert_eq!(s[1].theme, "dark");
        assert_eq!(
            screens(&draft(&[("preview.json", "{}")])).unwrap()[0].name,
            "main"
        );
        assert!(screens(&draft(&[])).unwrap().is_empty());
        assert!(screens(&draft(&[("preview.json", r#"{"screens": [{"name": "Main"}]}"#)])).is_err());
        assert!(screens(&draft(&[("preview.json", r#"{"other": 1}"#)])).is_err());
    }

    #[test]
    fn drafts_install_as_versions_of_their_revision() {
        assert_eq!(draft_version("1.2.0", 7).unwrap(), "1.2.0-draft.7");
        assert_eq!(
            draft_version("1.2.0-beta.1+x", 2).unwrap(),
            "1.2.0-beta.1.draft.2"
        );
        assert!(draft_version("one", 1).is_err());
    }

    #[test]
    fn secrets_are_found_by_line() {
        let d = draft(&[
            (
                "src/lib.rs",
                "fn a() {}\nconst KEY: &str = \"sk-proj-abcdefghijklmnop1234\";\n",
            ),
            (
                "src/auth.rs",
                "struct Login { password: String }\nlet p = \"password: hunter22\";",
            ),
            ("README.md", "Set your api key: in the app settings"),
        ]);
        assert_eq!(secret_lines(&d), vec!["src/auth.rs:2", "src/lib.rs:2"]);
    }
}
