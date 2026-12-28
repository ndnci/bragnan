//! What an unpacked archive holds and where each part goes (ADR-0055): the platform, from marker
//! files; instructions, memory, skills, conversations and secrets, by where each platform keeps
//! them; every other file to Files, unless it holds a secret. Reading the same directory twice
//! gives the same result, so the preview and the run agree.

use std::collections::BTreeMap;
use std::path::Path;

use bragnan_core::redact::looks_like_secret;
use bragnan_providers::ProviderKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::Date;
use zeroize::Zeroizing;

use super::aside::{self, Left};
use super::conv::{self, Format};
use super::others::{self, Known};
use super::stores::{self, Store};
use super::text;
use crate::skill_files::{self, Folder};

/// Files copied into Files, at most.
pub const MAX_COPIED: usize = 50_000;
/// Larger text files are not checked for secrets, so not copied.
const MAX_CHECKED: u64 = 20 * 1024 * 1024;
/// Files listed by name in a preview (the rest are counted).
const MAX_LISTED: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Openclaw,
    Hermes,
    ClaudeCode,
    Chatgpt,
    Claude,
    Gemini,
    Grok,
    Deepseek,
    Mistral,
    Perplexity,
    Openbot,
    Nanobot,
    Zeroclaw,
    Nullclaw,
    Picoclaw,
    Nanoclaw,
    OpenWebui,
    Librechat,
    Lobehub,
    Anythingllm,
    Khoj,
    Goose,
    Jan,
    Chatbox,
    /// One that is not known: its files, its documents and what it calls as the others do.
    Other,
}

/// Every one that is recognised.
pub const PLATFORMS: [Platform; 24] = [
    Platform::Openclaw,
    Platform::Hermes,
    Platform::ClaudeCode,
    Platform::Chatgpt,
    Platform::Claude,
    Platform::Gemini,
    Platform::Grok,
    Platform::Deepseek,
    Platform::Mistral,
    Platform::Perplexity,
    Platform::Openbot,
    Platform::Nanobot,
    Platform::Zeroclaw,
    Platform::Nullclaw,
    Platform::Picoclaw,
    Platform::Nanoclaw,
    Platform::OpenWebui,
    Platform::Librechat,
    Platform::Lobehub,
    Platform::Anythingllm,
    Platform::Khoj,
    Platform::Goose,
    Platform::Jan,
    Platform::Chatbox,
];

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Openclaw => "openclaw",
            Platform::Hermes => "hermes",
            Platform::ClaudeCode => "claude_code",
            Platform::Chatgpt => "chatgpt",
            Platform::Claude => "claude",
            Platform::Gemini => "gemini",
            Platform::Grok => "grok",
            Platform::Deepseek => "deepseek",
            Platform::Mistral => "mistral",
            Platform::Perplexity => "perplexity",
            Platform::Openbot => "openbot",
            Platform::Nanobot => "nanobot",
            Platform::Zeroclaw => "zeroclaw",
            Platform::Nullclaw => "nullclaw",
            Platform::Picoclaw => "picoclaw",
            Platform::Nanoclaw => "nanoclaw",
            Platform::OpenWebui => "open_webui",
            Platform::Librechat => "librechat",
            Platform::Lobehub => "lobehub",
            Platform::Anythingllm => "anythingllm",
            Platform::Khoj => "khoj",
            Platform::Goose => "goose",
            Platform::Jan => "jan",
            Platform::Chatbox => "chatbox",
            Platform::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        PLATFORMS
            .into_iter()
            .chain([Platform::Other])
            .find(|p| p.as_str() == s)
    }

    /// The folder name under `Imports/` in Files.
    pub fn label(self) -> &'static str {
        match self {
            Platform::Openclaw => "OpenClaw",
            Platform::Hermes => "Hermes Agent",
            Platform::ClaudeCode => "Claude Code",
            Platform::Chatgpt => "ChatGPT",
            Platform::Claude => "Claude",
            Platform::Gemini => "Gemini",
            Platform::Grok => "Grok",
            Platform::Deepseek => "DeepSeek",
            Platform::Mistral => "Mistral",
            Platform::Perplexity => "Perplexity",
            Platform::Openbot => "OpenBot",
            Platform::Nanobot => "nanobot",
            Platform::Zeroclaw => "ZeroClaw",
            Platform::Nullclaw => "NullClaw",
            Platform::Picoclaw => "PicoClaw",
            Platform::Nanoclaw => "NanoClaw",
            Platform::OpenWebui => "Open WebUI",
            Platform::Librechat => "LibreChat",
            Platform::Lobehub => "LobeHub",
            Platform::Anythingllm => "AnythingLLM",
            Platform::Khoj => "Khoj",
            Platform::Goose => "Goose",
            Platform::Jan => "Jan",
            Platform::Chatbox => "Chatbox",
            Platform::Other => "Other assistant",
        }
    }
}

