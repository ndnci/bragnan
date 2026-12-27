//! Skills (§14, ADR-0019): procedures the agent follows when they fit the request. A skill is text
//! (instructions, plus the tools it expects to use) and it grants nothing: the person's tool
//! policies still decide every call. A skill folder's files (ADR-0053, `skill_files`) are read as
//! references or run as scripts in the code sandbox only, each run asked. Skills the agent
//! proposes or that come from a file wait for the person's review before the agent may use them.
//!
//! Files use the common `SKILL.md` shape: a front matter with `name` and `description` (plus
//! optional `tools`, `author`, `category`, `url`, `license`, `version`), then the instructions in Markdown.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

pub const MAX_FILE_BYTES: usize = 64 * 1024;
pub const MAX_NAME: usize = 64;
const MAX_INSTRUCTIONS: usize = 20_000;
const MAX_DESCRIPTION: usize = 500;
const MAX_TOOLS: usize = 20;
/// Bound on the skills described in the prompt (the agent loads one with `use_skill`).
pub const PROMPT_LIMIT: usize = 40;
/// Bound on the skills only named there: those that came with Bragnan, and what exceeds the first.
pub const PROMPT_NAMES: usize = 200;
/// What the front matter says about a skill besides its content, kept as its origin.
pub const ORIGIN: [&str; 6] = ["author", "category", "url", "license", "version", "kit"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    Review,
    Disabled,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Review => "review",
            Status::Disabled => "disabled",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "active" => Status::Active,
            "review" => Status::Review,
            _ => Status::Disabled,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Skill {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub tools: Vec<String>,
    /// `user`, `agent`, `import`, `bragnan` (shipped) or `catalog`.
    pub source: String,
    pub origin: Value,
    pub status: Status,
    pub version: i32,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub reviewed_at: Option<OffsetDateTime>,
    /// Who wrote the text it has now: `user`, `agent`, `import`, `bragnan` or `catalog` (ADR-0095).
    pub changed_by: String,
    pub change_reason: Option<String>,
    /// The earlier version this text was put back from.
    pub restored_from: Option<i32>,
    pub changed_at: OffsetDateTime,
}

/// What a skill says, before it is stored.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Draft {
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub tools: Vec<String>,
}

