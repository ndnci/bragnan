// Sample text in other languages, on purpose. cspell:ignore meteo Météo
//! The app manifest (`manifest.json`, schema 1): who made the app, what it may do, and what it
//! adds. [`Manifest::parse`] refuses anything the host would not run, with a message that says
//! what to fix.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::AppError;

/// Version of the host API apps are written against. Apps declare a semver range (`"api": "^1"`).
pub const HOST_API: semver::Version = semver::Version::new(1, 0, 0);

/// Hard ceilings, whatever an app asks for.
pub const MAX_MEMORY_MB: u32 = 256;
pub const MAX_TIMEOUT_MS: u32 = 60_000;
pub const MAX_STORAGE_MB: u32 = 1024;
const MAX_TOOLS: usize = 32;
const MAX_HOSTS: usize = 16;
const MAX_SECRETS: usize = 8;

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
    pub schema: u32,
    /// Reverse-domain identifier, stable across versions: `org.example.weather`.
    pub id: String,
    pub version: String,
    /// Host API versions the app works with (semver requirement).
    pub api: String,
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
    /// SQL files for the app's own SQLite database, applied in order and never edited once shipped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub migrations: Vec<String>,
    /// Screenshots of the app at work (required to publish to a registry).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub screenshots: Vec<String>,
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

fn bad(msg: impl Into<String>) -> AppError {
    AppError::Manifest(msg.into())
}

fn is_name(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `org.example.weather`: 2 to 8 labels of `[a-z0-9-]`, no leading or trailing hyphen.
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

fn check_localized(field: &str, text: &Localized, max: usize) -> Result<(), AppError> {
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
        self.id
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .replace('-', "_")
            .chars()
            .take(20)
            .collect()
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
        files.extend(self.migrations.iter().map(String::as_str));
        files.extend(self.screenshots.iter().map(String::as_str));
        files
    }

    pub fn check(&self) -> Result<(), AppError> {
        if self.schema != 1 {
            return Err(bad("\"schema\" must be 1"));
        }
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
        self.check_permissions()?;
        self.check_limits()?;
        self.check_tools()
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

    /// Extra rules for publishing to a registry: screenshots and a homepage or author link.
    pub fn check_publishable(&self) -> Result<(), AppError> {
        if self.screenshots.is_empty() {
            return Err(bad("publishing needs at least one screenshot of the app at work"));
        }
        if self.homepage.is_none() && self.author.url.is_none() {
            return Err(bad("publishing needs a homepage or an author link"));
        }
        Ok(())
    }

    /// Everything the app may do, as stable strings the user confirms: `network:<host>`,
    /// `storage:<MB>`, `secret:<name>`, `notifications`, `tool:<name>:<write|external>`.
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

    fn parse(v: Value) -> Result<Manifest, AppError> {
        Manifest::parse(&serde_json::to_vec(&v).unwrap())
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
}
