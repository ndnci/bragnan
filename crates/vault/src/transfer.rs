//! Vault import and export (V-004).
//!
//! Imports read the documented export formats of other password managers, entirely in memory:
//! Bitwarden (unencrypted JSON and CSV), 1Password (1PUX and CSV), Proton Pass (unencrypted JSON,
//! its zip, and CSV) and LastPass (CSV). Encrypted exports are refused with an explanation, never
//! decrypted with a master password. A preview lists what would be imported, flags duplicates of
//! what the vault already holds (and within the file), and never returns passwords.
//!
//! Exports write the person's own items as unencrypted Bitwarden JSON or CSV, which most managers
//! import. Both directions are audited.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::{Envelope, Sealed};
use crate::extra;
use crate::items;
use crate::store::{self, NewSecret, SecretKind};
use crate::totp::Totp;

/// Largest file accepted.
pub const MAX_FILE: usize = 10 * 1024 * 1024;
/// Largest uncompressed entry read from an archive.
const MAX_ENTRY: u64 = 50 * 1024 * 1024;
/// Most items in one import.
pub const MAX_ITEMS: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    BitwardenJson,
    BitwardenCsv,
    OnePassword1pux,
    OnePasswordCsv,
    ProtonPassJson,
    ProtonPassCsv,
    LastPassCsv,
    /// Read live from a 1Password Connect server (never a file).
    OnePasswordConnect,
    /// Read live from the Bitwarden CLI's `bw serve` (never a file).
    BitwardenServe,
}

impl Format {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "bitwarden_json" => Self::BitwardenJson,
            "bitwarden_csv" => Self::BitwardenCsv,
            "1password_1pux" => Self::OnePassword1pux,
            "1password_csv" => Self::OnePasswordCsv,
            "protonpass_json" => Self::ProtonPassJson,
            "protonpass_csv" => Self::ProtonPassCsv,
            "lastpass_csv" => Self::LastPassCsv,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BitwardenJson => "bitwarden_json",
            Self::BitwardenCsv => "bitwarden_csv",
            Self::OnePassword1pux => "1password_1pux",
            Self::OnePasswordCsv => "1password_csv",
            Self::ProtonPassJson => "protonpass_json",
            Self::ProtonPassCsv => "protonpass_csv",
            Self::LastPassCsv => "lastpass_csv",
            Self::OnePasswordConnect => "1password_connect",
            Self::BitwardenServe => "bitwarden_serve",
        }
    }
}

/// One item found in a file. Field values are wiped when dropped.
pub struct Candidate {
    pub kind: SecretKind,
    pub name: String,
    pub url: Option<String>,
    pub tags: Vec<String>,
    pub fields: Map<String, Value>,
    /// Problems fixed on the way (e.g. an unreadable one-time code key was left out).
    pub notes: Vec<&'static str>,
}

impl Drop for Candidate {
    fn drop(&mut self) {
        self.fields.values_mut().for_each(crate::wipe);
    }
}

/// The result of reading a file.
pub struct Parsed {
    pub format: Format,
    pub items: Vec<Candidate>,
    /// Entries left out (identities, empty entries, cards without a valid number…).
    pub skipped: usize,
}

fn bad(code: &str) -> Error {
    Error::field("file", code)
}

// ── Detection ───────────────────────────────────────────────────────────────

fn read_entry(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
    let entry = archive.by_name(name).map_err(|_| bad("unreadable"))?;
    if entry.size() > MAX_ENTRY {
        return Err(bad("too_large"));
    }
    let mut out = Zeroizing::new(Vec::with_capacity(entry.size() as usize));
    // `take` bounds what is actually inflated, whatever the header claims.
    entry
        .take(MAX_ENTRY + 1)
        .read_to_end(&mut out)
        .map_err(|_| bad("unreadable"))?;
    if out.len() as u64 > MAX_ENTRY {
        return Err(bad("too_large"));
    }
    Ok(out)
}