fn invalid(field: &str, code: &str) -> Error {
    Error::field(field, code)
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn valid_tool(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

impl Draft {
    /// Trims and checks every field; the error names the field.
    pub fn checked(mut self) -> Result<Self, Error> {
        self.name = self.name.trim().to_string();
        self.description = self.description.trim().to_string();
        self.instructions = self.instructions.trim().to_string();
        self.tools = self
            .tools
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        self.tools.sort();
        self.tools.dedup();
        if !valid_name(&self.name) {
            return Err(invalid("name", "invalid"));
        }
        if self.description.is_empty() || self.description.chars().count() > MAX_DESCRIPTION {
            return Err(invalid("description", "length"));
        }
        if self.instructions.is_empty() || self.instructions.chars().count() > MAX_INSTRUCTIONS {
            return Err(invalid("instructions", "length"));
        }
        if self.tools.len() > MAX_TOOLS || !self.tools.iter().all(|t| valid_tool(t)) {
            return Err(invalid("tools", "invalid"));
        }
        Ok(self)
    }
}

/// A `SKILL.md` file, read.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub draft: Draft,
    /// author, url, license, version when present, plus the file's sha256.
    pub origin: Value,
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

/// Reads a `SKILL.md`. Only a small, flat front matter is understood (`key: value`, lists as
/// `[a, b]` or `- a` lines); anything else in it is ignored.
pub fn parse(file: &str) -> Result<Parsed, Error> {
    let bad = |m: &str| Error::new(ErrorKind::Validation, format!("This is not a skill file: {m}"));
    if file.len() > MAX_FILE_BYTES {
        return Err(Error::new(
            ErrorKind::PayloadTooLarge,
            "A skill file is at most 64 KB.",
        ));
    }
    let text = file
        .strip_prefix('\u{feff}')
        .unwrap_or(file)
        .replace("\r\n", "\n");
    let rest = text
        .strip_prefix("---\n")
        .ok_or_else(|| bad("it must start with a front matter (---)"))?;
    let end = rest
        .find("\n---")
        .ok_or_else(|| bad("the front matter is not closed (---)"))?;
    let (front, body) = (&rest[..end], &rest[end + 4..]);
    let body = body.split_once('\n').map(|(_, b)| b).unwrap_or("");

    let mut fields: Vec<(String, Vec<String>)> = Vec::new();
    for line in front.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if let Some((_, values)) = fields.last_mut() {
                values.push(unquote(item));
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let values = if let Some(list) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            list.split(',').map(unquote).filter(|v| !v.is_empty()).collect()
        } else if value.is_empty() {
            Vec::new()
        } else {
            vec![unquote(value)]
        };
        fields.push((key.trim().to_ascii_lowercase(), values));
    }
    let one = |k: &str| {
        fields
            .iter()
            .find(|(key, _)| key == k)
            .and_then(|(_, v)| v.first().cloned())
    };
    let tools = fields
        .iter()
        .find(|(key, _)| key == "tools" || key == "allowed-tools")
        .map(|(_, v)| {
            v.iter()
                .flat_map(|s| s.split([',', ' ']))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let draft = Draft {
        name: one("name").ok_or_else(|| bad("it has no name"))?,
        description: one("description").ok_or_else(|| bad("it has no description"))?,
        instructions: body.to_string(),
        tools,
    }
    .checked()?;
    let mut origin = json!({ "sha256": hex(&Sha256::digest(file.as_bytes())) });
    for k in ORIGIN {
        if let Some(v) = one(k) {
            origin[k] = Value::String(v.chars().take(200).collect());
        }
    }
    Ok(Parsed { draft, origin })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn yaml_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// The skill as a `SKILL.md` file (provenance kept in the front matter).
pub fn export(skill: &Skill) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!("name: {}\n", skill.name));
    out.push_str(&format!("description: {}\n", yaml_string(&skill.description)));
    if !skill.tools.is_empty() {
        out.push_str(&format!("tools: [{}]\n", skill.tools.join(", ")));
    }
    for k in ORIGIN {
        if let Some(v) = skill.origin.get(k).and_then(Value::as_str) {
            out.push_str(&format!("{k}: {}\n", yaml_string(v)));
        }
    }
    out.push_str("---\n\n");
    out.push_str(&skill.instructions);
    out.push('\n');
    out
}

/// A skill as the database gives it.
#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    description: String,
    instructions: String,
    tools: Vec<String>,
    source: String,
    origin: Value,
    status: String,
    version: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    reviewed_at: Option<OffsetDateTime>,
    changed_by: String,
    change_reason: Option<String>,
    restored_from: Option<i32>,
    changed_at: OffsetDateTime,
}

const COLUMNS: &str = "id, name, description, instructions, tools, source, origin, status, version, \
                       created_at, updated_at, reviewed_at, changed_by, change_reason, restored_from, changed_at";

fn skill(r: Row) -> Skill {
    Skill {
        id: r.id,
        name: r.name,
        description: r.description,
        instructions: r.instructions,
        tools: r.tools,
        source: r.source,
        origin: r.origin,
        status: Status::parse(&r.status),
        version: r.version,
        created_at: r.created_at,
        updated_at: r.updated_at,
        reviewed_at: r.reviewed_at,
        changed_by: r.changed_by,
        change_reason: r.change_reason,
        restored_from: r.restored_from,
        changed_at: r.changed_at,
    }
}

fn taken(e: sqlx::Error) -> Error {
    match &e {
        sqlx::Error::Database(d) if d.is_unique_violation() => Error::field("name", "taken"),
        _ => db_err(e),
    }
}

/// The user's skills, by name.
pub async fn list(tx: &mut Tx) -> Result<Vec<Skill>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM skills ORDER BY name"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(skill).collect())
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Skill, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM skills WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.map(skill).ok_or_else(Error::not_found)
}

/// An active skill by name (what `use_skill` reads).
pub async fn active_by_name(tx: &mut Tx, name: &str) -> Result<Option<Skill>, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM skills WHERE name = $1 AND status = 'active'"
    )))
    .bind(name)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.map(skill))
}

/// The active skills as the prompt lists them. Every one described would cost thousands of tokens
/// per request: the person's own are, and those that came with Bragnan are only named.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Index {
    pub described: Vec<(String, String)>,
    pub named: Vec<String>,
}

