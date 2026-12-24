// Sample text in other languages, on purpose. cspell:ignore meteo Météo
//! The app manifest (`manifest.json`): who made the app, what it may do, and what it adds.
//! [`Manifest::parse`] refuses anything the host would not run, with a message that says what to
//! fix.
//!
//! Schema 2 (ADR-0065) adds what a catalog needs: the package `kind`, up to three `categories`, a
//! `cover` image, a `changelog`, the Bragnan versions the package works with (`bragnan`), and a
//! `README.md` every package carries. Schema 1 packages stay readable and installable.

use std::collections::BTreeMap;

use bragnan_core::reference;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AppError;
use crate::page::Connection;

/// Version of the host API apps are written against. Apps declare a semver range (`"api": "^1"`).
pub const HOST_API: semver::Version = semver::Version::new(1, 0, 0);

/// Hard ceilings, whatever an app asks for.
pub const MAX_MEMORY_MB: u32 = 256;
pub const MAX_TIMEOUT_MS: u32 = 60_000;
pub const MAX_STORAGE_MB: u32 = 1024;
const MAX_TOOLS: usize = 32;
const MAX_HOSTS: usize = 16;
const MAX_SECRETS: usize = 8;
/// At most this many screenshots in a schema 2 package.
pub const MAX_SCREENSHOTS: usize = 10;
/// At most this many categories per package.
pub const MAX_CATEGORIES: usize = 3;
/// The description every schema 2 package carries at its root, shown on its catalog page.
pub const README: &str = "README.md";
/// What a skill package holds: the procedure, as a `SKILL.md` file.
pub const SKILL: &str = "SKILL.md";
/// The version of Bragnan this host is, checked against a package's `bragnan` range.
pub const BRAGNAN_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The categories a package may name. The interface translates them; a new one is added here, in
/// the catalogs of every language and in the registry contract (docs/architecture/registry-api.md).
pub const CATEGORIES: &[&str] = &[
    "productivity",
    "communication",
    "writing",
    "finance",
    "shopping",
    "health",
    "home",
    "travel",
    "learning",
    "media",
    "developer",
    "data",
    "utilities",
];

/// What a package adds: an app, or a skill (ADR-0088). The last kind is reserved so that catalogs and
/// packages can carry it without a new schema.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    App,
    Skill,
    Extension,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::App => "app",
            Kind::Skill => "skill",
            Kind::Extension => "extension",
        }
    }

    fn is_app(&self) -> bool {
        *self == Kind::App
    }
}

/// Text in several languages; `en` is required and used when the reader's language is missing.
pub type Localized = BTreeMap<String, String>;

pub fn localized<'a>(text: &'a Localized, lang: &str) -> &'a str {
    text.get(lang)
        .or_else(|| text.get("en"))
        .map(String::as_str)
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// 1 or 2.
    pub schema: u32,
    /// What the package adds (schema 2; `app` when absent).
    #[serde(default, skip_serializing_if = "Kind::is_app")]
    pub kind: Kind,
    /// Reverse-domain identifier, stable across versions: `org.example.weather`.
    pub id: String,
    pub version: String,
    /// Host API versions the app works with (semver requirement).
    pub api: String,
    /// Bragnan versions the package works with (semver requirement, schema 2): checked before an
    /// install or an update, so a package never lands on a Bragnan it was not made for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bragnan: Option<String>,
    /// Up to three of [`CATEGORIES`] (schema 2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    pub name: Localized,
    pub description: Localized,
    pub author: Author,
    /// SPDX identifier.
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Path of an SVG or PNG icon inside the package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub limits: Limits,
    /// The WebAssembly module: an app with tools has a module or a script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// The JavaScript file, run by the runtime the host carries (ADR-0046), instead of a module.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolManifest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<Ui>,
    /// A page made of an answer and its views, drawn by Bragnan itself (ADR-0139, schema 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<Page>,
    /// SQL files for the app's own SQLite database, applied in order and never edited once shipped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub migrations: Vec<String>,
    /// Screenshots of the app at work (required to publish to a registry; at most ten in schema 2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub screenshots: Vec<String>,
    /// A wide image shown at the top of the app's catalog page (schema 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// A Markdown file of the changes in each version, newest first (schema 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    /// The identifier this app had before (schema 2). Who has the app under that name is proposed
    /// this one as an update, with its data, its secrets and its settings: only between two
    /// packages signed by the same publisher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// What the app may reach. Everything is off unless listed; there is no way to ask for the main