/// Reads a file, detecting its format unless one is given.
pub fn parse(bytes: &[u8], format: Option<Format>) -> Result<Parsed, Error> {
    if bytes.len() > MAX_FILE {
        return Err(bad("too_large"));
    }
    if bytes.starts_with(b"PK") {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| bad("unreadable"))?;
        if archive.len() > 10_000 {
            return Err(bad("unreadable"));
        }
        let names: Vec<String> = archive
            .file_names()
            .filter_map(Result::ok)
            .map(|n| n.into_owned())
            .collect();
        if names.iter().any(|n| n == "export.data") {
            let data = read_entry(&mut archive, "export.data")?;
            return one_password_1pux(&data);
        }
        if let Some(n) = names.iter().find(|n| n.ends_with("data.json")) {
            let data = read_entry(&mut archive, n)?;
            return proton_json(&data);
        }
        if names.iter().any(|n| n.ends_with(".pgp")) {
            return Err(bad("encrypted_export"));
        }
        return Err(bad("unknown_format"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| bad("unreadable"))?;
    let text = text.trim_start_matches('\u{feff}');
    match format {
        Some(Format::BitwardenJson) => return bitwarden_json(text.as_bytes()),
        Some(Format::ProtonPassJson) => return proton_json(text.as_bytes()),
        Some(Format::OnePassword1pux | Format::OnePasswordConnect | Format::BitwardenServe) => {
            return Err(bad("unknown_format"));
        }
        Some(f) => return csv_items(text, Some(f)),
        None => {}
    }
    if text.trim_start().starts_with('{') {
        let v: Value = serde_json::from_str(text).map_err(|_| bad("unreadable"))?;
        if v.get("vaults").is_some_and(Value::is_object) {
            return proton_json(text.as_bytes());
        }
        if v.get("items").is_some() || v.get("encrypted").is_some() {
            return bitwarden_json(text.as_bytes());
        }
        return Err(bad("unknown_format"));
    }
    csv_items(text, None)
}

// ── Building candidates ─────────────────────────────────────────────────────

fn s(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or_default().trim().to_owned()
}

fn clean_url(u: &str) -> Option<String> {
    let u = u.trim();
    if u.is_empty() || u == "http://sn" || u == "http://" {
        return None;
    }
    items::metadata(Some(u), false)
        .ok()
        .and_then(|m| m.get("url").and_then(Value::as_str).map(str::to_owned))
}

fn tag(folder: &str) -> Vec<String> {
    let t = folder.trim().to_lowercase();
    if t.is_empty() || t.chars().count() > 40 {
        Vec::new()
    } else {
        vec![t]
    }
}

/// A login, or a note when it has no credential.
#[allow(clippy::too_many_arguments)]
fn login(
    name: &str,
    url: &str,
    username: &str,
    password: &str,
    totp: &str,
    notes: &str,
    folder: &str,
) -> Option<Candidate> {
    let mut fields = Map::new();
    let mut fixes = Vec::new();
    let url = clean_url(url);
    let name = {
        let n = name.trim();
        if n.is_empty() {
            url.as_deref()
                .and_then(|u| url::Url::parse(u).ok())
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default()
        } else {
            n.chars().take(200).collect()
        }
    };
    if username.trim().is_empty() && password.is_empty() {
        if notes.trim().is_empty() {
            return None;
        }
        fields.insert("text".into(), Value::String(notes.to_owned()));
        return Some(Candidate {
            kind: SecretKind::Note,
            name: if name.is_empty() { "Note".into() } else { name },
            url: None,
            tags: tag(folder),
            fields,
            notes: fixes,
        });
    }
    if !username.trim().is_empty() {
        fields.insert("username".into(), Value::String(username.trim().to_owned()));
    }
    if !password.is_empty() {
        fields.insert("password".into(), Value::String(password.to_owned()));
    }
    if !totp.trim().is_empty() {
        if Totp::parse(totp).is_ok() {
            fields.insert("totp".into(), Value::String(totp.trim().to_owned()));
        } else {
            fixes.push("totp_dropped");
        }
    }
    if !notes.trim().is_empty() {
        fields.insert("notes".into(), Value::String(notes.to_owned()));
    }
    Some(Candidate {
        kind: SecretKind::Login,
        name: if name.is_empty() { "Login".into() } else { name },
        url,
        tags: tag(folder),
        fields,
        notes: fixes,
    })
}

/// What a manager calls custom fields, kept under their names (ADR-0273). `c` is the item read without them;
/// one that holds nothing else is an item all the same.
fn with_extra(
    c: Option<Candidate>,
    kind: SecretKind,
    name: &str,
    url: &str,
    folder: &str,
    read: Vec<(String, String)>,
) -> Option<Candidate> {
    let (added, left_out) = extra::imported(read, items::MAX_VALUE);
    if added.is_empty() {
        return c;
    }
    let mut c = c.unwrap_or_else(|| {
        let name: String = name.trim().chars().take(200).collect();
        Candidate {
            kind,
            name: if name.is_empty() { "Item".into() } else { name },
            url: clean_url(url),
            tags: tag(folder),
            fields: Map::new(),
            notes: Vec::new(),
        }
    });
    c.fields.insert(extra::KEY.into(), Value::Array(added));
    if left_out {
        c.notes.push("extra_dropped");
    }
    Some(c)
}

fn note(name: &str, text: &str, folder: &str) -> Option<Candidate> {
    if text.trim().is_empty() {
        return None;
    }
    let mut fields = Map::new();
    fields.insert("text".into(), Value::String(text.to_owned()));
    let name: String = name.trim().chars().take(200).collect();
    Some(Candidate {
        kind: SecretKind::Note,
        name: if name.is_empty() { "Note".into() } else { name },
        url: None,
        tags: tag(folder),
        fields,
        notes: Vec::new(),
    })
}

fn api_key(name: &str, key: &str, notes: &str, folder: &str) -> Option<Candidate> {
    let mut fields = Map::new();
    fields.insert("key".into(), Value::String(key.trim().to_owned()));
    if !notes.trim().is_empty() {
        fields.insert("notes".into(), Value::String(notes.to_owned()));
    }
    let name: String = name.trim().chars().take(200).collect();
    Some(Candidate {
        kind: SecretKind::ApiKey,
        name: if name.is_empty() { "Key".into() } else { name },
        url: None,
        tags: tag(folder),
        fields,
        notes: Vec::new(),
    })
}

/// What a card item of an export holds, as read.
#[derive(Default)]
struct CardIn {
    number: String,
    expiry: String,
    cvc: String,
    holder: String,
    address_line1: String,
    address_line2: String,
    city: String,
    postal_code: String,
    region: String,
    country: String,
    notes: String,
}

/// A card (ADR-0054), or `None` without a valid number. An unreadable expiry, code or country is
/// left out and said.
fn card(name: &str, c: CardIn, folder: &str) -> Option<Candidate> {
    let number = crate::cards::number(&c.number)?;
    let mut fields = Map::new();
    let mut fixes = Vec::new();
    fields.insert("number".into(), Value::String(number));
    let mut put = |k: &str, v: String| {
        if !v.trim().is_empty() {
            fields.insert(k.into(), Value::String(v.trim().to_owned()));
        }
    };
    put("holder", c.holder);
    put("address_line1", c.address_line1);
    put("address_line2", c.address_line2);
    put("city", c.city);
    put("postal_code", c.postal_code);
    put("region", c.region);
    put("notes", c.notes);
    if !c.expiry.trim().is_empty() {
        match crate::cards::expiry(&c.expiry) {
            Some(e) => put("expiry", e),
            None => fixes.push("expiry_dropped"),
        }
    }
    if !c.cvc.trim().is_empty() {
        put("cvc", c.cvc);
    }
    if !c.country.trim().is_empty() {
        put("country", c.country);
    }
    let mut checked = fields.clone();
    if let Err((field, _)) = crate::cards::normalize(&mut checked) {
        // Leave out what does not check and keep the card.
        let key = field.trim_start_matches("fields.");
        fields.remove(key);
        fixes.push(match key {
            "cvc" => "cvc_dropped",
            "country" => "country_dropped",
            _ => "expiry_dropped",
        });
        checked = fields.clone();
        crate::cards::normalize(&mut checked).ok()?;
    }
    let name: String = name.trim().chars().take(200).collect();
    Some(Candidate {
        kind: SecretKind::Card,
        name: if name.is_empty() { "Card".into() } else { name },
        url: None,
        tags: tag(folder),
        fields: checked,
        notes: fixes,
    })
}

/// A field value of a 1Password item, whatever its type (`{"string": …}`, `{"concealed": …}`,
/// `{"creditCardNumber": …}`, `{"monthYear": 202912}`…).
fn one_password_value(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Object(m)) => m
            .values()
            .find_map(|x| match x {
                Value::String(s) => Some(s.trim().to_owned()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn push(out: &mut Parsed, c: Option<Candidate>) -> Result<(), Error> {
    match c {
        Some(c) => {
            if out.items.len() >= MAX_ITEMS {
                return Err(bad("too_many"));
            }
            out.items.push(c);
        }
        None => out.skipped += 1,
    }
    Ok(())
}

// ── Bitwarden JSON ──────────────────────────────────────────────────────────

fn bitwarden_json(bytes: &[u8]) -> Result<Parsed, Error> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| bad("unreadable"))?;
    if v.get("encrypted").and_then(Value::as_bool) == Some(true) {
        return Err(bad("encrypted_export"));
    }
    let folders: HashMap<String, String> = v
        .get("folders")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|f| (s(f.get("id")), s(f.get("name"))))
        .collect();
    let mut out = Parsed {
        format: Format::BitwardenJson,
        items: Vec::new(),
        skipped: 0,
    };
    for item in v.get("items").and_then(Value::as_array).into_iter().flatten() {
        let folder = folders.get(&s(item.get("folderId"))).cloned().unwrap_or_default();
        let name = s(item.get("name"));
        let notes = s(item.get("notes"));
        // Text and hidden fields: the others are a tick, or point to a field of the item itself.
        let mut custom: Vec<(i64, String, String)> = item
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|f| {
                let kind = f.get("type").and_then(Value::as_i64).unwrap_or_default();
                (kind, s(f.get("name")), s(f.get("value")))
            })
            .filter(|(kind, ..)| matches!(kind, 0 | 1))
            .collect();
        let mut item_url = String::new();
        let c = match item.get("type").and_then(Value::as_i64) {
            Some(1) => {
                let l = item.get("login").cloned().unwrap_or(Value::Null);
                let url = l
                    .get("uris")
                    .and_then(Value::as_array)
                    .and_then(|u| u.first())
                    .map(|u| s(u.get("uri")))
                    .unwrap_or_default();
                item_url.clone_from(&url);
                login(
                    &name,
                    &url,
                    &s(l.get("username")),
                    &s(l.get("password")),
                    &s(l.get("totp")),
                    &notes,
                    &folder,
                )
            }
            // An API key, as `export` writes it: a note whose hidden field is the key.
            Some(2)
                if custom
                    .iter()
                    .any(|(kind, n, v)| *kind == 1 && n == "key" && !v.is_empty()) =>
            {
                let at = custom.iter().position(|(kind, n, _)| *kind == 1 && n == "key");
                let key = at.map(|at| custom.remove(at).2).unwrap_or_default();
                api_key(&name, &key, &notes, &folder)
            }
            Some(2) => note(&name, &notes, &folder),
            Some(3) => {
                let k = item.get("card").cloned().unwrap_or(Value::Null);
                card(
                    &name,
                    CardIn {
                        number: s(k.get("number")),
                        expiry: match (s(k.get("expMonth")), s(k.get("expYear"))) {
                            (m, y) if m.is_empty() || y.is_empty() => String::new(),
                            (m, y) => format!("{m}/{y}"),
                        },
                        cvc: s(k.get("code")),
                        holder: s(k.get("cardholderName")),
                        notes: notes.clone(),
                        ..CardIn::default()
                    },
                    &folder,
                )
            }
            _ => None,
        };
        let read = custom.into_iter().map(|(_, n, v)| (n, v)).collect();
        let c = match item.get("type").and_then(Value::as_i64) {
            Some(1) => with_extra(c, SecretKind::Login, &name, &item_url, &folder, read),
            Some(2) => with_extra(c, SecretKind::Note, &name, "", &folder, read),
            // A card without a valid number is not one.
            _ => c.and_then(|c| with_extra(Some(c), SecretKind::Card, &name, "", &folder, read)),
        };
        push(&mut out, c)?;
    }
    Ok(out)
}