/// An instructions or memory file: a memory document, then read (ADR-0056).
#[derive(Debug, Clone)]
pub struct Doc {
    pub path: String,
    /// What kind of memory it holds, as the other agent filed it (a hint for the reading).
    pub layer: &'static str,
    /// An instruction file (also copied into Files as written).
    pub instructions: bool,
    pub date: Option<Date>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct SkillDir {
    pub path: String,
    pub folder: Result<Folder, String>,
}

#[derive(Debug, Clone)]
pub struct ConvFile {
    pub path: String,
    pub format: Format,
    pub plan: ConvPlan,
    /// The last time and the length in characters of each conversation a person took part in, to
    /// estimate reading it.
    pub sizes: Vec<(Option<time::OffsetDateTime>, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SecretKind {
    ApiKey,
    Login,
    Note,
}

/// A secret found in a settings file. The value stays here; previews and reports show it masked.
#[derive(Clone)]
pub struct Secret {
    pub id: String,
    pub name: String,
    pub source: String,
    pub kind: SecretKind,
    pub value: Zeroizing<String>,
    pub provider: Option<ProviderKind>,
    pub channel: Option<&'static str>,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// A file (or part of one) that is not imported, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportNote)]
pub struct Noted {
    pub path: String,
    /// `holds_secret`, `subscription_login`, `login_state`, `database`, `damaged`, `derived_index`,
    /// `installed`, `git_history`, `older_copies`, `logs`, `link`, `too_large`, `too_many_files`,
    /// `unreadable`, `program`, ….
    pub reason: String,
}

fn noted(path: &str, reason: &str) -> Noted {
    Noted {
        path: path.to_owned(),
        reason: reason.to_owned(),
    }
}

#[derive(Debug, Clone)]
pub struct Scan {
    pub platform: Platform,
    pub docs: Vec<Doc>,
    pub skills: Vec<SkillDir>,
    pub conversations: Vec<ConvFile>,
    /// What it ran by itself, its projects and its tasks.
    pub kept: Store,
    pub secrets: Vec<Secret>,
    pub logins: Vec<Noted>,
    /// Files to copy into Files, with their sizes.
    pub copy: Vec<(String, u64)>,
    pub not_imported: Vec<Noted>,
}

// ── Detection ───────────────────────────────────────────────────────────────

/// The platform and the folder of the archive that is its home (`""` for the archive's root).
pub fn detect(dir: &Path, files: &[String]) -> Option<Known> {
    let named = |(platform, root)| Known {
        platform,
        root,
        formats: BTreeMap::new(),
    };
    match by_name(files, true) {
        // The same name for several of them: what the file holds says which one.
        Some((Platform::Chatgpt, root)) => {
            others::look(dir, files).or_else(|| Some(named((Platform::Chatgpt, root))))
        }
        Some(found) => Some(named(found)),
        None => others::look(dir, files).or_else(|| by_name(files, false).map(named)),
    }
}

/// From the names of its files: those that belong to one assistant only, or (`sure` off) those several have.
fn by_name(files: &[String], sure: bool) -> Option<(Platform, String)> {
    let dir_of = |p: &str, marker: &str| p.strip_suffix(marker).map(str::to_owned);
    let shallow = |d: &String| d.matches('/').count() <= 3;
    let find = |pred: &dyn Fn(&str) -> Option<String>| -> Option<String> {
        let mut found: Vec<String> = files.iter().filter_map(|f| pred(f)).filter(shallow).collect();
        found.sort_by_key(|d| (d.matches('/').count(), d.clone()));
        found.into_iter().next()
    };
    let at_root = |name: &'static str| {
        move |f: &str| {
            if f == name {
                Some(String::new())
            } else {
                dir_of(f, &format!("/{name}")).map(|d| format!("{d}/"))
            }
        }
    };
    let hermes = |f: &str| {
        at_root("state.db")(f)
            .or_else(|| at_root("memories/MEMORY.md")(f))
            .or_else(|| at_root("memories/USER.md")(f))
    };
    let claude = |f: &str| {
        at_root(".credentials.json")(f).or_else(|| {
            // projects/<project>/<session>.jsonl
            let parts: Vec<&str> = f.split('/').collect();
            let n = parts.len();
            (n >= 3 && parts[n - 3] == "projects" && parts[n - 1].ends_with(".jsonl"))
                .then(|| parts[..n - 3].iter().map(|p| format!("{p}/")).collect())
        })
    };
    let chatgpt = |f: &str| at_root("conversations.json")(f).or_else(|| at_root("conversations-000.json")(f));
    // The one that is the least deep: an assistant's files may hold the export or the folder of another.
    let marked = [
        (Platform::Openclaw, find(&at_root("openclaw.json"))),
        (Platform::Hermes, find(&hermes)),
        (Platform::ClaudeCode, find(&claude)),
        (Platform::Chatgpt, find(&chatgpt)),
    ];
    if let Some(found) = marked
        .into_iter()
        .filter_map(|(platform, root)| Some((platform, root?)))
        .min_by_key(|(_, root)| root.matches('/').count())
    {
        return Some(found);
    }
    if sure {
        return None;
    }
    // A Claude Code folder with only CLAUDE.md and settings.json.
    if let Some(root) = find(&at_root("settings.json"))
        && files.iter().any(|f| *f == format!("{root}CLAUDE.md"))
    {
        return Some((Platform::ClaudeCode, root));
    }
    // An OpenClaw workspace on its own (or its home without openclaw.json).
    let workspace = |f: &str| {
        at_root("IDENTITY.md")(f)
            .or_else(|| at_root("HEARTBEAT.md")(f))
            .filter(|d| {
                files
                    .iter()
                    .any(|x| *x == format!("{d}SOUL.md") || *x == format!("{d}AGENTS.md"))
            })
    };
    if let Some(root) = find(&workspace) {
        let home = root.strip_suffix("workspace/").map(str::to_owned).unwrap_or(root);
        return Some((Platform::Openclaw, home));
    }
    None
}

// ── Roles of files ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum SecretsFormat {
    Env,
    Json,
    Json5,
    Yaml,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Role {
    Instructions,
    Memory(&'static str),
    /// Claude Code's memory files: one statement, with a `type` in its front matter.
    TypedMemory,
    Conversations(Format),
    Store(stores::Kind),
    Secrets(SecretsFormat),
    Logins(&'static str),
    Skip(&'static str),
    Consumed,
    Copy,
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn database(rel: &str) -> bool {
    let n = name_of(rel).to_ascii_lowercase();
    [
        ".db",
        ".sqlite",
        ".sqlite3",
        ".db-wal",
        ".db-shm",
        ".sqlite-wal",
        ".sqlite-shm",
        ".sqlite3-wal",
        ".sqlite3-shm",
    ]
    .iter()
    .any(|e| n.ends_with(e))
}

/// The conversations of a ChatGPT export: one file, or several when there are many.
fn chatgpt_list(rel: &str) -> bool {
    rel == "conversations.json"
        || rel
            .strip_prefix("conversations-")
            .and_then(|r| r.strip_suffix(".json"))
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Hermes keeps one more agent in each `profiles/<name>/`, laid out like the first one.
fn in_profile(rel: &str) -> &str {
    rel.strip_prefix("profiles/")
        .and_then(|r| r.split_once('/'))
        .map_or(rel, |(_, r)| r)
}

/// An OpenClaw transcript, whatever became of it: kept, compressed, deleted or reset.
fn transcript(name: &str) -> bool {
    name.ends_with(".jsonl") || (name.contains(".jsonl") && name.ends_with(".zst"))
}

fn role(platform: Platform, rel: &str, has_workspace: bool) -> Role {
    let rel = if platform == Platform::Hermes {
        in_profile(rel)
    } else {
        rel
    };
    let name = name_of(rel);
    if name == ".env" || name.starts_with(".env.") {
        return Role::Secrets(SecretsFormat::Env);
    }
    let parts: Vec<&str> = rel.split('/').collect();
    match platform {
        Platform::Openclaw => {
            let ws = if has_workspace {
                rel.strip_prefix("workspace/")
            } else {
                Some(rel)
            };
            if rel == "openclaw.json" {
                return Role::Secrets(SecretsFormat::Json5);
            }
            if rel.starts_with("credentials/") {
                return Role::Logins("login_state");
            }
            if parts.len() == 4 && parts[0] == "agents" && parts[2] == "agent" && name == "auth-profiles.json"
            {
                return Role::Secrets(SecretsFormat::Json);
            }
            if parts.len() >= 4 && parts[0] == "agents" && parts[2] == "sessions" && transcript(name) {
                return Role::Conversations(Format::OpenclawJsonl);
            }
            if name == "openclaw-agent.sqlite" {
                return Role::Conversations(Format::OpenclawDb);
            }
            if name.starts_with("openclaw-agent.sqlite-") {
                return Role::Consumed;
            }
            match rel {
                "cron/jobs.json" => return Role::Store(stores::Kind::OpenclawJobs),
                "state/openclaw.sqlite" => return Role::Store(stores::Kind::OpenclawDb),
                "state/openclaw.sqlite-wal" | "state/openclaw.sqlite-shm" => return Role::Consumed,
                _ => {}
            }
            if parts.first() == Some(&"memory") && database(rel) {
                return Role::Skip("derived_index");
            }
            if let Some(ws) = ws {
                match ws {
                    "SOUL.md" | "AGENTS.md" | "IDENTITY.md" | "TOOLS.md" | "HEARTBEAT.md" | "BOOT.md"
                    | "BOOTSTRAP.md" => {
                        return Role::Instructions;
                    }
                    "USER.md" => return Role::Memory("profile"),
                    "MEMORY.md" => return Role::Memory("semantic"),
                    w if w.starts_with("memory/") && w.ends_with(".md") && w.matches('/').count() == 1 => {
                        return Role::Memory("episodic");
                    }
                    _ => {}
                }
            }
        }
        Platform::Hermes => match rel {
            "SOUL.md" => return Role::Instructions,
            "memories/MEMORY.md" => return Role::Memory("semantic"),
            "memories/USER.md" => return Role::Memory("profile"),
            "state.db" => return Role::Conversations(Format::HermesDb),
            "state.db-wal" | "state.db-shm" => return Role::Consumed,
            "config.yaml" => return Role::Secrets(SecretsFormat::Yaml),
            "auth.json" => return Role::Logins("subscription_login"),
            "cron/jobs.json" => return Role::Store(stores::Kind::HermesJobs),
            "projects.db" => return Role::Store(stores::Kind::HermesProjects),
            r if r == "kanban.db" || (r.starts_with("kanban/boards/") && r.ends_with(".db")) => {
                return Role::Store(stores::Kind::HermesTasks);
            }
            // Read with the database beside it.
            r if ["kanban", "projects"].iter().any(|n| r.starts_with(n))
                && (r.ends_with(".db-wal") || r.ends_with(".db-shm")) =>
            {
                return Role::Consumed;
            }
            _ => {}
        },
        Platform::ClaudeCode => {
            if rel == "CLAUDE.md" {
                return Role::Instructions;
            }
            if name == ".credentials.json" {
                return Role::Logins("subscription_login");
            }
            if matches!(name, "settings.json" | "settings.local.json" | ".claude.json") {
                return Role::Secrets(SecretsFormat::Json);
            }
            if parts.len() == 3 && parts[0] == "projects" && name.ends_with(".jsonl") {
                return Role::Conversations(Format::ClaudeJsonl);
            }
            if parts.len() == 4
                && parts[0] == "projects"
                && parts[2] == "memory"
                && name.ends_with(".md")
                && name != "MEMORY.md"
            {
                return Role::TypedMemory;
            }
        }
        Platform::Chatgpt => {
            if chatgpt_list(rel) {
                return Role::Conversations(Format::ChatgptJson);
            }
        }
        // They keep an agent's folder as OpenClaw does.
        Platform::Nanobot
        | Platform::Zeroclaw
        | Platform::Nullclaw
        | Platform::Picoclaw
        | Platform::Nanoclaw
        | Platform::Other => {
            let inside = rel.strip_prefix("workspace/").unwrap_or(rel);
            match (rel, inside, name) {
                ("config.json", ..) => return Role::Secrets(SecretsFormat::Json),
                ("config.toml", ..) => return Role::Secrets(SecretsFormat::Env),
                (
                    _,
                    "SOUL.md" | "AGENTS.md" | "IDENTITY.md" | "TOOLS.md" | "HEARTBEAT.md" | "AGENT.md",
                    _,
                ) => {
                    return Role::Instructions;
                }
                (_, "USER.md", _) => return Role::Memory("profile"),
                (_, "MEMORY.md" | "memory/MEMORY.md", _) => return Role::Memory("semantic"),
                (_, i, _) if i.starts_with("memory/") && i.ends_with(".md") => {
                    return Role::Memory(if date_of(i).is_some() {
                        "episodic"
                    } else {
                        "semantic"
                    });
                }
                // One folder for each group.
                (r, _, "CLAUDE.md") if r.starts_with("groups/") => return Role::Instructions,
                (r, ..) if r.starts_with("groups/") && r.contains("/memory/") && r.ends_with(".md") => {
                    return Role::Memory("semantic");
                }
                (_, "cron/jobs.json", _) => return Role::Store(stores::Kind::OpenclawJobs),
                (_, "cron/jobs.db", _) => return Role::Store(stores::Kind::ZeroclawJobs),
                _ => {}
            }
        }
        // Theirs are told by what the files hold.
        _ => {}
    }
    if database(rel) {
        return Role::Skip("database");
    }
    Role::Copy
}

// ── Secrets ─────────────────────────────────────────────────────────────────

fn provider_of(words: &[String]) -> Option<ProviderKind> {
    words.iter().find_map(|w| match w.as_str() {
        "openai" => Some(ProviderKind::Openai),
        "anthropic" | "claude" => Some(ProviderKind::Anthropic),
        "gemini" | "google" => Some(ProviderKind::Gemini),
        "deepseek" => Some(ProviderKind::Deepseek),
        "mistral" => Some(ProviderKind::Mistral),
        "openrouter" => Some(ProviderKind::Openrouter),
        "xai" | "grok" => Some(ProviderKind::Xai),
        "groq" => Some(ProviderKind::Groq),
        "moonshot" | "kimi" => Some(ProviderKind::Moonshot),
        "zai" => Some(ProviderKind::Zai),
        "minimax" => Some(ProviderKind::Minimax),
        "cohere" => Some(ProviderKind::Cohere),
        "cerebras" => Some(ProviderKind::Cerebras),
        "together" => Some(ProviderKind::Together),
        "fireworks" => Some(ProviderKind::Fireworks),
        "deepinfra" => Some(ProviderKind::Deepinfra),
        "venice" => Some(ProviderKind::Venice),
        "novita" => Some(ProviderKind::Novita),
        "nvidia" => Some(ProviderKind::Nvidia),
        "huggingface" => Some(ProviderKind::Huggingface),
        _ => None,
    })
}

fn channel_of(words: &[String]) -> Option<&'static str> {
    words.iter().find_map(|w| match w.as_str() {
        "telegram" => Some("telegram"),
        "discord" => Some("discord"),
        "slack" => Some("slack"),
        _ => None,
    })
}

struct Found {
    name: String,
    source: String,
    value: Zeroizing<String>,
    hint: String,
}

fn push_secret(out: &mut Vec<Found>, source: &str, name: &str, value: &str, hint: &str) {
    if text::secret_name(name) && !text::placeholder(value) {
        out.push(Found {
            name: name.chars().take(200).collect(),
            source: source.to_owned(),
            value: Zeroizing::new(value.to_owned()),
            hint: hint.to_owned(),
        });
    }
}

const LOGIN_MARKERS: [&str; 6] = [
    "refresh",
    "refreshToken",
    "refresh_token",
    "accessToken",
    "access_token",
    "oauth",
];

/// Walks a JSON settings file: string values under secret names are secrets; an object that
/// holds a subscription login (OAuth tokens) is reported, not offered.
fn walk(
    v: &Value,
    path: &mut Vec<String>,
    hint: &str,
    source: &str,
    out: &mut Vec<Found>,
    logins: &mut Vec<Noted>,
) {
    if path.len() > 20 {
        return;
    }
    match v {
        Value::Object(map) => {
            let login = map.keys().any(|k| LOGIN_MARKERS.contains(&k.as_str()))
                || matches!(map.get("type").and_then(Value::as_str), Some("oauth" | "token"));
            if login {
                let at = if path.is_empty() {
                    source.to_owned()
                } else {
                    format!("{source}#{}", path.join("."))
                };
                logins.push(noted(&at, "subscription_login"));
                return;
            }
            let hint = map
                .get("provider")
                .and_then(Value::as_str)
                .map(|p| format!("{hint} {p}"))
                .unwrap_or_else(|| hint.to_owned());
            for (k, val) in map {
                path.push(k.clone());
                match val {
                    Value::String(s) => {
                        let name = if path.len() >= 2 && path[path.len() - 2] == "env" {
                            k.clone()
                        } else {
                            path.join(".")
                        };
                        if text::secret_name(k) {
                            push_secret(out, source, &name, s, &format!("{hint} {}", path.join(" ")));
                        }
                    }
                    other => walk(other, path, &hint, source, out, logins),
                }
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate().take(1000) {
                path.push(i.to_string());
                walk(item, path, hint, source, out, logins);
                path.pop();
            }
        }
        _ => {}
    }
}

fn secrets_of(
    format: &SecretsFormat,
    source: &str,
    text: &str,
    out: &mut Vec<Found>,
    logins: &mut Vec<Noted>,
) -> bool {
    match format {
        SecretsFormat::Env => {
            for (k, v) in text::dotenv(text) {
                push_secret(out, source, &k, &v, "");
            }
            true
        }
        SecretsFormat::Yaml => {
            for (k, v) in text::yaml_pairs(text) {
                push_secret(out, source, &k, &v, "");
            }
            true
        }
        SecretsFormat::Json | SecretsFormat::Json5 => {
            let parsed = if *format == SecretsFormat::Json5 {
                text::json5(text)
            } else {
                serde_json::from_str(text).ok().or_else(|| text::json5(text))
            };
            match parsed {
                Some(v) => {
                    walk(&v, &mut Vec::new(), "", source, out, logins);
                    true
                }
                None => false,
            }
        }
    }
}

fn finish_secrets(found: Vec<Found>) -> Vec<Secret> {
    let mut seen: Vec<Zeroizing<String>> = Vec::new();
    let mut out = Vec::new();
    for f in found {
        if seen.iter().any(|s| **s == *f.value) {
            continue;
        }
        seen.push(f.value.clone());
        let kind = if text::password_name(&f.name) {
            SecretKind::Login
        } else if f.value.contains('\n') || f.value.contains("PRIVATE KEY") {
            SecretKind::Note
        } else {
            SecretKind::ApiKey
        };
        let words = text::words(&format!("{} {}", f.name, f.hint));
        let channel = (kind == SecretKind::ApiKey).then(|| channel_of(&words)).flatten();
        let provider = (kind == SecretKind::ApiKey && channel.is_none())
            .then(|| provider_of(&words))
            .flatten();
        out.push(Secret {
            id: format!("s{}", out.len() + 1),
            name: f.name,
            source: f.source,
            kind,
            value: f.value,
            provider,
            channel,
        });
    }
    out
}

// ── Reading ─────────────────────────────────────────────────────────────────

fn read_text(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_CHECKED {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    String::from_utf8(bytes).ok().filter(|t| !t.contains('\0'))
}

/// Whether a file is text (by its first bytes).
fn is_text(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 8192];
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let n = f.read(&mut head).unwrap_or(0);
    let head = &head[..n];
    !head.contains(&0) && (std::str::from_utf8(head).is_ok() || n == head.len())
}

fn date_of(rel: &str) -> Option<Date> {
    let stem = name_of(rel).strip_suffix(".md")?;
    let fmt = time::macros::format_description!("[year]-[month]-[day]");
    Date::parse(stem.get(..10)?, &fmt).ok()
}

/// Whether a file's text holds what looks like a secret. Times in milliseconds (13 digits,
/// between 2000 and 2100), which every JSON log carries, are not taken for card numbers.
fn holds_secret(text: &str) -> bool {
    let mut cleaned = String::with_capacity(text.len());
    let mut digits = String::new();
    let flush = |digits: &mut String, out: &mut String| {
        let millis = digits.len() == 13
            && digits
                .parse::<u64>()
                .is_ok_and(|n| (946_684_800_000..4_102_444_800_000).contains(&n));
        out.push_str(if millis { "0" } else { digits.as_str() });
        digits.clear();
    };
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            flush(&mut digits, &mut cleaned);
            cleaned.push(c);
        }
    }
    flush(&mut digits, &mut cleaned);
    looks_like_secret(&cleaned)
}

/// What a file of conversations holds, without keeping any of it.
fn count(format: Format, full: &Path, path: &str) -> Result<ConvFile, String> {
    let mut out = ConvFile {
        path: path.to_owned(),
        format,
        plan: ConvPlan {
            path: path.to_owned(),
            ..ConvPlan::default()
        },
        sizes: Vec::new(),
    };
    conv::read(format, full, &mut |c| {
        let plan = &mut out.plan;
        match c.kind {
            conv::Kind::Chat => plan.conversations += 1,
            conv::Kind::Branch => plan.branches += 1,
            conv::Kind::Helper => plan.helpers += 1,
            conv::Kind::Automation => plan.automations += 1,
        }
        plan.messages += c.messages.len();
        plan.records += c.records;
        plan.aside += c.aside;
        if c.kind.is_of_a_person() {
            let last = c.messages.iter().filter_map(|m| m.at).max().or(c.started);
            let chars = c.messages.iter().map(|m| m.text.chars().count() + 40).sum();
            out.sizes.push((last, chars));
        }
        true
    })?;
    Ok(out)
}

/// The folder an archive of one folder holds.
fn unknown(files: &[String]) -> Known {
    let top = files
        .first()
        .and_then(|f| f.split_once('/'))
        .map(|(d, _)| format!("{d}/"))
        .filter(|d| files.iter().all(|f| f.starts_with(d.as_str())));
    Known {
        platform: Platform::Other,
        root: top.unwrap_or_default(),
        formats: BTreeMap::new(),
    }
}

/// Reads the unpacked archive in `dir`. `files` are its files' paths, relative to `dir`. `any`: it is of an
/// assistant even when it is of none that is known.
pub fn scan(dir: &Path, files: &[String], any: bool) -> Option<Scan> {
    let Known {
        platform,
        root,
        formats,
    } = detect(dir, files).or_else(|| (any && !files.is_empty()).then(|| unknown(files)))?;
    let has_workspace = files.iter().any(|f| f.starts_with(&format!("{root}workspace/")));
    let mut s = Scan {
        platform,
        docs: Vec::new(),
        skills: Vec::new(),
        conversations: Vec::new(),
        kept: Store::default(),
        secrets: Vec::new(),
        logins: Vec::new(),
        copy: Vec::new(),
        not_imported: Vec::new(),
    };
    let mut found: Vec<Found> = Vec::new();
    let mut kept: Vec<Store> = Vec::new();
    // Folders that are not the person's, or that hold more than can be copied: named once.
    let mut left = Left::default();

    // Skill folders: every SKILL.md under a `skills/` folder; the files below it belong to it.
    let skill_dirs: Vec<String> = files
        .iter()
        .filter(|f| name_of(f) == "SKILL.md" && f.split('/').any(|p| p == "skills"))
        .map(|f| f.strip_suffix("SKILL.md").unwrap_or_default().to_owned())
        .collect();
    let skill_of = |f: &str| -> Option<&String> {
        skill_dirs
            .iter()
            .filter(|d| f.starts_with(d.as_str()))
            .max_by_key(|d| d.len())
    };
    let mut skill_files: BTreeMap<String, BTreeMap<String, Vec<u8>>> = BTreeMap::new();
    let mut candidates: Vec<String> = Vec::new();

    for f in files {
        let full = dir.join(f);
        if let Some(rel) = f.strip_prefix(root.as_str()) {
            let inside = if platform == Platform::Hermes {
                in_profile(rel)
            } else {
                rel
            };
            if let Some((folder, why)) = aside::of(platform, inside) {
                let before = f.len() - inside.len();
                left.add(&f[..before + folder.len()], why);
                continue;
            }
        }
        if let Some(d) = skill_of(f) {
            let rel = f[d.len()..].to_owned();
            let size = std::fs::metadata(&full).map(|m| m.len()).unwrap_or(0);
            let bytes = if size > skill_files::MAX_FILE as u64 {
                Vec::new()
            } else {
                std::fs::read(&full).unwrap_or_default()
            };
            skill_files.entry(d.clone()).or_default().insert(rel, bytes);
            continue;
        }
        let Some(rel) = f.strip_prefix(root.as_str()) else {
            candidates.push(f.clone());
            continue;
        };
        // The database of the agent reads its own cold archives.
        if let Some((agent, _)) = rel.split_once("/sessions/cold/")
            && files
                .iter()
                .any(|x| *x == format!("{root}{agent}/agent/openclaw-agent.sqlite"))
        {
            continue;
        }
        let role_of_it = match formats.get(f) {
            Some(format) => Role::Conversations(*format),
            None => role(platform, rel, has_workspace),
        };
        s.docs.extend(others::remembered(platform, &full, f));
        kept.extend(others::kept(platform, &full, rel));
        // Copied while it was being written: what can be read is imported, and the person is told.
        if matches!(role_of_it, Role::Conversations(_) | Role::Store(_))
            && database(rel)
            && !conv::sqlite::whole(&full)
        {
            s.not_imported.push(noted(f, "damaged"));
        }
        match role_of_it {
            Role::Instructions | Role::Memory(..) | Role::TypedMemory => {
                let Some(text) = read_text(&full) else {
                    candidates.push(f.clone());
                    continue;
                };
                let r = role(platform, rel, has_workspace);
                let (layer, instructions) = match r {
                    Role::Instructions => ("procedural", true),
                    Role::Memory(l) => (l, false),
                    _ => {
                        let (fm, _) = text::front_matter(&text);
                        match fm.get("type").map(String::as_str) {
                            Some("user") => ("profile", false),
                            Some("feedback") => ("procedural", false),
                            _ => ("semantic", false),
                        }
                    }
                };
                let date = (layer == "episodic").then(|| date_of(rel)).flatten();
                if instructions {
                    candidates.push(f.clone());
                }
                s.docs.push(Doc {
                    path: f.clone(),
                    layer,
                    instructions,
                    date,
                    text,
                });
            }
            Role::Conversations(format) => match count(format, &full, f) {
                Ok(c) if c.plan.all() > 0 => s.conversations.push(c),
                // Nothing was said in it.
                Ok(_) => {}
                // Not lost: the person has the file.
                Err(_) => {
                    s.not_imported.push(noted(f, "unreadable"));
                    candidates.push(f.clone());
                }
            },
            Role::Store(kind) => {
                match stores::read(kind, &full) {
                    Ok(store) => kept.push(store),
                    Err(_) => s.not_imported.push(noted(f, "unreadable")),
                }
                // The file as it was, too: it has what has no place here.
                if !database(f) {
                    candidates.push(f.clone());
                }
            }
            Role::Secrets(format) => {
                let before = (found.len(), s.logins.len());
                let read = read_text(&full).map(|t| secrets_of(&format, f, &t, &mut found, &mut s.logins));
                let holds = (found.len(), s.logins.len()) != before;
                match read {
                    Some(true) if !holds => candidates.push(f.clone()),
                    Some(true) => s.not_imported.push(noted(f, "holds_secret")),
                    _ => s.not_imported.push(noted(f, "unreadable")),
                }
            }
            Role::Logins(reason) => s.logins.push(noted(f, reason)),
            Role::Skip(reason) => s.not_imported.push(noted(f, reason)),
            Role::Consumed => {}
            Role::Copy => candidates.push(f.clone()),
        }
    }

    for (d, raw) in skill_files {
        let names: Vec<String> = raw.keys().cloned().collect();
        let folder = skill_files::from_entries(raw).map_err(|e| e.message);
        let kept: Vec<String> = match &folder {
            Ok(fo) => {
                let mut k: Vec<String> = fo.files.iter().map(|x| x.path.clone()).collect();
                k.push("SKILL.md".into());
                k
            }
            Err(_) => Vec::new(),
        };
        candidates.extend(
            names
                .iter()
                .filter(|n| !kept.contains(n))
                .map(|n| format!("{d}{n}")),
        );
        s.skills.push(SkillDir {
            path: d.trim_end_matches('/').to_owned(),
            folder,
        });
    }

    candidates.sort();
    for f in candidates {
        let full = dir.join(&f);
        let size = std::fs::metadata(&full).map(|m| m.len()).unwrap_or(0);
        if database(&f) {
            s.not_imported.push(noted(&f, "database"));
            continue;
        }
        if is_text(&full) {
            match read_text(&full) {
                None if size > MAX_CHECKED => {
                    s.not_imported.push(noted(&f, "too_large"));
                    continue;
                }
                None => {}
                Some(t) if holds_secret(&t) => {
                    s.not_imported.push(noted(&f, "holds_secret"));
                    continue;
                }
                Some(_) => {}
            }
        }
        if s.copy.len() >= MAX_COPIED {
            left.add(f.rsplit_once('/').map_or("", |(d, _)| d), "too_many_files");
            continue;
        }
        s.copy.push((f, size));
    }
    s.not_imported.extend(left.into_notes());
    s.kept = stores::together(kept);
    s.secrets = finish_secrets(found);
    Some(s)
}

// ── Preview ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportDoc)]
pub struct DocPlan {
    pub path: String,
    /// What kind of memory it holds, as the other agent filed it.
    pub layer: String,
    pub instructions: bool,
    /// Its length in characters.
    pub chars: usize,
}

/// What reading the import would cost, about (ADR-0056): the instructions and memory files, the
/// other documents, and each conversation, newest first.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportDigestPlan)]
pub struct DigestPlan {
    pub documents: super::digest::Cost,
    pub files: super::digest::Cost,
    /// One per conversation, newest first (at most 5,000).
    pub conversations: Vec<super::digest::Cost>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportSkill)]
pub struct SkillPlan {
    pub path: String,
    pub name: Option<String>,
    pub files: usize,
    /// Why it cannot be imported as a skill (its files go to Files).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportConversations)]
#[serde(default)]
pub struct ConvPlan {
    pub path: String,
    /// Conversations with the person.
    pub conversations: usize,
    /// Those that went another way from a point of another one.
    pub branches: usize,
    /// Work the other agent gave to helpers of its own.
    pub helpers: usize,
    /// What it ran by itself.
    pub automations: usize,
    pub messages: usize,
    /// The records of the other agent they are put together from: a long conversation is several.
    pub records: usize,
    /// What is seen and not shown among the messages, and why.
    pub aside: conv::Aside,
}

impl ConvPlan {
    pub fn all(&self) -> usize {
        self.conversations + self.branches + self.helpers + self.automations
    }
}

/// Something the other agent ran by itself. It arrives paused.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportAutomation)]
pub struct AutomationPlan {
    pub name: String,
    /// Its rhythm, in the other agent's words.
    pub rhythm: String,
    /// It was running there.
    pub was_on: bool,
    /// Its rhythm is not kept here: it is started by hand.
    pub by_hand: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportProject)]
pub struct ProjectPlan {
    pub name: String,
    pub tasks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportSecret)]
pub struct SecretOffer {
    pub id: String,
    /// The setting's name (`OPENROUTER_API_KEY`, `channels.telegram.botToken`).
    pub name: String,
    pub source: String,
    pub kind: SecretKind,
    /// `••••` and the last four characters.
    pub masked: String,
    /// A model provider this key can become.
    pub provider: Option<String>,
    /// A chat bot token (`telegram`, `discord`, `slack`).
    pub channel: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportFile)]
pub struct FilePlan {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AgentImportPreview)]
pub struct Preview {
    pub platform: Platform,
    pub instructions: Vec<DocPlan>,
    pub memory: Vec<DocPlan>,
    pub skills: Vec<SkillPlan>,
    pub conversations: Vec<ConvPlan>,
    #[serde(default)]
    #[schema(required = true)]
    pub automations: Vec<AutomationPlan>,
    /// What it ran without a model: Bragnan writes them again once the import is done (ADR-0233).
    #[serde(default)]
    #[schema(required = true)]
    pub programs: Vec<stores::Program>,
    #[serde(default)]
    #[schema(required = true)]
    pub projects: Vec<ProjectPlan>,
    pub secrets: Vec<SecretOffer>,
    /// Subscription logins and login state: never imported.
    pub logins: Vec<Noted>,
    /// Files copied into Files, under `Imports/<platform>/` (the first 2,000 listed).
    pub files: Vec<FilePlan>,
    pub files_total: usize,
    pub files_bytes: u64,
    pub not_imported: Vec<Noted>,
    pub digest: DigestPlan,
}

/// Whether a copied file also becomes a memory document (a kind memory reads, not too large).
pub fn readable(path: &str, size: u64) -> bool {
    size > 0
        && size <= bragnan_memory::extract::MAX_INPUT_BYTES as u64
        && bragnan_memory::extract::Kind::detect("", Some(name_of(path))).is_some()
}

impl Scan {
    /// What reading it would cost, about.
    pub fn digest_plan(&self) -> DigestPlan {
        let mut plan = DigestPlan::default();
        for d in &self.docs {
            plan.documents.add(super::digest::cost(d.text.chars().count()));
        }
        for (path, size) in &self.copy {
            if self.docs.iter().any(|d| &d.path == path) || !readable(path, *size) {
                continue;
            }
            // A PDF holds far fewer characters than bytes.
            let chars = if path.to_ascii_lowercase().ends_with(".pdf") {
                size / 8
            } else {
                *size
            };
            plan.files
                .add(super::digest::cost(usize::try_from(chars).unwrap_or(usize::MAX)));
        }
        let mut sizes: Vec<&(Option<time::OffsetDateTime>, usize)> =
            self.conversations.iter().flat_map(|c| &c.sizes).collect();
        sizes.sort_by_key(|a| std::cmp::Reverse(a.0));
        plan.conversations = sizes
            .into_iter()
            .take(5_000)
            .map(|(_, chars)| super::digest::cost(*chars))
            .collect();
        plan
    }