/// database, the vault, memory or other apps.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    /// Hosts the app may call over HTTPS (`api.example.org`, or `*.example.org`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network: Vec<String>,
    /// A private SQLite database for the app's own data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
    /// Named secrets the user gives the app (an API key...). The app gets them through the broker
    /// at call time, never in its files or in the model's context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<SecretRequest>,
    /// May send notifications to the user who runs it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub notifications: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Storage {
    pub max_mb: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretRequest {
    /// `[a-z0-9_]{1,32}`.
    pub name: String,
    pub label: Localized,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    pub memory_mb: u32,
    pub timeout_ms: u32,
    /// WebAssembly fuel per call (about one unit per instruction).
    pub fuel: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_mb: 64,
            timeout_ms: 10_000,
            fuel: 2_000_000_000,
        }
    }
}

/// Ordered from least to most reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Read,
    Write,
    External,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Sensitive,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolManifest {
    /// `[a-z0-9_]{1,32}`; agents see it as `app_<last part of the id>_<name>` ([`Manifest::tool_name`]).
    pub name: String,
    pub title: Localized,
    /// Shown to the model: what the tool does and when to use it.
    pub description: String,
    /// JSON Schema (an object schema) of the arguments.
    pub parameters: Value,
    pub effect: Effect,
    /// The app may ask for more care than its effect implies, never less: anything acting outside
    /// is at least sensitive.
    #[serde(default = "low")]
    pub risk: Risk,
}

fn low() -> Risk {
    Risk::Low
}

impl ToolManifest {
    /// The risk the host applies.
    pub fn effective_risk(&self) -> Risk {
        match (self.effect, self.risk) {
            (Effect::External, Risk::Low) => Risk::Sensitive,
            (_, r) => r,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ui {
    /// HTML page inside the package, shown in a sandboxed frame.
    pub entry: String,
}

/// The page of an app that has no interface of its own: Markdown with the views of an answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    /// The Markdown file inside the package.
    pub entry: String,
    /// The APIs its views read and its buttons send to. Each person connects their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<Connection>,
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::Manifest(msg.into())
}

/// The running Bragnan's version.
pub fn bragnan_version() -> semver::Version {
    semver::Version::parse(BRAGNAN_VERSION).unwrap_or_else(|_| semver::Version::new(0, 0, 0))
}

fn is_name(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `org.example.weather`: 2 to 8 labels of `[a-z0-9-]`, no leading or trailing hyphen.
/// The part of an identifier the names of its tools carry.
fn short_name(id: &str) -> String {
    id.rsplit('.')
        .next()
        .unwrap_or_default()
        .replace('-', "_")
        .chars()
        .take(20)
        .collect()
}

pub fn valid_id(id: &str) -> bool {
    let labels: Vec<&str> = id.split('.').collect();
    id.len() <= 100
        && (2..=8).contains(&labels.len())
        && labels.iter().all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
}

/// A relative path inside the package: no `..`, no absolute path, no backslash.
pub fn valid_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 200
        && !p.starts_with('/')
        && !p.contains('\\')
        && p.split('/')
            .all(|s| !s.is_empty() && s != "." && s != ".." && !s.starts_with('.'))
}

/// `api.example.org` or `*.example.org`; no scheme, port, path, IP address or bare suffix.
pub fn valid_host(h: &str) -> bool {
    let name = h.strip_prefix("*.").unwrap_or(h);
    let labels: Vec<&str> = name.split('.').collect();
    labels.len() >= 2
        && name.len() <= 253
        && name.parse::<std::net::IpAddr>().is_err()
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
        && !labels
            .last()
            .is_some_and(|tld| tld.chars().all(|c| c.is_ascii_digit()))
}

/// Whether `host` is allowed by one of the `allowed` patterns.
pub fn host_allowed(allowed: &[String], host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    allowed.iter().any(|a| match a.strip_prefix("*.") {
        Some(suffix) => host.len() > suffix.len() + 1 && host.ends_with(&format!(".{suffix}")),
        None => *a == host,
    })
}

pub(crate) fn check_localized(field: &str, text: &Localized, max: usize) -> Result<(), AppError> {
    let en = text.get("en").map(|s| s.trim()).unwrap_or_default();
    if en.is_empty() {
        return Err(bad(format!("{field} needs an English (\"en\") text")));
    }
    for (lang, s) in text {
        if lang.len() > 8 || !lang.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
            return Err(bad(format!("{field}: \"{lang}\" is not a language code")));
        }
        if s.chars().count() > max {
            return Err(bad(format!("{field} ({lang}) is longer than {max} characters")));
        }
    }
    Ok(())
}

fn https_url(field: &str, url: &Option<String>) -> Result<(), AppError> {
    match url {
        Some(u) if !u.starts_with("https://") || u.len() > 300 => {
            Err(bad(format!("{field} must be an https:// link")))
        }
        _ => Ok(()),
    }
}

impl Manifest {
    /// Parses and checks a manifest against this host.
    pub fn parse(bytes: &[u8]) -> Result<Self, AppError> {
        let m: Manifest =
            serde_json::from_slice(bytes).map_err(|e| bad(format!("not a valid manifest: {e}")))?;
        m.check()?;
        Ok(m)
    }