// ── Proton Pass JSON ────────────────────────────────────────────────────────

fn proton_json(bytes: &[u8]) -> Result<Parsed, Error> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| bad("unreadable"))?;
    if v.get("encrypted").and_then(Value::as_bool) == Some(true) {
        return Err(bad("encrypted_export"));
    }
    let mut out = Parsed {
        format: Format::ProtonPassJson,
        items: Vec::new(),
        skipped: 0,
    };
    for vault in v
        .get("vaults")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|m| m.values())
    {
        let folder = s(vault.get("name"));
        for item in vault.get("items").and_then(Value::as_array).into_iter().flatten() {
            let data = item.get("data").cloned().unwrap_or(Value::Null);
            let meta = data.get("metadata").cloned().unwrap_or(Value::Null);
            let name = s(meta.get("name"));
            let notes = s(meta.get("note"));
            let content = data.get("content").cloned().unwrap_or(Value::Null);
            let url = content
                .get("urls")
                .and_then(Value::as_array)
                .and_then(|u| u.first())
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let read: Vec<(String, String)> = data
                .get("extraFields")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|f| matches!(f.get("type").and_then(Value::as_str), Some("text" | "hidden")))
                .map(|f| {
                    let held = f.get("data").and_then(|d| d.get("content"));
                    (s(f.get("fieldName")), s(held))
                })
                .collect();
            let kind = data.get("type").and_then(Value::as_str);
            let c = match kind {
                Some("login") => {
                    let username = [
                        s(content.get("itemUsername")),
                        s(content.get("username")),
                        s(content.get("itemEmail")),
                    ]
                    .into_iter()
                    .find(|u| !u.is_empty())
                    .unwrap_or_default();
                    login(
                        &name,
                        &url,
                        &username,
                        &s(content.get("password")),
                        &s(content.get("totpUri")),
                        &notes,
                        &folder,
                    )
                }
                Some("note") => note(&name, &notes, &folder),
                // The card's PIN is never kept: no checkout asks for it.
                Some("creditCard") => card(
                    &name,
                    CardIn {
                        number: s(content.get("number")),
                        expiry: s(content.get("expirationDate")),
                        cvc: s(content.get("verificationNumber")),
                        holder: s(content.get("cardholderName")),
                        notes: notes.clone(),
                        ..CardIn::default()
                    },
                    &folder,
                ),
                _ => None,
            };
            let c = match kind {
                Some("login") => with_extra(c, SecretKind::Login, &name, &url, &folder, read),
                Some("note") => with_extra(c, SecretKind::Note, &name, "", &folder, read),
                _ => c.and_then(|c| with_extra(Some(c), SecretKind::Card, &name, "", &folder, read)),
            };
            push(&mut out, c)?;
        }
    }
    Ok(out)
}

// ── 1Password 1PUX ──────────────────────────────────────────────────────────

/// What 1Password names the fields a card has of itself. Its PIN is never kept: no checkout asks for it.
const CARD_FIELDS_1P: &[&str] = &["ccnum", "expiry", "cvv", "cardholder", "type", "pin", "validFrom"];

fn one_password_1pux(bytes: &[u8]) -> Result<Parsed, Error> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| bad("unreadable"))?;
    let mut out = Parsed {
        format: Format::OnePassword1pux,
        items: Vec::new(),
        skipped: 0,
    };
    let accounts = v.get("accounts").and_then(Value::as_array).into_iter().flatten();
    for vault in accounts.flat_map(|a| a.get("vaults").and_then(Value::as_array).into_iter().flatten()) {
        let folder = s(vault.get("attrs").and_then(|a| a.get("name")));
        for item in vault.get("items").and_then(Value::as_array).into_iter().flatten() {
            if s(item.get("state")) == "archived" {
                out.skipped += 1;
                continue;
            }
            let overview = item.get("overview").cloned().unwrap_or(Value::Null);
            let details = item.get("details").cloned().unwrap_or(Value::Null);
            let name = s(overview.get("title"));
            let notes = s(details.get("notesPlain"));
            let field = |designation: &str| {
                details
                    .get("loginFields")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|f| s(f.get("designation")) == designation)
                    .map(|f| s(f.get("value")))
                    .unwrap_or_default()
            };
            let totp = details
                .get("sections")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .flat_map(|sec| sec.get("fields").and_then(Value::as_array).into_iter().flatten())
                .find_map(|f| f.get("value").and_then(|v| v.get("totp")).and_then(Value::as_str))
                .unwrap_or_default()
                .to_owned();
            // Fields the person added; a one-time code is the login's own, an address is no text.
            let added: Vec<(String, String)> = details
                .get("sections")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .flat_map(|sec| sec.get("fields").and_then(Value::as_array).into_iter().flatten())
                .filter(|f| !CARD_FIELDS_1P.contains(&s(f.get("id")).as_str()))
                .filter_map(|f| {
                    let held = f.get("value")?.as_object()?;
                    ["concealed", "string", "url", "email", "phone"]
                        .iter()
                        .find_map(|k| held.get(*k))
                        .map(|v| (s(f.get("title")), one_password_value(Some(v))))
                })
                .collect();
            let category = s(item.get("categoryUuid"));
            let c = match category.as_str() {
                "001" => login(
                    &name,
                    &s(overview.get("url")),
                    &field("username"),
                    &field("password"),
                    &totp,
                    &notes,
                    &folder,
                ),
                "003" => note(&name, &notes, &folder),
                "002" => {
                    let fields: Vec<&Value> = details
                        .get("sections")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .flat_map(|sec| sec.get("fields").and_then(Value::as_array).into_iter().flatten())
                        .collect();
                    let by_id = |id: &str| {
                        fields
                            .iter()
                            .find(|f| s(f.get("id")) == id)
                            .map(|f| one_password_value(f.get("value")))
                            .unwrap_or_default()
                    };
                    let address = fields
                        .iter()
                        .find_map(|f| f.get("value").and_then(|v| v.get("address")))
                        .cloned()
                        .unwrap_or(Value::Null);
                    card(
                        &name,
                        CardIn {
                            number: by_id("ccnum"),
                            expiry: by_id("expiry"),
                            cvc: by_id("cvv"),
                            holder: by_id("cardholder"),
                            address_line1: s(address.get("street")),
                            city: s(address.get("city")),
                            postal_code: s(address.get("zip")),
                            region: s(address.get("state")),
                            country: s(address.get("country")),
                            notes: notes.clone(),
                            ..CardIn::default()
                        },
                        &folder,
                    )
                }
                // Passwords (005) and API credentials (112) as logins without a username.
                "005" | "112" => {
                    let secret = details
                        .get("password")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_default();
                    login(&name, &s(overview.get("url")), "", &secret, "", &notes, &folder)
                }
                _ => None,
            };
            let url = s(overview.get("url"));
            let c = match category.as_str() {
                "001" | "005" | "112" => with_extra(c, SecretKind::Login, &name, &url, &folder, added),
                "003" => with_extra(c, SecretKind::Note, &name, "", &folder, added),
                _ => c.and_then(|c| with_extra(Some(c), SecretKind::Card, &name, "", &folder, added)),
            };
            push(&mut out, c)?;
        }
    }
    Ok(out)
}