impl Index {
    pub fn is_empty(&self) -> bool {
        self.described.is_empty() && self.named.is_empty()
    }
}

pub async fn index(tx: &mut Tx) -> Result<Index, Error> {
    let rows: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT name, description, source = 'bragnan' FROM skills WHERE status = 'active'
         ORDER BY 3, 1 LIMIT $1",
    )
    .bind((PROMPT_LIMIT + PROMPT_NAMES) as i64)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out = Index::default();
    for (name, description, shipped) in rows {
        if !shipped && out.described.len() < PROMPT_LIMIT {
            out.described.push((name, description));
        } else if out.named.len() < PROMPT_NAMES {
            out.named.push(name);
        }
    }
    Ok(out)
}

/// The active skills whose name or description has words of `query`, best first.
pub async fn search(tx: &mut Tx, query: &str) -> Result<Vec<(String, String)>, Error> {
    let words: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 2)
        .take(12)
        .map(str::to_owned)
        .collect();
    sqlx::query_as(
        "SELECT name, description FROM (
             SELECT name, description,
                    (SELECT count(*) FROM unnest($1::text[]) w
                     WHERE strpos(lower(name || ' ' || description), w) > 0) AS hits
             FROM skills WHERE status = 'active') s
         WHERE hits > 0 ORDER BY hits DESC, name LIMIT 8",
    )
    .bind(words)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Stores a skill. Written by the person, it is active at once; anything else waits for review.
pub async fn create(
    tx: &mut Tx,
    scope: Scope,
    draft: Draft,
    source: &str,
    origin: Value,
) -> Result<Skill, Error> {
    let d = draft.checked()?;
    let status = if source == "user" {
        Status::Active
    } else {
        Status::Review
    };
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO skills (id, tenant_id, user_id, name, description, instructions, tools, source, origin, status,
                             reviewed_at, changed_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, CASE WHEN $10 = 'active' THEN now() END, $8)
         RETURNING {COLUMNS}"
    )))
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&d.name)
    .bind(&d.description)
    .bind(&d.instructions)
    .bind(&d.tools)
    .bind(source)
    .bind(origin)
    .bind(status.as_str())
    .fetch_one(&mut **tx)
    .await
    .map_err(taken)?;
    Ok(skill(row))
}

/// Who gives a skill another text, and why.
struct By<'a> {
    who: &'static str,
    reason: Option<&'a str>,
    run_id: Option<Uuid>,
    restored_from: Option<i32>,
}

/// The person edits a skill: a new version, and their edit counts as a review.
pub async fn update(tx: &mut Tx, id: Uuid, draft: Draft) -> Result<Skill, Error> {
    let by = By {
        who: "user",
        reason: None,
        run_id: None,
        restored_from: None,
    };
    write(tx, id, draft, by).await
}

/// The person puts an earlier text back (ADR-0095).
pub(crate) async fn put_back(tx: &mut Tx, id: Uuid, draft: Draft, from: i32) -> Result<Skill, Error> {
    let by = By {
        who: "user",
        reason: None,
        run_id: None,
        restored_from: Some(from),
    };
    write(tx, id, draft, by).await
}

/// The agent's better text takes the place of the one a skill had (ADR-0095).
pub(crate) async fn revise(
    tx: &mut Tx,
    s: &Skill,
    draft: Draft,
    reason: Option<&str>,
    run_id: Option<Uuid>,
) -> Result<Skill, Error> {
    let by = By {
        who: "agent",
        reason,
        run_id,
        restored_from: None,
    };
    write(tx, s.id, draft, by).await
}