    pub fn semver(&self) -> semver::Version {
        semver::Version::parse(&self.version).unwrap_or_else(|_| semver::Version::new(0, 0, 0))
    }

    /// `weather` for `org.example.weather`: names the app's tools for agents.
    pub fn short_name(&self) -> String {
        short_name(&self.id)
    }

    /// The name agents see for one of the app's tools (at most 57 characters).
    pub fn tool_name(&self, tool: &str) -> String {
        format!("app_{}_{tool}", self.short_name())
    }

    /// Whether the app runs code: a WebAssembly module or a script.
    pub fn has_code(&self) -> bool {
        self.module.is_some() || self.script.is_some()
    }

    /// Whether the app is written in Python (ADR-0049): its script is a `.py` file.
    pub fn is_python(&self) -> bool {
        self.script.as_deref().is_some_and(|s| s.ends_with(".py"))
    }

    /// Every path the manifest points at, which the package must contain.
    pub fn referenced_files(&self) -> Vec<&str> {
        let mut files: Vec<&str> = Vec::new();
        files.extend(self.icon.as_deref());
        files.extend(self.module.as_deref());
        files.extend(self.script.as_deref());
        files.extend(self.ui.as_ref().map(|u| u.entry.as_str()));
        files.extend(self.page.as_ref().map(|p| p.entry.as_str()));
        files.extend(self.migrations.iter().map(String::as_str));
        files.extend(self.screenshots.iter().map(String::as_str));
        files.extend(self.cover.as_deref());
        files.extend(self.changelog.as_deref());
        if self.schema >= 2 {
            files.push(README);
        }
        if self.kind == Kind::Skill {
            files.push(SKILL);
        }
        files
    }

    /// Whether this Bragnan may install the package: its kind, and the Bragnan versions it was made
    /// for. Checked before an install or an update, not when reading, so a catalog can still show
    /// why a package does not fit.
    pub fn compatible(&self) -> Result<(), AppError> {
        self.compatible_with(&bragnan_version())
    }

    pub fn compatible_with(&self, bragnan: &semver::Version) -> Result<(), AppError> {
        if self.kind != Kind::App {
            return Err(AppError::Incompatible(format!(
                "{} packages are not installed as apps",
                self.kind.as_str()
            )));
        }
        self.made_for(bragnan)
    }

    /// Whether this Bragnan may install the package as a skill (ADR-0088).
    pub fn compatible_skill(&self) -> Result<(), AppError> {
        if self.kind != Kind::Skill {
            return Err(AppError::Incompatible("this package is not a skill".into()));
        }
        self.made_for(&bragnan_version())
    }

    fn made_for(&self, bragnan: &semver::Version) -> Result<(), AppError> {
        if let Some(range) = &self.bragnan {
            let req = semver::VersionReq::parse(range)
                .map_err(|_| bad(format!("\"bragnan\" {range} is not a version requirement")))?;
            // Pre-releases of a version count as that version.
            let mut v = bragnan.clone();
            v.pre = semver::Prerelease::EMPTY;
            if !req.matches(&v) {
                return Err(AppError::Incompatible(format!(
                    "the {} works with Bragnan {range}, this instance runs {bragnan}",
                    self.kind.as_str()
                )));
            }
        }
        Ok(())
    }