// ── Live sources ────────────────────────────────────────────────────────────

/// Items and folders as listed by `bw serve` (`GET /list/object/items` and `/list/object/folders`:
/// `{"success": true, "data": {"data": [...]}}`). They have the shape of a Bitwarden JSON export.
pub fn bitwarden_serve(items: &[u8], folders: &[u8]) -> Result<Parsed, Error> {
    let list = |bytes: &[u8]| -> Result<Value, Error> {
        let v: Value = serde_json::from_slice(bytes).map_err(|_| bad("unreadable"))?;
        if v.get("success").and_then(Value::as_bool) != Some(true) {
            return Err(bad("unreadable"));
        }
        v.get("data")
            .and_then(|d| d.get("data"))
            .filter(|d| d.is_array())
            .cloned()
            .ok_or_else(|| bad("unreadable"))
    };
    let doc = Zeroizing::new(
        serde_json::to_vec(&json!({ "encrypted": false, "items": list(items)?, "folders": list(folders)? }))
            .map_err(|_| bad("unreadable"))?,
    );
    let mut out = bitwarden_json(&doc)?;
    out.format = Format::BitwardenServe;
    Ok(out)
}

/// Full items read from 1Password Connect (`GET /v1/vaults/{vault}/items/{item}`), with the name of
/// their vault. Logins, passwords, API credentials, secure notes and cards are kept.
pub fn one_password_connect(vaults: &[(String, Vec<Value>)]) -> Result<Parsed, Error> {
    let mut out = Parsed {
        format: Format::OnePasswordConnect,
        items: Vec::new(),
        skipped: 0,
    };
    for (vault, items) in vaults {
        for item in items {
            push(&mut out, one_password_connect_item(vault, item))?;
        }
    }
    Ok(out)
}