/// A skill the agent learned is used at once, without a review (ADR-0095).
pub(crate) async fn activate(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE skills SET status = 'active' WHERE id = $1 AND status = 'review'")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

async fn write(tx: &mut Tx, id: Uuid, draft: Draft, by: By<'_>) -> Result<Skill, Error> {
    let d = draft.checked()?;
    let before = get(tx, id).await?;
    if before.source == "bragnan"
        && (&before.description, &before.instructions, &before.tools)
            != (&d.description, &d.instructions, &d.tools)
    {
        crate::shipped_skills::edited(tx, id).await?;
    }
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE skills SET name = $2, description = $3, instructions = $4, tools = $5, version = version + 1,
                updated_at = now(), changed_by = $6, change_reason = $7, change_run_id = $8, restored_from = $9
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(&d.name)
    .bind(&d.description)
    .bind(&d.instructions)
    .bind(&d.tools)
    .bind(by.who)
    .bind(by.reason.map(|r| r.trim().chars().take(300).collect::<String>()))
    .bind(by.run_id)
    .bind(by.restored_from)
    .fetch_optional(&mut **tx)
    .await
    .map_err(taken)?;
    row.map(skill).ok_or_else(Error::not_found)
}

/// Puts other content in place of a skill's, with its new origin: it waits for review again.
pub async fn replace(tx: &mut Tx, id: Uuid, draft: &Draft, origin: &Value) -> Result<Skill, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE skills SET description = $2, instructions = $3, tools = $4, origin = $5, status = 'review',
                version = version + 1, updated_at = now(), changed_by = 'catalog', change_reason = NULL,
                change_run_id = NULL, restored_from = NULL
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(&draft.description)
    .bind(&draft.instructions)
    .bind(&draft.tools)
    .bind(origin)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.map(skill).ok_or_else(Error::not_found)
}

/// Approves (active), turns off (disabled) or back on a skill. Only the person calls this.
pub async fn set_status(tx: &mut Tx, id: Uuid, status: Status) -> Result<Skill, Error> {
    if status == Status::Review {
        return Err(invalid("status", "invalid"));
    }
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE skills SET status = $2, updated_at = now(),
                reviewed_at = CASE WHEN $2 = 'active' THEN now() ELSE reviewed_at END
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(status.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.map(skill).ok_or_else(Error::not_found)
}

pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let n = sqlx::query("DELETE FROM skills WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    const FILE: &str = "---\nname: weekly-review\ndescription: \"Review the week: tasks, calendar, notes\"\n\
                        tools:\n  - list_tasks\n  - create_task\nauthor: Ada\nlicense: CC-BY-4.0\n---\n\n\
                        1. List open tasks.\n2. Ask what to carry over.\n";

    #[test]
    fn reads_a_skill_file() {
        let p = parse(FILE).unwrap();
        assert_eq!(p.draft.name, "weekly-review");
        assert_eq!(p.draft.description, "Review the week: tasks, calendar, notes");
        assert_eq!(p.draft.tools, vec!["create_task", "list_tasks"]);
        assert!(p.draft.instructions.starts_with("1. List open tasks."));
        assert_eq!(p.origin["author"], "Ada");
        assert_eq!(p.origin["license"], "CC-BY-4.0");
        assert_eq!(p.origin["sha256"].as_str().unwrap().len(), 64);
        let inline = parse("---\nname: a\ndescription: b\ntools: [recall, remember]\n---\nDo it.").unwrap();
        assert_eq!(inline.draft.tools, vec!["recall", "remember"]);
    }

    #[test]
    fn refuses_what_is_not_a_skill() {
        assert!(parse("just text").is_err());
        assert!(parse("---\nname: a\n").is_err(), "unclosed");
        assert!(parse("---\ndescription: b\n---\nx").is_err(), "no name");
        assert!(parse("---\nname: Bad Name\ndescription: b\n---\nx").is_err());
        assert!(
            parse("---\nname: a\ndescription: b\n---\n").is_err(),
            "no instructions"
        );
        assert!(parse("---\nname: a\ndescription: b\ntools: [rm -rf]\n---\nx").is_err());
        assert!(
            parse(&format!(
                "---\nname: a\ndescription: b\n---\n{}",
                "x".repeat(70_000)
            ))
            .is_err()
        );
    }

    #[test]
    fn export_reads_back_the_same() {
        let p = parse(FILE).unwrap();
        let s = Skill {
            id: Uuid::nil(),
            name: p.draft.name.clone(),
            description: p.draft.description.clone(),
            instructions: p.draft.instructions.clone(),
            tools: p.draft.tools.clone(),
            source: "import".into(),
            origin: p.origin.clone(),
            status: Status::Active,
            version: 1,
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
            reviewed_at: None,
            changed_by: "import".into(),
            change_reason: None,
            restored_from: None,
            changed_at: OffsetDateTime::UNIX_EPOCH,
        };
        let again = parse(&export(&s)).unwrap();
        assert_eq!(again.draft, p.draft);
        assert_eq!(again.origin["author"], "Ada");
    }
}