    pub fn check(&self) -> Result<(), AppError> {
        if !(1..=2).contains(&self.schema) {
            return Err(bad("\"schema\" must be 1 or 2"));
        }
        self.check_catalog_fields()?;
        if !valid_id(&self.id) {
            return Err(bad(
                "\"id\" must look like org.example.app (lowercase letters, digits and hyphens)",
            ));
        }
        semver::Version::parse(&self.version)
            .map_err(|_| bad(format!("\"version\" {} is not a semantic version", self.version)))?;
        let api = semver::VersionReq::parse(&self.api)
            .map_err(|_| bad(format!("\"api\" {} is not a version requirement", self.api)))?;
        if !api.matches(&HOST_API) {
            return Err(AppError::Incompatible(format!(
                "the app needs host API {}, this instance offers {HOST_API}",
                self.api
            )));
        }
        check_localized("name", &self.name, 60)?;
        check_localized("description", &self.description, 500)?;
        if self.author.name.trim().is_empty() || self.author.name.len() > 100 {
            return Err(bad("\"author.name\" is required"));
        }
        https_url("author.url", &self.author.url)?;
        https_url("homepage", &self.homepage)?;
        if self.license.trim().is_empty()
            || self.license.len() > 100
            || !self
                .license
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " .-+()".contains(c))
        {
            return Err(bad("\"license\" must be an SPDX identifier, such as Apache-2.0"));
        }
        for p in self.referenced_files() {
            if !valid_path(p) {
                return Err(bad(format!("\"{p}\" is not a valid path inside the package")));
            }
        }
        if let Some(icon) = &self.icon
            && !(icon.ends_with(".svg") || icon.ends_with(".png"))
        {
            return Err(bad("the icon must be an .svg or .png file"));
        }
        if let Some(ui) = &self.ui
            && !ui.entry.ends_with(".html")
        {
            return Err(bad("\"ui.entry\" must be an .html file"));
        }
        if let Some(page) = &self.page {
            if !page.entry.ends_with(".md") || page.entry == README {
                return Err(bad("\"page.entry\" must be a .md file of its own"));
            }
            if self.ui.is_some() {
                return Err(bad("an app has a \"ui\" or a \"page\", not both"));
            }
            crate::page::check(&page.connections)?;
        }
        if let Some(m) = &self.module
            && !m.ends_with(".wasm")
        {
            return Err(bad("\"module\" must be a .wasm file"));
        }
        if let Some(s) = &self.script
            && !(s.ends_with(".js") || s.ends_with(".py"))
        {
            return Err(bad("\"script\" must be a .js or a .py file"));
        }
        if self.module.is_some() && self.script.is_some() {
            return Err(bad("an app has a \"module\" or a \"script\", not both"));
        }
        for s in &self.screenshots {
            if !(s.ends_with(".png") || s.ends_with(".jpg") || s.ends_with(".webp")) {
                return Err(bad(format!("screenshot {s} must be .png, .jpg or .webp")));
            }
        }
        for m in &self.migrations {
            if !m.ends_with(".sql") {
                return Err(bad(format!("migration {m} must be an .sql file")));
            }
        }
        if !self.migrations.is_empty() && self.permissions.storage.is_none() {
            return Err(bad("migrations need the \"storage\" permission"));
        }
        if self.kind == Kind::Skill {
            self.check_skill()?;
        }
        self.check_permissions()?;
        self.check_limits()?;
        self.check_tools()
    }

    /// A skill is text and scripts for the sandbox: it has no code the host runs, no tool, no data
    /// and no permission of its own.
    fn check_skill(&self) -> Result<(), AppError> {
        let set = [
            ("module", self.module.is_some()),
            ("script", self.script.is_some()),
            ("ui", self.ui.is_some()),
            ("page", self.page.is_some()),
            ("tools", !self.tools.is_empty()),
            ("migrations", !self.migrations.is_empty()),
            ("permissions", !self.permission_list().is_empty()),
            ("replaces", self.replaces.is_some()),
        ];
        match set.iter().find(|(_, set)| *set) {
            Some((field, _)) => Err(bad(format!("a skill has no \"{field}\""))),
            None => Ok(()),
        }
    }

    /// The schema 2 fields: absent from schema 1, required or bounded in schema 2.
    fn check_catalog_fields(&self) -> Result<(), AppError> {
        if self.schema == 1 {
            let v2 = [
                ("kind", self.kind != Kind::App),
                ("bragnan", self.bragnan.is_some()),
                ("categories", !self.categories.is_empty()),
                ("cover", self.cover.is_some()),
                ("changelog", self.changelog.is_some()),
                ("replaces", self.replaces.is_some()),
                ("page", self.page.is_some()),
            ];
            if let Some((field, _)) = v2.iter().find(|(_, set)| *set) {
                return Err(bad(format!("\"{field}\" needs \"schema\": 2")));
            }
            return Ok(());
        }
        let range = self.bragnan.as_deref().ok_or_else(|| {
            bad("\"bragnan\" is required: the Bragnan versions the app works with, such as \">=0.2\"")
        })?;
        semver::VersionReq::parse(range)
            .map_err(|_| bad(format!("\"bragnan\" {range} is not a version requirement")))?;
        if let Some(old) = &self.replaces {
            if !valid_id(old) || *old == self.id {
                return Err(bad("\"replaces\" is the other identifier this app had before"));
            }
            // Permissions and automations name the tools, and the tools carry the last part.
            if short_name(old) != self.short_name() {
                return Err(bad(
                    "\"replaces\": the last part of the identifier stays the same, so that the tools keep their names",
                ));
            }
        }
        if self.categories.len() > MAX_CATEGORIES {
            return Err(bad(format!("at most {MAX_CATEGORIES} categories")));
        }
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.categories {
            if !CATEGORIES.contains(&c.as_str()) || !seen.insert(c) {
                return Err(bad(format!(
                    "category \"{c}\" is unknown or repeated (one of: {})",
                    CATEGORIES.join(", ")
                )));
            }
        }
        if self.screenshots.len() > MAX_SCREENSHOTS {
            return Err(bad(format!("at most {MAX_SCREENSHOTS} screenshots")));
        }
        if let Some(c) = &self.cover
            && !(c.ends_with(".png") || c.ends_with(".jpg") || c.ends_with(".webp"))
        {
            return Err(bad("the cover must be a .png, .jpg or .webp file"));
        }
        if let Some(c) = &self.changelog
            && !c.ends_with(".md")
        {
            return Err(bad("the changelog must be a .md file"));
        }
        Ok(())
    }