/// One full item read from 1Password Connect, or `None` when it is archived or of a kind the
/// vault does not keep (identities, documents...).
pub fn one_password_connect_item(vault: &str, item: &Value) -> Option<Candidate> {
    if s(item.get("state")).eq_ignore_ascii_case("archived") {
        return None;
    }
    let fields: Vec<&Value> = item
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let by_purpose = |p: &str| {
        fields
            .iter()
            .find(|f| s(f.get("purpose")) == p)
            .map(|f| s(f.get("value")))
            .unwrap_or_default()
    };
    let by_id = |id: &str| {
        fields
            .iter()
            .find(|f| s(f.get("id")) == id)
            .map(|f| s(f.get("value")))
            .unwrap_or_default()
    };
    let otp = fields
        .iter()
        .find(|f| s(f.get("type")) == "OTP")
        .map(|f| s(f.get("value")))
        .unwrap_or_default();
    let urls: Vec<&Value> = item
        .get("urls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let url = urls
        .iter()
        .find(|u| u.get("primary").and_then(Value::as_bool) == Some(true))
        .or_else(|| urls.first())
        .map(|u| s(u.get("href")))
        .unwrap_or_default();
    let name = s(item.get("title"));
    let notes = by_purpose("NOTES");
    let category = s(item.get("category"));
    let own: &[&str] = match category.as_str() {
        "CREDIT_CARD" => CARD_FIELDS_1P,
        "API_CREDENTIAL" => &["username", "credential"],
        _ => &[],
    };
    let added: Vec<(String, String)> = fields
        .iter()
        .filter(|f| s(f.get("purpose")).is_empty() && !own.contains(&s(f.get("id")).as_str()))
        .filter(|f| {
            matches!(
                s(f.get("type")).as_str(),
                "" | "STRING" | "CONCEALED" | "URL" | "EMAIL" | "PHONE"
            )
        })
        .map(|f| (s(f.get("label")), s(f.get("value"))))
        .collect();
    let c = match category.as_str() {
        "LOGIN" => login(
            &name,
            &url,
            &by_purpose("USERNAME"),
            &by_purpose("PASSWORD"),
            &otp,
            &notes,
            vault,
        ),
        "PASSWORD" => login(&name, &url, "", &by_purpose("PASSWORD"), &otp, &notes, vault),
        "API_CREDENTIAL" => login(
            &name,
            &url,
            &by_id("username"),
            &by_id("credential"),
            "",
            &notes,
            vault,
        ),
        "SECURE_NOTE" => note(&name, &notes, vault),
        "CREDIT_CARD" => card(
            &name,
            CardIn {
                number: by_id("ccnum"),
                expiry: by_id("expiry"),
                cvc: by_id("cvv"),
                holder: by_id("cardholder"),
                notes,
                ..CardIn::default()
            },
            vault,
        ),
        _ => None,
    };
    match category.as_str() {
        "LOGIN" | "PASSWORD" | "API_CREDENTIAL" => {
            with_extra(c, SecretKind::Login, &name, &url, vault, added)
        }
        "SECURE_NOTE" => with_extra(c, SecretKind::Note, &name, "", vault, added),
        _ => c.and_then(|c| with_extra(Some(c), SecretKind::Card, &name, "", vault, added)),
    }
}

/// Orders items so that a second read of an unchanged source gives the same indexes.
pub fn sort_stable(parsed: &mut Parsed) {
    parsed.items.sort_by_cached_key(|c| {
        (
            key_of(c.kind, &c.name, c.url.as_deref(), &c.fields),
            c.name.clone(),
            c.url.clone(),
        )
    });
}

/// A digest of what the preview showed (kinds, names, addresses, usernames; no secret), to refuse
/// an import when the source changed in between.
pub fn snapshot(parsed: &Parsed) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    for c in &parsed.items {
        h.update(key_of(c.kind, &c.name, c.url.as_deref(), &c.fields).as_bytes());
        h.update(c.name.as_bytes());
        h.update(c.url.as_deref().unwrap_or_default().as_bytes());
        h.update([0u8]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// ── CSV formats ─────────────────────────────────────────────────────────────

/// The custom fields of a Bitwarden CSV: a line each, `name: value`. A line without a name goes on with the
/// value before it.
fn csv_extra(column: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in column.lines() {
        match (line.split_once(": "), out.last_mut()) {
            (Some((name, value)), _) => out.push((name.to_owned(), value.to_owned())),
            (None, Some((_, value))) => {
                value.push('\n');
                value.push_str(line);
            }
            (None, None) => {}
        }
    }
    out
}

fn csv_items(text: &str, format: Option<Format>) -> Result<Parsed, Error> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|_| bad("unreadable"))?
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect();
    let has = |h: &str| headers.iter().any(|x| x == h);
    let format = match format {
        Some(f) => f,
        None if has("login_uri") => Format::BitwardenCsv,
        None if has("grouping") && has("extra") => Format::LastPassCsv,
        None if has("vault") && has("totp") && (has("email") || has("note")) => Format::ProtonPassCsv,
        None if has("title") => Format::OnePasswordCsv,
        None => return Err(bad("unknown_format")),
    };
    let col = |names: &[&str]| names.iter().find_map(|n| headers.iter().position(|h| h == n));
    let (name_c, url_c, user_c, pass_c, totp_c, notes_c, folder_c, type_c, email_c) = match format {
        Format::BitwardenCsv => (
            col(&["name"]),
            col(&["login_uri"]),
            col(&["login_username"]),
            col(&["login_password"]),
            col(&["login_totp"]),
            col(&["notes"]),
            col(&["folder"]),
            col(&["type"]),
            None,
        ),
        Format::LastPassCsv => (
            col(&["name"]),
            col(&["url"]),
            col(&["username"]),
            col(&["password"]),
            col(&["totp"]),
            col(&["extra"]),
            col(&["grouping"]),
            None,
            None,
        ),
        Format::ProtonPassCsv => (
            col(&["name"]),
            col(&["url"]),
            col(&["username"]),
            col(&["password"]),
            col(&["totp"]),
            col(&["note"]),
            col(&["vault"]),
            col(&["type"]),
            col(&["email"]),
        ),
        _ => (
            col(&["title", "name"]),
            col(&["url", "website", "urls"]),
            col(&["username"]),
            col(&["password"]),
            col(&["otpauth", "one-time password", "otp"]),
            col(&["notes", "notesplain"]),
            col(&["vault", "tags"]),
            None,
            None,
        ),
    };
    let mut out = Parsed {
        format,
        items: Vec::new(),
        skipped: 0,
    };
    for record in reader.records() {
        let r = record.map_err(|_| bad("unreadable"))?;
        let get = |c: Option<usize>| c.and_then(|i| r.get(i)).unwrap_or_default().to_owned();
        let kind = get(type_c).to_lowercase();
        let read = if format == Format::BitwardenCsv {
            csv_extra(&get(col(&["fields"])))
        } else {
            Vec::new()
        };
        let mut username = get(user_c);
        if username.trim().is_empty() {
            username = get(email_c);
        }
        let is_note = kind == "note" || (format == Format::LastPassCsv && get(url_c) == "http://sn");
        let c = if is_note {
            note(&get(name_c), &get(notes_c), &get(folder_c))
        } else if !kind.is_empty() && kind != "login" {
            None
        } else {
            login(
                &get(name_c),
                &get(url_c),
                &username,
                &get(pass_c),
                &get(totp_c),
                &get(notes_c),
                &get(folder_c),
            )
        };
        let (name, url, folder) = (get(name_c), get(url_c), get(folder_c));
        let c = if is_note {
            with_extra(c, SecretKind::Note, &name, "", &folder, read)
        } else if kind.is_empty() || kind == "login" {
            with_extra(c, SecretKind::Login, &name, &url, &folder, read)
        } else {
            c
        };
        push(&mut out, c)?;
    }
    Ok(out)
}

// ── Duplicates ──────────────────────────────────────────────────────────────

fn key_of(kind: SecretKind, name: &str, url: Option<&str>, fields: &Map<String, Value>) -> String {
    let host = url
        .and_then(|u| url::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    match kind {
        SecretKind::Login => format!(
            "login|{host}|{}|{}",
            fields
                .get("username")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_lowercase(),
            if host.is_empty() {
                name.to_lowercase()
            } else {
                String::new()
            }
        ),
        // The same card under another name is the same card.
        SecretKind::Card => {
            let n = fields.get("number").and_then(Value::as_str).unwrap_or_default();
            let last4 = n.get(n.len().saturating_sub(4)..).unwrap_or_default();
            let expiry = fields.get("expiry").and_then(Value::as_str).unwrap_or_default();
            format!("card|{last4}|{expiry}")
        }
        k => format!("{}|{}", k.as_str(), name.trim().to_lowercase()),
    }
}

type SealedRow = (Uuid, String, String, Value, i32, Vec<u8>, Vec<u8>);

/// Keys of the caller's own items, to spot duplicates. Opens them in memory without returning
/// anything secret; one audit entry records the check.
pub async fn existing(tx: &mut Tx, env: &Envelope, scope: Scope) -> Result<HashMap<String, Uuid>, Error> {
    let rows: Vec<SealedRow> = sqlx::query_as(
        "SELECT id, kind, name, metadata, key_version, wrapped_dek, ciphertext FROM secrets
         WHERE owner_user_id = app_user() AND kind IN ('login', 'api_key', 'note', 'totp', 'card')
           AND source_id IS NULL",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out = HashMap::new();
    for (id, kind, name, metadata, key_version, wrapped_dek, ciphertext) in rows {
        let Some(kind) = SecretKind::parse(&kind) else {
            continue;
        };
        let sealed = Sealed {
            key_version: key_version as u32,
            wrapped_dek,
            ciphertext,
        };
        let fields: Map<String, Value> = match env.open(scope.tenant_id, id, "secret.fields", &sealed) {
            Ok(plain) => serde_json::from_slice(&plain).unwrap_or_default(),
            Err(_) => continue,
        };
        let url = metadata.get("url").and_then(Value::as_str);
        out.insert(key_of(kind, &name, url, &fields), id);
    }
    Ok(out)
}

/// What the preview shows of one candidate: never its secrets.
#[derive(Debug, Clone, Serialize)]
pub struct PreviewItem {
    pub index: usize,
    pub kind: &'static str,
    pub name: String,
    pub url: Option<String>,
    pub username: Option<String>,
    pub has_password: bool,
    pub has_totp: bool,
    /// A card's brand and last four digits (ADR-0054).
    pub card: Option<Value>,
    pub tags: Vec<String>,
    /// Already in the vault (that item's id) …
    pub duplicate_of: Option<Uuid>,
    /// … or earlier in the same file.
    pub repeated: bool,
    /// Fixes made while reading (`totp_dropped`).
    pub notes: Vec<&'static str>,
}

pub fn preview(parsed: &Parsed, existing: &HashMap<String, Uuid>) -> Vec<PreviewItem> {
    let mut seen = HashSet::new();
    parsed
        .items
        .iter()
        .enumerate()
        .map(|(index, c)| {
            let key = key_of(c.kind, &c.name, c.url.as_deref(), &c.fields);
            let repeated = !seen.insert(key.clone());
            PreviewItem {
                index,
                kind: c.kind.as_str(),
                name: c.name.clone(),
                url: c.url.clone(),
                username: c
                    .fields
                    .get("username")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                has_password: c.fields.contains_key("password"),
                has_totp: c.fields.contains_key("totp"),
                card: (c.kind == SecretKind::Card)
                    .then(|| crate::cards::summary(&c.fields))
                    .flatten(),
                tags: c.tags.clone(),
                duplicate_of: existing.get(&key).copied(),
                repeated,
                notes: c.notes.clone(),
            }
        })
        .collect()
}

/// Imports the chosen candidates into a workspace. Returns how many were created.
pub async fn import(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    workspace_id: Uuid,
    parsed: Parsed,
    chosen: &HashSet<usize>,
) -> Result<usize, Error> {
    let format = parsed.format;
    let mut created = 0;
    for (index, c) in parsed.items.iter().enumerate() {
        if !chosen.contains(&index) {
            continue;
        }
        let fields = items::check_fields(c.kind, &Value::Object(c.fields.clone())).map_err(|_| {
            Error::new(
                ErrorKind::Validation,
                format!("Item {} could not be imported.", index + 1),
            )
        })?;
        let metadata = items::metadata_of(c.kind, c.url.as_deref(), &fields)?;
        let text = Zeroizing::new(serde_json::to_string(&fields).map_err(|_| bad("unreadable"))?);
        store::create(
            tx,
            env,
            scope,
            NewSecret {
                workspace_id,
                kind: c.kind,
                name: c.name.clone(),
                metadata,
                tags: c.tags.clone(),
                fields: text,
                expires_at: None,
                rotate_after: None,
            },
        )
        .await?;
        created += 1;
    }
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            metadata: json!({ "format": format.as_str(), "count": created }),
            ..AuditEntry::new("vault.import", "success")
        },
    )
    .await?;
    Ok(created)
}

// ── Export ──────────────────────────────────────────────────────────────────

/// A card network as Bitwarden names it.
fn bitwarden_brand(brand: &str) -> &'static str {
    match brand {
        "visa" => "Visa",
        "mastercard" => "Mastercard",
        "amex" => "Amex",
        "discover" => "Discover",
        "jcb" => "JCB",
        "diners" => "Diners Club",
        "unionpay" => "UnionPay",
        "maestro" => "Maestro",
        _ => "Other",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    BitwardenJson,
    Csv,
}

/// The caller's own items as an unencrypted Bitwarden JSON or CSV file (wiped when dropped).
pub async fn export(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    format: ExportFormat,
) -> Result<Zeroizing<String>, Error> {
    let rows: Vec<SealedRow> = sqlx::query_as(
        "SELECT id, kind, name, metadata, key_version, wrapped_dek, ciphertext FROM secrets
         WHERE owner_user_id = app_user() AND kind IN ('login', 'api_key', 'note', 'totp', 'card')
           -- Items of a connected password manager are already there (ADR-0048).
           AND source_id IS NULL
         ORDER BY lower(name), created_at",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let tags: HashMap<Uuid, Vec<String>> = sqlx::query_as::<_, (Uuid, Vec<String>)>(
        "SELECT id, tags FROM secrets WHERE owner_user_id = app_user()",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?
    .into_iter()
    .collect();
    let mut folders: Vec<String> = Vec::new();
    let mut items_json = Vec::new();
    let mut csv_out = csv::Writer::from_writer(Vec::new());
    let csv_err = |_| Error::new(ErrorKind::Internal, "The export could not be written.");
    csv_out
        .write_record([
            "folder",
            "favorite",
            "type",
            "name",
            "notes",
            "fields",
            "reprompt",
            "login_uri",
            "login_username",
            "login_password",
            "login_totp",
        ])
        .map_err(csv_err)?;
    for (id, kind, name, metadata, key_version, wrapped_dek, ciphertext) in rows {
        let sealed = Sealed {
            key_version: key_version as u32,
            wrapped_dek,
            ciphertext,
        };
        let plain = env.open(scope.tenant_id, id, "secret.fields", &sealed)?;
        let f: Map<String, Value> = serde_json::from_slice(&plain).unwrap_or_default();
        let get = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        let url = metadata
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let folder = tags.get(&id).and_then(|t| t.first()).cloned().unwrap_or_default();
        if !folder.is_empty() && !folders.contains(&folder) {
            folders.push(folder.clone());
        }
        let folder_id = folders
            .iter()
            .position(|x| *x == folder)
            .filter(|_| !folder.is_empty())
            .map(|i| format!("folder-{i}"));
        let added: Vec<(String, String)> = extra::pairs(&f)
            .map(|(n, v)| (n.to_owned(), v.to_owned()))
            .collect();
        let hidden = |fields: &[(String, String)]| -> Vec<Value> {
            let one = |(n, v): &(String, String)| json!({ "name": n, "value": v, "type": 1 });
            fields.iter().map(one).collect()
        };
        // A card (ADR-0054) as Bitwarden's type 3; CSV files have no card columns.
        if kind == "card" {
            let (month, year) = get("expiry")
                .split_once('/')
                .map(|(m, y)| (m.trim_start_matches('0').to_owned(), y.to_owned()))
                .unwrap_or_default();
            let address: Vec<String> = [
                "address_line1",
                "address_line2",
                "city",
                "postal_code",
                "region",
                "country",
            ]
            .iter()
            .map(|k| get(k))
            .filter(|v| !v.is_empty())
            .collect();
            let mut notes = get("notes");
            if !address.is_empty() {
                let line = format!("Billing address: {}", address.join(", "));
                notes = if notes.is_empty() {
                    line
                } else {
                    format!("{notes}\n{line}")
                };
            }
            let n = get("number");
            items_json.push(json!({
                "id": id,
                "folderId": folder_id,
                "type": 3,
                "name": name,
                "notes": if notes.is_empty() { Value::Null } else { Value::String(notes) },
                "favorite": false,
                "fields": hidden(&added),
                "login": null,
                "secureNote": null,
                "card": {
                    "cardholderName": get("holder"),
                    "brand": bitwarden_brand(crate::cards::brand(&n)),
                    "number": n,
                    "expMonth": month,
                    "expYear": year,
                    "code": get("cvc"),
                },
            }));
            continue;
        }
        // Bitwarden has logins and notes: an API key becomes a note with the key as a hidden field.
        let (login, notes, mut fields, password, username, totp) = match kind.as_str() {
            "login" => (
                true,
                get("notes"),
                Vec::new(),
                get("password"),
                get("username"),
                get("totp"),
            ),
            "totp" => (
                true,
                get("notes"),
                Vec::new(),
                String::new(),
                String::new(),
                get("secret"),
            ),
            "api_key" => (
                false,
                get("notes"),
                vec![("key".to_owned(), get("key"))],
                String::new(),
                String::new(),
                String::new(),
            ),
            _ => (
                false,
                get("text"),
                Vec::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
        };
        fields.extend(added);
        items_json.push(json!({
            "id": id,
            "folderId": folder_id,
            "type": if login { 1 } else { 2 },
            "name": name,
            "notes": if notes.is_empty() { Value::Null } else { Value::String(notes.clone()) },
            "favorite": false,
            "fields": hidden(&fields),
            "login": if login {
                json!({
                    "uris": if url.is_empty() { json!([]) } else { json!([{ "uri": url, "match": null }]) },
                    "username": username, "password": password, "totp": if totp.is_empty() { Value::Null } else { Value::String(totp.clone()) }
                })
            } else { Value::Null },
            "secureNote": if login { Value::Null } else { json!({ "type": 0 }) },
        }));
        let field_text = fields
            .iter()
            .map(|(n, v)| format!("{n}: {v}"))
            .collect::<Vec<_>>()
            .join("\n");
        csv_out
            .write_record([
                folder.as_str(),
                "",
                if login { "login" } else { "note" },
                name.as_str(),
                notes.as_str(),
                field_text.as_str(),
                "0",
                url.as_str(),
                username.as_str(),
                password.as_str(),
                totp.as_str(),
            ])
            .map_err(csv_err)?;
    }
    let count = items_json.len();
    let out = match format {
        ExportFormat::BitwardenJson => {
            let doc = json!({
                "encrypted": false,
                "folders": folders.iter().enumerate().map(|(i, n)| json!({ "id": format!("folder-{i}"), "name": n })).collect::<Vec<_>>(),
                "items": items_json,
            });
            Zeroizing::new(serde_json::to_string_pretty(&doc).map_err(|_| bad("unreadable"))?)
        }
        ExportFormat::Csv => {
            let bytes = Zeroizing::new(csv_out.into_inner().map_err(|_| bad("unreadable"))?);
            Zeroizing::new(String::from_utf8_lossy(&bytes).into_owned())
        }
    };
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            metadata: json!({ "format": if format == ExportFormat::Csv { "csv" } else { "bitwarden_json" }, "count": count }),
            ..AuditEntry::new("vault.export", "success")
        },
    )
    .await?;
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::io::Write;

    const KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

    fn field<'a>(c: &'a Candidate, k: &str) -> &'a str {
        c.fields.get(k).and_then(Value::as_str).unwrap_or_default()
    }

    #[test]
    fn bitwarden_json_logins_notes_folders_and_encrypted() {
        let doc = json!({
            "encrypted": false,
            "folders": [{ "id": "f1", "name": "Work" }],
            "items": [
                { "type": 1, "name": "Mail", "folderId": "f1", "notes": "n",
                  "login": { "uris": [{ "uri": "https://mail.example.test/x?y=1" }], "username": "ada", "password": "pw-1", "totp": KEY } },
                { "type": 2, "name": "Wifi", "notes": "code 1234" },
                { "type": 3, "name": "Card" },
                { "type": 1, "name": "Bad code", "login": { "username": "u", "password": "p", "totp": "nope" } }
            ]
        });
        let p = parse(doc.to_string().as_bytes(), None).unwrap();
        assert_eq!(p.format, Format::BitwardenJson);
        assert_eq!((p.items.len(), p.skipped), (3, 1));
        let mail = &p.items[0];
        assert_eq!((mail.kind, mail.name.as_str()), (SecretKind::Login, "Mail"));
        assert_eq!(mail.url.as_deref(), Some("https://mail.example.test/x"));
        assert_eq!(
            (
                field(mail, "username"),
                field(mail, "password"),
                field(mail, "totp")
            ),
            ("ada", "pw-1", KEY)
        );
        assert_eq!(mail.tags, vec!["work"]);
        assert_eq!(p.items[1].kind, SecretKind::Note);
        assert_eq!(p.items[2].notes, vec!["totp_dropped"]);
        let e = parse(br#"{"encrypted":true,"items":[]}"#, None).err().unwrap();
        assert_eq!(e.fields[0].code, "encrypted_export");
    }

    #[test]
    fn csv_formats_are_recognized() {
        let bw = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                  Work,,login,Mail,,,0,https://mail.example.test,ada,pw-1,\n,,note,Wifi,code 1234,,0,,,,\n";
        let p = parse(bw.as_bytes(), None).unwrap();
        assert_eq!(p.format, Format::BitwardenCsv);
        assert_eq!(
            p.items.iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![SecretKind::Login, SecretKind::Note]
        );

        let lp = "url,username,password,totp,extra,name,grouping,fav\n\
                  https://bank.example.test,ada,pw-2,,,Bank,Money,0\nhttp://sn,,,,secret text,Alarm,,0\n";
        let p = parse(lp.as_bytes(), None).unwrap();
        assert_eq!(p.format, Format::LastPassCsv);
        assert_eq!(p.items[1].kind, SecretKind::Note);
        assert_eq!(p.items[0].tags, vec!["money"]);

        let op = "Title,Url,Username,Password,OTPAuth,Notes\nShop,shop.example.test,ada,pw-3,,hi\n";
        let p = parse(op.as_bytes(), None).unwrap();
        assert_eq!(p.format, Format::OnePasswordCsv);
        assert_eq!(p.items[0].url.as_deref(), Some("https://shop.example.test/"));

        let pp = "name,url,email,username,password,note,totp,createTime,modifyTime,vault\n\
                  Forum,https://forum.example.test,ada@example.test,,pw-4,,,0,0,Personal\n";
        let p = parse(pp.as_bytes(), None).unwrap();
        assert_eq!(p.format, Format::ProtonPassCsv);
        assert_eq!(field(&p.items[0], "username"), "ada@example.test");

        assert_eq!(
            parse(b"a,b\n1,2\n", None).err().unwrap().fields[0].code,
            "unknown_format"
        );
    }

    fn zipped(name: &str, content: &[u8]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        w.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(content).unwrap();
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn zip_bombs_are_refused() {
        // 60 MiB of zeros deflate to a few dozen KiB: small enough to upload, too large to inflate.
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        w.start_file("export.data", opts).unwrap();
        let block = vec![0u8; 1024 * 1024];
        for _ in 0..60 {
            w.write_all(&block).unwrap();
        }
        let bomb = w.finish().unwrap().into_inner();
        assert!(bomb.len() < MAX_FILE);
        assert_eq!(parse(&bomb, None).err().unwrap().fields[0].code, "too_large");
    }

    #[test]
    fn archives_from_1password_and_proton() {
        let data = json!({ "accounts": [{ "vaults": [{ "attrs": { "name": "Private" }, "items": [
            { "categoryUuid": "001", "overview": { "title": "Git", "url": "https://git.example.test" },
              "details": { "loginFields": [ { "designation": "username", "value": "ada" }, { "designation": "password", "value": "pw-5" } ],
                           "sections": [ { "fields": [ { "value": { "totp": KEY } } ] } ] } },
            { "categoryUuid": "003", "overview": { "title": "Plan" }, "details": { "notesPlain": "text" } },
            { "categoryUuid": "002", "overview": { "title": "Card" }, "details": {} }
        ] }] }] });
        let p = parse(&zipped("export.data", data.to_string().as_bytes()), None).unwrap();
        assert_eq!(p.format, Format::OnePassword1pux);
        assert_eq!((p.items.len(), p.skipped), (2, 1));
        assert_eq!(field(&p.items[0], "totp"), KEY);

        let proton = json!({ "encrypted": false, "vaults": { "v1": { "name": "Personal", "items": [
            { "data": { "type": "login", "metadata": { "name": "Forum", "note": "" },
                        "content": { "itemEmail": "ada@example.test", "password": "pw-6", "urls": ["https://forum.example.test"], "totpUri": "" } } },
            { "data": { "type": "alias", "metadata": { "name": "Alias" }, "content": {} } }
        ] } } });
        let p = parse(
            &zipped("Proton Pass/data.json", proton.to_string().as_bytes()),
            None,
        )
        .unwrap();
        assert_eq!(p.format, Format::ProtonPassJson);
        assert_eq!((p.items.len(), p.skipped), (1, 1));
        assert_eq!(
            parse(&zipped("Proton Pass/data.pgp", b"x"), None)
                .err()
                .unwrap()
                .fields[0]
                .code,
            "encrypted_export"
        );
    }

    /// Cards are kept as cards (ADR-0054) by every format that has them, normalized, and the
    /// preview shows their brand and last digits only.
    #[test]
    fn cards_are_kept_from_every_format_that_has_them() {
        let bw = json!({ "encrypted": false, "items": [
            { "type": 3, "name": "Visa", "notes": "virtual",
              "card": { "cardholderName": "Ada Lovelace", "brand": "Visa", "number": "4111 1111 1111 1111",
                        "expMonth": "1", "expYear": "2030", "code": "123" } },
            { "type": 3, "name": "Broken", "card": { "number": "4111 1111 1111 1112" } }
        ] });
        let p = parse(bw.to_string().as_bytes(), None).unwrap();
        assert_eq!((p.items.len(), p.skipped), (1, 1));
        let c = &p.items[0];
        assert_eq!(c.kind, SecretKind::Card);
        assert_eq!(
            (
                field(c, "number"),
                field(c, "expiry"),
                field(c, "cvc"),
                field(c, "holder"),
                field(c, "notes")
            ),
            ("4111111111111111", "01/2030", "123", "Ada Lovelace", "virtual")
        );

        let data = json!({ "accounts": [{ "vaults": [{ "attrs": { "name": "Private" }, "items": [
            { "categoryUuid": "002", "overview": { "title": "Master" },
              "details": { "sections": [
                  { "fields": [
                      { "id": "cardholder", "value": { "string": "Ada Lovelace" } },
                      { "id": "ccnum", "value": { "creditCardNumber": "5555555555554444" } },
                      { "id": "cvv", "value": { "concealed": "321" } },
                      { "id": "expiry", "value": { "monthYear": 202911 } }
                  ] },
                  { "name": "address", "fields": [
                      { "id": "address", "value": { "address": { "street": "1 Main St", "city": "Paris", "zip": "75001", "state": "", "country": "fr" } } }
                  ] }
              ] } }
        ] }] }] });
        let p = parse(&zipped("export.data", data.to_string().as_bytes()), None).unwrap();
        let c = &p.items[0];
        assert_eq!(c.kind, SecretKind::Card);
        assert_eq!(
            (
                field(c, "number"),
                field(c, "expiry"),
                field(c, "cvc"),
                field(c, "city"),
                field(c, "country")
            ),
            ("5555555555554444", "11/2029", "321", "Paris", "FR")
        );

        let proton = json!({ "encrypted": false, "vaults": { "v1": { "name": "Personal", "items": [
            { "data": { "type": "creditCard", "metadata": { "name": "Amex", "note": "" },
                        "content": { "cardholderName": "Ada", "number": "378282246310005",
                                     "verificationNumber": "1234", "expirationDate": "2031-04", "pin": "0000" } } }
        ] } } });
        let p = parse(proton.to_string().as_bytes(), None).unwrap();
        let c = &p.items[0];
        assert_eq!(
            (c.kind, field(c, "number"), field(c, "expiry"), field(c, "cvc")),
            (SecretKind::Card, "378282246310005", "04/2031", "1234")
        );
        assert!(!c.fields.contains_key("pin"), "a PIN is never kept");

        let connect = json!({ "title": "Work card", "category": "CREDIT_CARD", "fields": [
            { "id": "cardholder", "value": "Ada" },
            { "id": "ccnum", "type": "CREDIT_CARD_NUMBER", "value": "4111111111111111" },
            { "id": "cvv", "type": "CONCEALED", "value": "999" },
            { "id": "expiry", "type": "MONTH_YEAR", "value": "203002" }
        ] });
        let c = one_password_connect_item("Work", &connect).unwrap();
        assert_eq!(
            (c.kind, field(&c, "expiry"), field(&c, "cvc")),
            (SecretKind::Card, "02/2030", "999")
        );

        let pv = preview(&p, &HashMap::new());
        assert_eq!(pv[0].card, Some(json!({ "brand": "amex", "last4": "0005" })));
        assert!(!serde_json::to_string(&pv).unwrap().contains("378282246310005"));
    }

    #[test]
    fn custom_fields_are_kept_from_every_format_that_has_them() {
        let held = |c: &Candidate| -> Vec<(String, String)> {
            extra::pairs(&c.fields)
                .map(|(n, v)| (n.to_owned(), v.to_owned()))
                .collect()
        };
        let two = |a: &str, b: &str, c: &str, d: &str| {
            vec![(a.to_owned(), b.to_owned()), (c.to_owned(), d.to_owned())]
        };

        // A linked field and a tick are not values.
        let bitwarden = json!({ "items": [
            { "type": 1, "name": "Bank", "login": { "username": "ada", "password": "pw" }, "fields": [
                { "name": "Customer number", "value": "42", "type": 0 },
                { "name": "Code", "value": "9876", "type": 1 },
                { "name": "Remember me", "value": "true", "type": 2 },
                { "name": "User", "value": null, "type": 3, "linkedId": 100 },
            ] },
            { "type": 2, "name": "App", "notes": "", "fields": [
                { "name": "key", "value": "k-1", "type": 1 },
                { "name": "Secret", "value": "s-1", "type": 1 },
            ] },
            { "type": 2, "name": "Two values", "fields": [
                { "name": "One", "value": "1", "type": 0 },
            ] },
            { "type": 4, "name": "Me", "fields": [{ "name": "One", "value": "1", "type": 0 }] },
        ] });
        let p = parse(bitwarden.to_string().as_bytes(), None).unwrap();
        assert_eq!((p.items.len(), p.skipped), (3, 1));
        assert_eq!(held(&p.items[0]), two("Customer number", "42", "Code", "9876"));
        assert_eq!(p.items[1].kind, SecretKind::ApiKey);
        assert_eq!(field(&p.items[1], "key"), "k-1");
        assert_eq!(held(&p.items[1]), [("Secret".to_owned(), "s-1".to_owned())]);
        assert_eq!(p.items[2].kind, SecretKind::Note);
        for c in &p.items {
            items::check_fields(c.kind, &Value::Object(c.fields.clone())).unwrap();
        }

        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                   ,,login,Bank,,\"Customer number: 42\nCode: 98\n76\",0,https://bank.example.test,ada,pw,\n";
        let p = parse(csv.as_bytes(), None).unwrap();
        assert_eq!(held(&p.items[0]), two("Customer number", "42", "Code", "98\n76"));

        let proton = json!({ "vaults": { "v1": { "name": "Work", "items": [ { "data": {
            "type": "login",
            "metadata": { "name": "Bank", "note": "" },
            "content": { "username": "ada", "password": "pw", "urls": [] },
            "extraFields": [
                { "fieldName": "Customer number", "type": "text", "data": { "content": "42" } },
                { "fieldName": "Code", "type": "hidden", "data": { "content": "9876" } },
                { "fieldName": "Other code", "type": "totp", "data": { "totpUri": "otpauth://x" } },
            ],
        } } ] } } });
        let p = parse(proton.to_string().as_bytes(), Some(Format::ProtonPassJson)).unwrap();
        assert_eq!(held(&p.items[0]), two("Customer number", "42", "Code", "9876"));

        let connect = json!({ "title": "X", "category": "API_CREDENTIAL", "fields": [
            { "id": "notesPlain", "type": "STRING", "purpose": "NOTES", "label": "notesPlain" },
            { "id": "username", "type": "STRING", "label": "username", "value": "ada" },
            { "id": "credential", "type": "CONCEALED", "label": "credential", "value": "k-1" },
            { "id": "a", "type": "STRING", "label": "Client ID", "value": "c-1" },
            { "id": "b", "type": "CONCEALED", "label": "Client secret", "value": "s-1" },
            { "id": "c", "type": "OTP", "label": "one-time password", "value": "GEZDGNBVGY3TQOJQ" },
        ] });
        let c = one_password_connect_item("Work", &connect).unwrap();
        assert_eq!(field(&c, "password"), "k-1");
        assert_eq!(held(&c), two("Client ID", "c-1", "Client secret", "s-1"));
    }

    #[test]
    fn previews_flag_duplicates_and_hide_passwords() {
        let lp = "url,username,password,totp,extra,name,grouping,fav\n\
                  https://bank.example.test,ada,pw-2,,,Bank,,0\nhttps://bank.example.test/login,ADA,pw-x,,,Bank again,,0\n";
        let p = parse(lp.as_bytes(), None).unwrap();
        let mut existing = HashMap::new();
        let id = Uuid::now_v7();
        existing.insert(
            key_of(
                SecretKind::Login,
                "x",
                Some("https://bank.example.test/"),
                &p.items[0].fields,
            ),
            id,
        );
        let pv = preview(&p, &existing);
        assert_eq!(pv[0].duplicate_of, Some(id));
        assert!(pv[1].repeated);
        assert!(pv[0].has_password);
        assert!(!serde_json::to_string(&pv).unwrap().contains("pw-2"));
    }
}