    pub fn preview(&self) -> Preview {
        let doc = |d: &Doc| DocPlan {
            path: d.path.clone(),
            layer: d.layer.to_owned(),
            instructions: d.instructions,
            chars: d.text.chars().count(),
        };
        Preview {
            platform: self.platform,
            instructions: self.docs.iter().filter(|d| d.instructions).map(doc).collect(),
            memory: self.docs.iter().filter(|d| !d.instructions).map(doc).collect(),
            skills: self
                .skills
                .iter()
                .map(|k| SkillPlan {
                    path: k.path.clone(),
                    name: k.folder.as_ref().ok().map(|f| f.parsed.draft.name.clone()),
                    files: k.folder.as_ref().map(|f| f.files.len()).unwrap_or(0),
                    error: k.folder.as_ref().err().cloned(),
                })
                .collect(),
            conversations: self.conversations.iter().map(|c| c.plan.clone()).collect(),
            automations: self
                .kept
                .automations
                .iter()
                .map(|a| AutomationPlan {
                    name: a.name.clone(),
                    rhythm: a.rhythm.clone(),
                    was_on: a.was_on,
                    by_hand: a.when == stores::When::ByHand,
                })
                .collect(),
            programs: self.kept.programs.clone(),
            projects: self
                .kept
                .projects
                .iter()
                .map(|p| ProjectPlan {
                    name: p.name.clone(),
                    tasks: p.tasks.len(),
                })
                .collect(),
            secrets: self
                .secrets
                .iter()
                .map(|x| SecretOffer {
                    id: x.id.clone(),
                    name: x.name.clone(),
                    source: x.source.clone(),
                    kind: x.kind,
                    masked: text::masked(&x.value),
                    provider: x.provider.map(|p| p.as_str().to_owned()),
                    channel: x.channel.map(str::to_owned),
                })
                .collect(),
            logins: self.logins.clone(),
            files: self
                .copy
                .iter()
                .take(MAX_LISTED)
                .map(|(p, b)| FilePlan {
                    path: p.clone(),
                    bytes: *b,
                })
                .collect(),
            files_total: self.copy.len(),
            files_bytes: self.copy.iter().map(|(_, b)| b).sum(),
            not_imported: self.not_imported.clone(),
            digest: self.digest_plan(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn detects_each_platform_at_the_root_or_in_a_folder() {
        let cases: Vec<(Vec<String>, Platform, &str)> = vec![
            (paths(&["conversations.json", "user.json"]), Platform::Chatgpt, ""),
            (
                paths(&[".openclaw/openclaw.json", ".openclaw/workspace/SOUL.md"]),
                Platform::Openclaw,
                ".openclaw/",
            ),
            (
                paths(&["workspace/SOUL.md", "workspace/IDENTITY.md"]),
                Platform::Openclaw,
                "",
            ),
            (
                paths(&["SOUL.md", "IDENTITY.md", "USER.md"]),
                Platform::Openclaw,
                "",
            ),
            (
                paths(&[".hermes/state.db", ".hermes/SOUL.md"]),
                Platform::Hermes,
                ".hermes/",
            ),
            (paths(&["memories/USER.md", ".env"]), Platform::Hermes, ""),
            (
                paths(&[".claude/projects/-home-x/abc.jsonl", ".claude/CLAUDE.md"]),
                Platform::ClaudeCode,
                ".claude/",
            ),
            (paths(&["CLAUDE.md", "settings.json"]), Platform::ClaudeCode, ""),
            // What a person keeps in the folder of their assistant does not say what it is.
            (
                paths(&[
                    ".hermes/state.db",
                    ".hermes/workspace/conversations.json",
                    ".hermes/migration/openclaw.json",
                ]),
                Platform::Hermes,
                ".hermes/",
            ),
        ];
        for (files, platform, root) in cases {
            let found = by_name(&files, true).or_else(|| by_name(&files, false));
            assert_eq!(found, Some((platform, root.to_owned())), "{files:?}");
        }
        assert_eq!(by_name(&paths(&["notes.txt", "a/b.md"]), false), None);
    }

    #[test]
    fn times_in_milliseconds_are_not_card_numbers() {
        assert!(looks_like_secret(r#"{"updatedAt": 1761987600000}"#));
        assert!(!holds_secret(r#"{"updatedAt": 1761987600000}"#));
        assert!(holds_secret("card 4111 1111 1111 1111"));
        assert!(holds_secret("password: hunter2-not-real"));
    }

    #[test]
    fn json_settings_give_secrets_and_report_logins() {
        let mut found = Vec::new();
        let mut logins = Vec::new();
        let text = r#"{
          env: { OPENROUTER_API_KEY: "or-fixture-value-0001", HOME_CHANNEL: "x" },
          channels: { telegram: { botToken: "12345:fixture-bot" } },
          models: { providers: { mistral: { apiKey: "mi-fixture-value-0002", baseUrl: "https://x" } } },
          profiles: { "anthropic:default": { type: "api_key", provider: "anthropic", key: "an-fixture-value-0003" },
                      "openai-codex:default": { type: "oauth", access: "a", refresh: "b" } },
          gateway: { auth: { token: "${GATEWAY_TOKEN}" } },
        }"#;
        assert!(secrets_of(
            &SecretsFormat::Json5,
            "openclaw.json",
            text,
            &mut found,
            &mut logins
        ));
        let secrets = finish_secrets(found);
        let summary: Vec<(String, SecretKind, Option<ProviderKind>, Option<&str>)> = secrets
            .iter()
            .map(|s| (s.name.clone(), s.kind, s.provider, s.channel))
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "channels.telegram.botToken".into(),
                    SecretKind::ApiKey,
                    None,
                    Some("telegram")
                ),
                (
                    "OPENROUTER_API_KEY".into(),
                    SecretKind::ApiKey,
                    Some(ProviderKind::Openrouter),
                    None
                ),
                (
                    "models.providers.mistral.apiKey".into(),
                    SecretKind::ApiKey,
                    Some(ProviderKind::Mistral),
                    None
                ),
                (
                    "profiles.anthropic:default.key".into(),
                    SecretKind::ApiKey,
                    Some(ProviderKind::Anthropic),
                    None
                ),
            ]
        );
        assert_eq!(
            logins,
            vec![noted(
                "openclaw.json#profiles.openai-codex:default",
                "subscription_login"
            )]
        );
        assert!(
            !format!("{secrets:?}").contains("fixture-value"),
            "values stay out of debug output"
        );
    }
}