    fn check_permissions(&self) -> Result<(), AppError> {
        let p = &self.permissions;
        if p.network.len() > MAX_HOSTS {
            return Err(bad(format!("at most {MAX_HOSTS} network hosts")));
        }
        for h in &p.network {
            if !valid_host(h) {
                return Err(bad(format!(
                    "network host \"{h}\" must be a domain name such as api.example.org"
                )));
            }
        }
        if let Some(s) = &p.storage
            && !(1..=MAX_STORAGE_MB).contains(&s.max_mb)
        {
            return Err(bad(format!(
                "storage.max_mb must be between 1 and {MAX_STORAGE_MB}"
            )));
        }
        if p.secrets.len() > MAX_SECRETS {
            return Err(bad(format!("at most {MAX_SECRETS} secrets")));
        }
        let mut seen = std::collections::BTreeSet::new();
        for s in &p.secrets {
            if !is_name(&s.name, 32) || !seen.insert(&s.name) {
                return Err(bad(format!("secret name \"{}\" is invalid or repeated", s.name)));
            }
            check_localized(&format!("secret {} label", s.name), &s.label, 80)?;
        }
        if !p.secrets.is_empty() && p.network.is_empty() {
            return Err(bad("secrets are only useful with network hosts to send them to"));
        }
        Ok(())
    }

    fn check_limits(&self) -> Result<(), AppError> {
        let l = &self.limits;
        if !(1..=MAX_MEMORY_MB).contains(&l.memory_mb) {
            return Err(bad(format!(
                "limits.memory_mb must be between 1 and {MAX_MEMORY_MB}"
            )));
        }
        if !(100..=MAX_TIMEOUT_MS).contains(&l.timeout_ms) {
            return Err(bad(format!(
                "limits.timeout_ms must be between 100 and {MAX_TIMEOUT_MS}"
            )));
        }
        if !(1_000_000..=50_000_000_000).contains(&l.fuel) {
            return Err(bad("limits.fuel must be between 1e6 and 5e10"));
        }
        Ok(())
    }

    fn check_tools(&self) -> Result<(), AppError> {
        if self.tools.len() > MAX_TOOLS {
            return Err(bad(format!("at most {MAX_TOOLS} tools")));
        }
        if !self.tools.is_empty() && !self.has_code() {
            return Err(bad("tools need a \"module\" or a \"script\""));
        }
        let mut seen = std::collections::BTreeSet::new();
        for t in &self.tools {
            if !is_name(&t.name, 32) || !seen.insert(&t.name) {
                return Err(bad(format!("tool name \"{}\" is invalid or repeated", t.name)));
            }
            // Same words the agent's registry refuses: no tool can touch permissions.
            let full = self.tool_name(&t.name);
            if ["policy", "permission", "approval", "grant", "halt"]
                .iter()
                .any(|w| full.contains(w))
            {
                return Err(bad(format!("tool name \"{}\" is reserved", t.name)));
            }
            check_localized(&format!("tool {} title", t.name), &t.title, 60)?;
            if t.description.trim().is_empty() || t.description.len() > 1000 {
                return Err(bad(format!(
                    "tool {} needs a description (up to 1000 characters)",
                    t.name
                )));
            }
            if t.parameters.get("type") != Some(&Value::String("object".into()))
                || jsonschema::validator_for(&t.parameters).is_err()
            {
                return Err(bad(format!(
                    "tool {} parameters must be an object JSON Schema",
                    t.name
                )));
            }
            if serde_json::to_vec(&t.parameters).map_or(0, |v| v.len()) > 16 * 1024 {
                return Err(bad(format!("tool {} parameters schema is too large", t.name)));
            }
            if t.effect == Effect::External && self.permissions.network.is_empty() {
                return Err(bad(format!(
                    "tool {} acts outside but the app has no network permission",
                    t.name
                )));
            }
        }
        Ok(())
    }

    /// A package that is made or published names licenses that exist (SPDX). Reading one that
    /// someone already has does not ask for it: what is installed keeps working.
    pub fn check_license(&self) -> Result<(), AppError> {
        match reference::license_expression(&self.license) {
            Some(_) => Ok(()),
            None => Err(bad(format!(
                "\"license\" {} is not in the SPDX list (https://spdx.org/licenses/): name one or several, such as MIT or \"MIT OR Apache-2.0\"",
                self.license
            ))),
        }
    }

    /// Extra rules for publishing to a registry: a license that exists, screenshots and a homepage
    /// or author link. A skill has nothing to take a picture of, and its whole text is on its page.
    pub fn check_publishable(&self) -> Result<(), AppError> {
        self.check_license()?;
        if self.kind == Kind::Skill {
            return Ok(());
        }
        if self.screenshots.is_empty() {
            return Err(bad("publishing needs at least one screenshot of the app at work"));
        }
        if self.homepage.is_none() && self.author.url.is_none() {
            return Err(bad("publishing needs a homepage or an author link"));
        }
        Ok(())
    }

    /// Extra rules for a public catalog (ADR-0065): schema 2, at least one category, on top of
    /// [`Self::check_publishable`].
    pub fn check_catalog(&self) -> Result<(), AppError> {
        if self.schema < 2 {
            return Err(bad(
                "publishing to the catalog needs \"schema\": 2, with a README.md and the Bragnan versions the app works with",
            ));
        }
        if self.categories.is_empty() {
            return Err(bad("publishing to the catalog needs at least one category"));
        }
        if let Some(page) = &self.page {
            crate::page::check_public(&page.connections)?;
        }
        self.check_publishable()
    }

    /// Everything the app may do, as stable strings the user confirms: `network:<host>`,
    /// `storage:<MB>`, `secret:<name>`, `notifications`, `tool:<name>:<write|external>`, and for each
    /// API of its page `api_read:<name>:<what>` and `api_send:<name>:<what>`.
    pub fn permission_list(&self) -> Vec<String> {
        let p = &self.permissions;
        let mut out: Vec<String> = p.network.iter().map(|h| format!("network:{h}")).collect();
        out.extend(p.storage.as_ref().map(|s| format!("storage:{}", s.max_mb)));
        out.extend(p.secrets.iter().map(|s| format!("secret:{}", s.name)));
        if p.notifications {
            out.push("notifications".into());
        }
        for t in &self.tools {
            match t.effect {
                Effect::Read => {}
                Effect::Write => out.push(format!("tool:{}:write", t.name)),
                Effect::External => out.push(format!("tool:{}:external", t.name)),
            }
        }
        for c in self.page.iter().flat_map(|p| &p.connections) {
            out.extend(c.reads.iter().map(|asks| format!("api_read:{}:{asks}", c.name)));
            out.extend(c.sends.iter().map(|asks| format!("api_send:{}:{asks}", c.name)));
        }
        out
    }

    /// What `self` may do that `previous` could not: confirmed again before an update or a
    /// rollback. Smaller storage is not new.
    pub fn new_permissions(&self, previous: &Manifest) -> Vec<String> {
        let before = previous.permission_list();
        let old_mb = previous.permissions.storage.as_ref().map_or(0, |s| s.max_mb);
        self.permission_list()
            .into_iter()
            .filter(|p| !before.contains(p))
            .filter(|p| match p.strip_prefix("storage:") {
                Some(mb) => mb.parse::<u32>().unwrap_or(u32::MAX) > old_mb,
                None => true,
            })
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use serde_json::json;

    use super::*;

    pub fn sample() -> Value {
        json!({
            "schema": 1,
            "id": "org.example.weather",
            "version": "1.2.0",
            "api": "^1",
            "name": {"en": "Weather", "fr": "Météo"},
            "description": {"en": "Forecasts for your places."},
            "author": {"name": "Example", "url": "https://example.org"},
            "license": "Apache-2.0",
            "icon": "icon.svg",
            "permissions": {
                "network": ["api.open-meteo.com"],
                "storage": {"max_mb": 5}
            },
            "module": "app.wasm",
            "tools": [{
                "name": "forecast",
                "title": {"en": "Forecast"},
                "description": "Weather forecast for a place.",
                "parameters": {"type": "object", "properties": {"place": {"type": "string"}}, "required": ["place"]},
                "effect": "read"
            }],
            "migrations": ["migrations/0001_places.sql"],
            "screenshots": ["screenshots/forecast.png"]
        })
    }

    /// The same app in schema 2: a kind, categories, a cover, a changelog and its Bragnan range.
    pub fn sample_v2() -> Value {
        let mut v = sample();
        v["schema"] = json!(2);
        v["kind"] = json!("app");
        v["bragnan"] = json!(">=0.1");
        v["categories"] = json!(["travel", "utilities"]);
        v["cover"] = json!("cover.png");
        v["changelog"] = json!("CHANGELOG.md");
        v
    }

    fn parse(v: Value) -> Result<Manifest, AppError> {
        Manifest::parse(&serde_json::to_vec(&v).unwrap())
    }

    #[test]
    fn a_license_is_one_of_the_spdx_list() {
        let with = |l: &str| {
            let mut v = sample();
            v["license"] = json!(l);
            parse(v).unwrap()
        };
        for l in ["MIT", "MIT OR Apache-2.0", "CC-BY-NC-4.0"] {
            with(l).check_license().unwrap();
        }
        // Read, so that what is installed keeps working, but neither made nor published.
        let m = with("whatever");
        assert!(m.check_license().unwrap_err().to_string().contains("SPDX"));
        assert!(m.check_publishable().is_err());
    }

    #[test]
    fn a_complete_manifest_is_accepted() {
        let m = parse(sample()).unwrap();
        assert_eq!(localized(&m.name, "fr"), "Météo");
        assert_eq!(localized(&m.name, "de"), "Weather");
        assert_eq!(m.limits, Limits::default());
        assert!(m.check_publishable().is_ok());
        assert_eq!(m.referenced_files().len(), 4);
        assert_eq!(m.tool_name("forecast"), "app_weather_forecast");
    }

    fn rejects(edit: impl FnOnce(&mut Value), needle: &str) {
        let mut v = sample();
        edit(&mut v);
        let err = parse(v).unwrap_err().to_string();
        assert!(err.contains(needle), "{err} should mention {needle}");
    }

    #[test]
    fn invalid_manifests_say_what_to_fix() {
        rejects(|v| v["id"] = json!("Weather"), "\"id\"");
        rejects(|v| v["version"] = json!("1.2"), "semantic version");
        rejects(|v| v["api"] = json!("^2"), "host API");
        rejects(|v| v["name"] = json!({"fr": "Météo"}), "English");
        rejects(|v| v["icon"] = json!("../icon.svg"), "valid path");
        rejects(|v| v["module"] = json!("/abs/app.wasm"), "valid path");
        rejects(
            |v| v["permissions"]["network"] = json!(["http://x.org"]),
            "domain name",
        );
        rejects(
            |v| v["permissions"]["network"] = json!(["10.0.0.1"]),
            "domain name",
        );
        rejects(|v| v["permissions"]["network"] = json!(["*.com"]), "domain name");
        rejects(|v| v["permissions"]["vault"] = json!(true), "unknown field");
        rejects(|v| v["limits"] = json!({"memory_mb": 4096}), "memory_mb");
        rejects(|v| v["tools"][0]["name"] = json!("grant_access"), "reserved");
        rejects(|v| v["id"] = json!("org.example.policy-tools"), "reserved");
        rejects(
            |v| v["tools"][0]["parameters"] = json!({"type": "string"}),
            "object JSON Schema",
        );
        rejects(
            |v| {
                v["tools"][0]["effect"] = json!("external");
                v["permissions"]["network"] = json!([]);
            },
            "no network permission",
        );
        rejects(
            |v| {
                v["permissions"].as_object_mut().unwrap().remove("storage");
            },
            "storage",
        );
        rejects(|v| v["author"]["url"] = json!("http://example.org"), "https");
        rejects(|v| v["script"] = json!("app.js"), "not both");
        rejects(
            |v| {
                v.as_object_mut().unwrap().remove("module");
                v["script"] = json!("app.ts");
            },
            ".js or a .py file",
        );
        rejects(
            |v| {
                v.as_object_mut().unwrap().remove("module");
            },
            "\"script\"",
        );
    }

    #[test]
    fn a_script_takes_the_place_of_the_module() {
        let mut v = sample();
        v.as_object_mut().unwrap().remove("module");
        v["script"] = json!("app.js");
        let m = parse(v).unwrap();
        assert!(m.has_code());
        assert!(m.referenced_files().contains(&"app.js"));
    }

    #[test]
    fn external_tools_are_at_least_sensitive() {
        let mut v = sample();
        v["tools"][0]["effect"] = json!("external");
        let m = parse(v).unwrap();
        assert_eq!(m.tools[0].effective_risk(), Risk::Sensitive);
    }

    #[test]
    fn hosts_match_exactly_or_by_subdomain() {
        let allowed = vec!["api.example.org".to_string(), "*.cdn.example.org".to_string()];
        assert!(host_allowed(&allowed, "api.example.org"));
        assert!(host_allowed(&allowed, "API.example.org"));
        assert!(host_allowed(&allowed, "eu.cdn.example.org"));
        assert!(!host_allowed(&allowed, "cdn.example.org"));
        assert!(!host_allowed(&allowed, "evil.org"));
        assert!(!host_allowed(&allowed, "api.example.org.evil.org"));
        assert!(!host_allowed(&allowed, "xcdn.example.org"));
    }

    #[test]
    fn new_permissions_are_listed_for_confirmation() {
        let old = parse(sample()).unwrap();
        let mut v = sample();
        v["version"] = json!("1.3.0");
        v["permissions"]["network"] = json!(["api.open-meteo.com", "geo.example.org"]);
        v["permissions"]["notifications"] = json!(true);
        v["tools"][0]["effect"] = json!("write");
        let new = parse(v).unwrap();
        assert_eq!(
            new.new_permissions(&old),
            vec!["network:geo.example.org", "notifications", "tool:forecast:write"]
        );
        assert!(old.new_permissions(&old).is_empty());
        assert!(
            old.new_permissions(&new).is_empty(),
            "fewer permissions need no confirmation"
        );
        assert_eq!(
            old.permission_list(),
            vec!["network:api.open-meteo.com", "storage:5"]
        );
    }

    #[test]
    fn publishing_needs_screenshots() {
        let mut v = sample();
        v.as_object_mut().unwrap().remove("screenshots");
        assert!(parse(v).unwrap().check_publishable().is_err());
    }

    #[test]
    fn schema_2_describes_the_app_for_a_catalog() {
        let m = parse(sample_v2()).unwrap();
        assert_eq!(m.kind, Kind::App);
        assert_eq!(m.categories, ["travel", "utilities"]);
        let files = m.referenced_files();
        for f in ["cover.png", "CHANGELOG.md", README] {
            assert!(files.contains(&f), "{f}");
        }
        assert!(m.check_catalog().is_ok());
        assert!(m.compatible().is_ok());
        // Stored as JSON and read back the same way.
        let again: Manifest = serde_json::from_value(serde_json::to_value(&m).unwrap()).unwrap();
        assert_eq!(again, m);
    }

    #[test]
    fn schema_1_stays_readable_without_the_new_fields() {
        let m = parse(sample()).unwrap();
        assert_eq!(m.kind, Kind::App);
        assert!(!m.referenced_files().contains(&README));
        assert!(m.compatible().is_ok(), "no range: any Bragnan");
        assert!(m.check_catalog().unwrap_err().to_string().contains("schema"));
        let json = serde_json::to_value(&m).unwrap();
        assert!(json.get("kind").is_none() && json.get("categories").is_none());
        rejects(|v| v["categories"] = json!(["travel"]), "needs \"schema\": 2");
        rejects(|v| v["kind"] = json!("skill"), "needs \"schema\": 2");
    }

    fn rejects_v2(edit: impl FnOnce(&mut Value), needle: &str) {
        let mut v = sample_v2();
        edit(&mut v);
        let err = parse(v).unwrap_err().to_string();
        assert!(err.contains(needle), "{err} should mention {needle}");
    }

    #[test]
    fn schema_2_fields_are_checked() {
        rejects_v2(|v| v["categories"] = json!(["a", "b", "c", "d"]), "at most 3");
        rejects_v2(|v| v["categories"] = json!(["games"]), "unknown");
        rejects_v2(|v| v["categories"] = json!(["data", "data"]), "repeated");
        rejects_v2(
            |v| {
                v.as_object_mut().unwrap().remove("bragnan");
            },
            "\"bragnan\" is required",
        );
        rejects_v2(|v| v["bragnan"] = json!("soon"), "version requirement");
        rejects_v2(|v| v["kind"] = json!("theme"), "unknown variant");
        rejects_v2(|v| v["cover"] = json!("cover.gif"), "cover");
        rejects_v2(|v| v["changelog"] = json!("CHANGES.txt"), "changelog");
        rejects_v2(
            |v| v["screenshots"] = json!((0..11).map(|i| format!("s/{i}.png")).collect::<Vec<_>>()),
            "at most 10 screenshots",
        );
        let mut v = sample_v2();
        v["categories"] = json!([]);
        assert!(
            parse(v)
                .unwrap()
                .check_catalog()
                .unwrap_err()
                .to_string()
                .contains("category")
        );
    }

    #[test]
    fn the_bragnan_range_and_the_kind_decide_compatibility() {
        let mut v = sample_v2();
        v["bragnan"] = json!(">=0.2, <0.3");
        let m = parse(v).unwrap();
        assert!(m.compatible_with(&semver::Version::new(0, 2, 7)).is_ok());
        assert!(
            m.compatible_with(&semver::Version::parse("0.2.9-beta.1").unwrap())
                .is_ok()
        );
        let err = m.compatible_with(&semver::Version::new(0, 3, 0)).unwrap_err();
        assert!(matches!(err, AppError::Incompatible(_)), "{err}");
        assert!(err.to_string().contains("0.3.0"));
        let mut v = sample_v2();
        assert!(parse(v.clone()).unwrap().compatible_skill().is_err());
        // A skill has nothing the host runs, and is installed as a skill only.
        v["kind"] = json!("skill");
        let err = parse(v.clone()).unwrap_err().to_string();
        assert!(err.contains("a skill has no \"module\""), "{err}");
        for field in ["module", "tools", "migrations", "permissions"] {
            v.as_object_mut().unwrap().remove(field);
        }
        let skill = parse(v).unwrap();
        assert!(skill.compatible_skill().is_ok());
        let err = skill.compatible().unwrap_err().to_string();
        assert!(err.contains("skill packages"), "{err}");
    }
}
