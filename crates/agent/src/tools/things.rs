//! What the user has in Bragnan, by its address (ADR-0277): `find_things` says what is behind an address they paste, or finds
//! something by its name; `delete_things` deletes what they name, several at once, through the same functions as the
//! screens.
//!
//! An address is only a name for something: the policies of the database decide what exists for the person who asks,
//! and what belongs to somebody else is not found. The value of a secret is never read here.
//!
//! What is deleted for good is shown first by its name, with what uses it, and asks every time; files and folders go
//! to the trash. [`SORTS`] says for each address of the app how it is read and what deletes it: a test compares it with
//! `contracts/app-routes.json`.

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::app_links;
use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Effect, Refusal, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::autonomy::Stake;
use crate::said::Said;

pub const FIND: &str = "find_things";
pub const DELETE: &str = "delete_things";

/// Looked at, or deleted, in one call: the person reads the whole list before.
const MAX_AT_ONCE: usize = 30;
/// Things of one name given back, for each sort.
const NAMED: i64 = 8;

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(FindThings), Arc::new(DeleteThings)]
}

/// How something is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// For good, by this tool.
    Good,
    /// To the trash, by this tool.
    Trash,
    /// Not by this tool: what does it, or why nothing here does.
    Elsewhere(&'static str),
}

/// One sort of thing that has an address.
struct Sort {
    /// What the model calls it.
    word: &'static str,
    /// Its address, `{}` for what names it.
    path: &'static str,
    /// The addresses of the app that are about it.
    paths: &'static [&'static str],
    /// `id`, `name` and `facts` of all of them that the person can see. Never a secret.
    rows: &'static str,
    /// Found by its name too.
    named: bool,
    /// Whether what names it is a UUID.
    uuid: bool,
    deleted: Way,
}

const SORTS: [Sort; 25] = [
    Sort {
        word: "request",
        path: "/requests/{}",
        paths: &[
            "/requests/{id}",
            "/requests/{id}/details",
            "/requests/{id}/answer",
            "/requests/{id}/compare",
            "/requests/{id}/helpers",
            "/requests/{id}/helpers/{helper}",
            "/activity/{id}",
        ],
        rows: "SELECT r.id, left(regexp_replace(m.content, '\\s+', ' ', 'g'), 200) AS name,
                      jsonb_build_object('status', r.status, 'asked_at', r.created_at, 'topic', c.title,
                                         'topic_address', '/memory/topics/' || r.context_id) AS facts
               FROM runs r LEFT JOIN messages m ON m.id = r.input_message_id
                    LEFT JOIN contexts c ON c.id = r.context_id WHERE r.user_id = app_user()",
        named: false,
        uuid: true,
        deleted: Way::Elsewhere("delete_requests deletes it, with its identifier"),
    },
    Sort {
        word: "page",
        path: "/pages/{}",
        paths: &["/pages/{id}"],
        rows: "SELECT p.id, p.name,
                      jsonb_build_object('widgets', (SELECT count(*) FROM page_tiles t WHERE t.page_id = p.id),
                        'used_by', (SELECT jsonb_agg(u.name ORDER BY u.name) FROM (
                            SELECT coalesce(o.display_name, w.name) AS name FROM page_shares s
                                   LEFT JOIN users o ON o.id = s.user_id LEFT JOIN workspaces w ON w.id = s.workspace_id
                                  WHERE s.page_id = p.id
                            UNION SELECT '/page/' || w.slug FROM public_pages w WHERE w.page_id = p.id) u)) AS facts
               FROM pages p WHERE p.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "home",
        path: "/home/{}",
        paths: &["/home/{id}"],
        rows: "SELECT h.id, h.name,
                      jsonb_build_object('own', h.user_id = app_user(),
                        'systems', (SELECT count(*) FROM home_hubs b WHERE b.home_id = h.id)) AS facts
               FROM homes h",
        named: true,
        uuid: true,
        deleted: Way::Elsewhere("only the user deletes a home, on its screen: Settings → This home"),
    },
    Sort {
        word: "subject of the inbox",
        path: "/inbox/{}",
        paths: &["/inbox/{id}"],
        rows: "SELECT s.id, coalesce(s.name, s.key) AS name, jsonb_build_object('delivery', s.delivery) AS facts
               FROM subjects s WHERE s.user_id = app_user()",
        named: false,
        uuid: true,
        deleted: Way::Elsewhere("a subject stays: the user can mute it on its screen"),
    },
    Sort {
        word: "folder",
        path: "/files/folders/{}",
        paths: &["/files/folders/{id}"],
        rows: "SELECT d.id, d.name,
                      jsonb_build_object('in_trash', d.deleted_at IS NOT NULL,
                        'in', (SELECT u.name FROM folders u WHERE u.id = d.parent_id),
                        'files', (SELECT count(*) FROM files f WHERE f.folder_id = d.id AND f.deleted_at IS NULL),
                        'folders', (SELECT count(*) FROM folders i WHERE i.parent_id = d.id AND i.deleted_at IS NULL)) AS facts
               FROM folders d",
        named: true,
        uuid: true,
        deleted: Way::Trash,
    },
    Sort {
        word: "drive",
        path: "/files/drives/{}",
        paths: &["/files/drives/{id}", "/files/drives/{id}/{trail...}"],
        rows: "SELECT d.id, d.label AS name, jsonb_build_object('service', d.kind, 'status', d.status) AS facts
               FROM drives d",
        named: true,
        uuid: true,
        deleted: Way::Elsewhere(
            "the user disconnects a drive themselves in /account/drives; drive_delete deletes a file in it",
        ),
    },
    Sort {
        word: "file",
        path: "/files/{}",
        paths: &["/files/{id}", "/files/{id}/edit"],
        rows: "SELECT f.id, f.name,
                      jsonb_build_object('in_trash', f.deleted_at IS NOT NULL, 'type', f.mime, 'bytes', f.size,
                        'version', f.current_version, 'changed_at', f.updated_at,
                        'in', (SELECT u.name FROM folders u WHERE u.id = f.folder_id)) AS facts
               FROM files f",
        named: true,
        uuid: true,
        deleted: Way::Trash,
    },
    Sort {
        word: "topic",
        path: "/memory/topics/{}",
        paths: &["/memory/topics/{id}"],
        rows: "SELECT c.id, c.title AS name,
                      jsonb_build_object('last_active_at', c.last_active_at, 'archived', c.archived_at IS NOT NULL,
                                         'summary', c.summary) AS facts
               FROM contexts c WHERE c.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Elsewhere("the user forgets a whole topic themselves, on its screen, where they choose what goes with it"),
    },
    Sort {
        word: "space",
        path: "/memory/knowledge/{}",
        paths: &[
            "/memory/knowledge/{id}",
            "/spaces/{id}",
            "/spaces/{id}/automations",
            "/spaces/{id}/settings",
        ],
        rows: "SELECT w.id, w.name, jsonb_build_object('kind', w.kind) AS facts
               FROM workspaces w WHERE w.id = ANY (app_workspaces())",
        named: true,
        uuid: true,
        deleted: Way::Elsewhere("a space holds what several people have: whoever runs it does that in /account/people"),
    },
    Sort {
        word: "conversation of a shared space",
        path: "/spaces/conversations/{}",
        paths: &["/spaces/conversations/{id}"],
        rows: "SELECT t.id, t.title AS name, jsonb_build_object('space', w.name, 'updated_at', t.updated_at) AS facts
               FROM space_threads t JOIN workspaces w ON w.id = t.workspace_id",
        named: true,
        uuid: true,
        deleted: Way::Elsewhere("it goes for everybody in the space: the user deletes it themselves, on its screen"),
    },
    Sort {
        word: "person",
        path: "/memory/people/{}",
        paths: &["/memory/people/{id}"],
        rows: "SELECT e.id, e.name,
                      jsonb_build_object('kind', e.kind, 'yours', e.user_id = app_user(), 'description', e.description,
                        'remembered', (SELECT count(*) FROM memory_items i WHERE i.subject_id = e.id)) AS facts
               FROM entities e",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "vault item",
        path: "/vault/{}",
        paths: &["/vault/{id}"],
        rows: "SELECT s.id, s.name,
                      jsonb_build_object('kind', s.kind, 'site', s.metadata->>'url', 'yours', s.owner_user_id = app_user(),
                        'from_password_manager', s.source_id IS NOT NULL, 'last_used_at', s.last_used_at,
                        'expires_at', s.expires_at,
                        'used_by', (SELECT jsonb_agg(u.name ORDER BY u.name) FROM (
                            SELECT a.name FROM api_connections a WHERE a.secret_id = s.id
                            UNION SELECT o.name FROM automation_sign_ins g JOIN automations o ON o.id = g.automation_id
                                  WHERE g.secret_id = s.id) u)) AS facts
               FROM secrets s WHERE s.kind IN ('login', 'api_key', 'note', 'totp', 'card')",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "task",
        path: "/tasks/{}",
        paths: &["/tasks/{id}"],
        rows: "SELECT t.id, t.title AS name,
                      jsonb_build_object('status', t.status, 'due_at', t.due_at, 'notes', left(t.notes, 500)) AS facts
               FROM tasks t",
        named: true,
        uuid: true,
        deleted: Way::Elsewhere("delete_task deletes it, with its identifier"),
    },
    Sort {
        word: "row of a table",
        path: "/tables/{}",
        paths: &["/tables/{id}/rows/{row}"],
        rows: "SELECT r.id, t.name, jsonb_build_object('table', t.id, 'cells', r.cells) AS facts
               FROM data_rows r JOIN data_tables t ON t.id = r.table_id",
        named: false,
        uuid: true,
        deleted: Way::Elsewhere("delete_rows deletes it, with its table and its identifier"),
    },
    Sort {
        word: "view of a table",
        path: "/tables/{}",
        paths: &["/tables/{id}/views/{view}"],
        rows: "SELECT v.id, v.name, jsonb_build_object('table', v.table_id, 'kind', v.kind) AS facts FROM data_views v",
        named: false,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "table",
        path: "/tables/{}",
        paths: &["/tables/{id}"],
        rows: "SELECT t.id, t.name,
                      jsonb_build_object('description', t.description, 'archived', t.archived_at IS NOT NULL,
                        'rows', (SELECT count(*) FROM data_rows r WHERE r.table_id = t.id),
                        'columns', (SELECT jsonb_object_agg(f.key, f.name) FROM data_fields f WHERE f.table_id = t.id),
                        'used_by', (SELECT jsonb_agg(DISTINCT o.name) FROM data_fields f JOIN data_tables o ON o.id = f.table_id
                                    WHERE f.kind = 'row' AND f.options->>'table_id' = t.id::text AND o.id <> t.id)) AS facts
               FROM data_tables t",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "automation",
        path: "/automations/{}",
        paths: &["/automations/{id}", "/automations/{id}/ask"],
        rows: "SELECT a.id, a.name,
                      jsonb_build_object('status', a.status, 'purpose', a.purpose, 'goal', a.goal, 'next_run_at', a.next_run_at,
                                         'schedule', a.schedule) AS facts
               FROM automations a WHERE a.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "draft of an app",
        path: "/apps/drafts/{}",
        paths: &["/apps/drafts/{id}"],
        rows: "SELECT d.id, coalesce(d.app_id, 'an app without a name yet') AS name,
                      jsonb_build_object('version', d.version, 'changed_at', d.updated_at) AS facts
               FROM app_drafts d WHERE d.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "app",
        path: "/apps/{}",
        paths: &["/apps/{app}", "/apps/{app}/open"],
        rows: "SELECT i.app_id AS id, coalesce(p.manifest->'name'->>'en', p.manifest->>'name', i.app_id) AS name,
                      jsonb_build_object('version', p.version, 'on', i.enabled) AS facts
               FROM app_installs i JOIN app_packages p ON p.checksum = i.checksum WHERE i.user_id = app_user()",
        named: true,
        uuid: false,
        deleted: Way::Good,
    },
    Sort {
        word: "pack",
        path: "/skills/packs/{}",
        paths: &["/skills/packs/{word}"],
        rows: "SELECT p.slug AS id, p.name, jsonb_build_object('version', p.version, 'added_at', p.installed_at) AS facts
               FROM packs p WHERE p.user_id = app_user()",
        named: true,
        uuid: false,
        deleted: Way::Good,
    },
    Sort {
        word: "skill",
        path: "/skills/{}",
        paths: &["/skills/{id}"],
        rows: "SELECT s.id, s.name,
                      jsonb_build_object('description', s.description, 'status', s.status, 'from', s.source) AS facts
               FROM skills s WHERE s.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "model that was taught",
        path: "/account/training/taught/{}",
        paths: &["/account/training/taught/{id}"],
        rows: "SELECT t.id, t.name, jsonb_build_object('status', t.status, 'task', t.task) AS facts
               FROM teachings t WHERE t.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "robot",
        path: "/account/training/robots/{}",
        paths: &["/account/training/robots/{id}"],
        rows: "SELECT r.id, r.name, jsonb_build_object('status', r.status, 'task', r.task) AS facts
               FROM robots r WHERE r.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "trained model",
        path: "/account/training/{}",
        paths: &["/account/training/{id}"],
        rows: "SELECT t.id, t.name, jsonb_build_object('status', t.status, 'from_file', t.file_name) AS facts
               FROM trainings t WHERE t.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Good,
    },
    Sort {
        word: "computer",
        path: "/account/computers/{}",
        paths: &["/account/computers/{id}"],
        rows: "SELECT c.id, coalesce(s.device_name, c.system) AS name,
                      jsonb_build_object('system', c.system, 'paused', c.paused, 'seen_at', c.seen_at) AS facts
               FROM computers c JOIN sessions s ON s.id = c.id WHERE c.user_id = app_user()",
        named: true,
        uuid: true,
        deleted: Way::Elsewhere("the user disconnects a computer themselves, on its screen"),
    },
];

/// Addresses with something in them that is not one of [`SORTS`], and what the model is told instead.
const OTHERS: [(&str, &str); 7] = [
    (
        "/skills/catalog/{app}",
        "a skill of the catalog: skill_catalog_search reads it",
    ),
    (
        "/calendar/day/{date}",
        "a day of the calendar: the tools of the calendar read it",
    ),
    (
        "/calendar/week/{date}",
        "a week of the calendar: the tools of the calendar read it",
    ),
    (
        "/calendar/month/{date}",
        "a month of the calendar: the tools of the calendar read it",
    ),
    (
        "/account/import/conversations/{id}",
        "a conversation imported from another assistant: recall searches what was in it",
    ),
    (
        "/p/{address}",
        "an app that somebody put on the web: anyone with the address opens it",
    ),
    (
        "/page/{address}",
        "a page that somebody put on the web: anyone with the address opens it",
    ),
];

/// What an address names.
#[derive(Debug, Clone, PartialEq)]
struct Named {
    sort: usize,
    id: String,
    /// The address without what is around it, as it is written back.
    path: String,
    /// After `#`: the column of a table.
    part: Option<String>,
}

impl Named {
    fn sort(&self) -> &'static Sort {
        &SORTS[self.sort]
    }

    /// Whether it goes to the trash, from where it can come back.
    fn to_trash(&self) -> bool {
        self.part.is_none() && self.sort().deleted == Way::Trash
    }
}

/// The path of an address of the app: `https://…/vault/ID?x#y`, `/vault/ID`, with what follows `#`.
fn path_of(text: &str) -> Option<(String, Option<String>)> {
    let text = text
        .trim()
        .trim_matches(|c| matches!(c, '<' | '>' | '(' | ')' | '"' | '`' | ',' | ';' | '.'));
    let path = match text.split_once("://") {
        Some(("http" | "https", rest)) => &rest[rest.find('/')?..],
        Some(_) => return None,
        None => text,
    };
    let (path, part) = match path.split_once('#') {
        Some((path, part)) => (path, Some(part.to_owned()).filter(|p| !p.is_empty())),
        None => (path, None),
    };
    let path = path.split('?').next().unwrap_or_default().trim_end_matches('/');
    (app_links::known(path) || path.starts_with("/p/")).then(|| (path.to_owned(), part))
}

/// Whether `path` is an address of the pattern `of`, and the last thing it names in it.
fn fits<'a>(path: &'a str, of: &str) -> Option<&'a str> {
    let (parts, pattern): (Vec<&str>, Vec<&str>) = (path.split('/').collect(), of.split('/').collect());
    let trail = pattern.last() == Some(&"{trail...}");
    if parts.len() < pattern.len() || (!trail && parts.len() != pattern.len()) {
        return None;
    }
    let mut id = None;
    for (want, part) in pattern.iter().zip(&parts) {
        match *want {
            "{trail...}" => {}
            w if w.starts_with('{') => id = Some(*part),
            w if w == *part => {}
            _ => return None,
        }
    }
    id
}

fn named(text: &str) -> Result<Named, String> {
    let Some((path, part)) = path_of(text) else {
        return Err(format!(
            "`{text}` is not the address of something in Bragnan. {FIND} gives the address of what has this name."
        ));
    };
    // A screen has no name in it: `/files/trash` is no file.
    let sorts = SORTS.iter().enumerate().filter(|_| !app_links::is_screen(&path));
    for (sort, s) in sorts {
        for pattern in s.paths {
            if let Some(id) = fits(&path, pattern) {
                let part = part.clone().filter(|_| s.word == "table");
                let id = match uuid_of(id) {
                    Some(id) if s.uuid => id.to_string(),
                    None if !s.uuid => id.to_owned(),
                    _ => continue,
                };
                return Ok(Named { sort, id, path, part });
            }
        }
    }
    let what = OTHERS
        .iter()
        .find(|(pattern, _)| fits(&path, pattern).is_some())
        .map_or("a screen, not something the user has", |(_, what)| what);
    Err(format!("{path} is {what}."))
}

fn uuid_of(text: &str) -> Option<Uuid> {
    Uuid::parse_str(text).ok()
}

/// Whether a text holds the address of something in Bragnan: these tools are then offered with it.
pub(crate) fn mentioned(text: &str) -> bool {
    text.split_whitespace()
        .filter(|w| w.contains('/'))
        .any(|w| named(w.rsplit("](").next().unwrap_or(w)).is_ok())
}

/// Something that exists, for the person who asks.
struct Found {
    at: Named,
    name: String,
    facts: Value,
}

impl Found {
    fn says(&self, fact: &str) -> bool {
        self.facts[fact].as_bool() == Some(true)
    }

    fn used_by(&self) -> Vec<&str> {
        self.facts["used_by"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }

    fn told(&self) -> String {
        let mut out = format!("- {} “{}” · {}", self.at.sort().word, self.name, self.at.path);
        if let Some(id) = uuid_of(&self.at.id) {
            out.push_str(&format!(" · ID {id}"));
        }
        for (fact, value) in self.facts.as_object().into_iter().flatten() {
            let value = match value {
                Value::Null | Value::Bool(false) => continue,
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            out.push_str(&format!("\n  {}: {value}", fact.replace('_', " ")));
        }
        out
    }
}

async fn read(tx: &mut Tx, at: Named) -> Result<Option<Found>, Error> {
    let sort = at.sort();
    let key = if sort.uuid { "$1::uuid" } else { "$1" };
    let found: Option<(Option<String>, Value)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT x.name, jsonb_strip_nulls(x.facts) FROM ({}) x WHERE x.id = {key}",
        sort.rows
    )))
    .bind(&at.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((name, facts)) = found else {
        return Ok(None);
    };
    let mut found = Found {
        name: name.unwrap_or_else(|| "without a name".into()),
        facts,
        at,
    };
    if let Some(column) = &found.at.part {
        let Some(name) = found.facts["columns"][column.as_str()]
            .as_str()
            .map(str::to_owned)
        else {
            return Ok(None);
        };
        found.facts = json!({ "table": found.name });
        found.name = name;
    }
    Ok(Some(found))
}

/// What has this name, or holds it, the exact ones first.
async fn search(tx: &mut Tx, name: &str, word: Option<&str>) -> Result<Vec<Found>, Error> {
    let like = format!(
        "%{}%",
        name.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
    );
    let mut out = Vec::new();
    for (sort, s) in SORTS.iter().enumerate() {
        if !s.named || word.is_some_and(|w| w != s.word) {
            continue;
        }
        let rows: Vec<(String, String, Value)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT x.id::text, x.name, jsonb_strip_nulls(x.facts) FROM ({}) x WHERE x.name ILIKE $1
             ORDER BY lower(x.name) <> lower($2), x.name LIMIT {NAMED}",
            s.rows
        )))
        .bind(&like)
        .bind(name)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        out.extend(rows.into_iter().map(|(id, name, facts)| Found {
            at: Named {
                sort,
                path: s.path.replace("{}", &id),
                id,
                part: None,
            },
            name,
            facts,
        }));
    }
    Ok(out)
}

fn addresses(args: &Value) -> Vec<&str> {
    let mut seen = BTreeSet::new();
    args["addresses"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|a| seen.insert(*a))
        .collect()
}

// ── find_things ─────────────────────────────────────────────────────────────

static FIND_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: FIND,
    title: "Find something by its address or name",
    description: "Says what is behind an address of this Bragnan that the user pasted (https://…/vault/ID, /tasks/ID, \
                  /files/ID…), or finds what they have by its name: vault items (never their secrets), files, folders, \
                  tasks, tables, pages, automations, skills, packs, apps, people, topics, drives, computers. Gives its \
                  kind, name, address, identifier and what uses it. The identifier in an address is the one other \
                  tools take. To delete what it found, use delete_things.",
    parameters: json!({
        "type": "object",
        "properties": {
            "addresses": {
                "type": "array",
                "items": { "type": "string", "maxLength": 500 },
                "maxItems": MAX_AT_ONCE,
                "description": "Whole addresses, or what follows the domain."
            },
            "name": { "type": "string", "maxLength": 200, "description": "Without an address: its name, or a part of it." },
            "kind": {
                "type": "string",
                "enum": SORTS.iter().filter(|s| s.named).map(|s| s.word).collect::<Vec<_>>(),
                "description": "With a name: only this kind."
            }
        },
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

struct FindThings;

impl Tool for FindThings {
    fn def(&self) -> &ToolDef {
        &FIND_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let asked = addresses(&args);
            let name = args["name"].as_str().map(str::trim).filter(|n| !n.is_empty());
            if asked.is_empty() && name.is_none() {
                return Err(ToolError::Invalid("give addresses, or a name".into()));
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let (mut found, mut lines) = (0, Vec::new());
            for text in asked {
                match named(text) {
                    Err(why) => lines.push(format!("- {why}")),
                    Ok(at) => {
                        let path = at.path.clone();
                        match read(&mut tx, at).await? {
                            Some(thing) => {
                                found += 1;
                                lines.push(thing.told());
                            }
                            None => lines.push(format!(
                                "- {path}: nothing of the user is there. It was deleted, or it is not theirs."
                            )),
                        }
                    }
                }
            }
            if let Some(name) = name {
                let things = search(&mut tx, name, args["kind"].as_str()).await?;
                if things.is_empty() {
                    lines.push(format!("- Nothing of the user is named “{name}”."));
                }
                found += things.len();
                lines.extend(things.iter().map(Found::told));
            }
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: lines.join("\n"),
                summary: said!("Found {found} thing(s) in Bragnan.", found = found),
                subject: None,
            })
        })
    }
}

// ── delete_things ───────────────────────────────────────────────────────────

static DELETE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: DELETE,
    title: "Delete things",
    description: "Deletes what the user asks to delete, one or several at once: vault items, automations, tables, their \
                  views, columns of a table (/tables/ID#key), pages, people, skills, packs, apps and their drafts, trained \
                  models and robots; files and folders go to the trash. \
                  Take the addresses from find_things or from the user, and never add one they did not ask for. They \
                  see the names and what uses each, and answer first: call it at once, without asking them in words before. All of \
                  it is deleted, or nothing.",
    parameters: json!({
        "type": "object",
        "properties": {
            "addresses": {
                "type": "array",
                "items": { "type": "string", "maxLength": 500 },
                "minItems": 1,
                "maxItems": MAX_AT_ONCE
            }
        },
        "required": ["addresses"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(60),
    internal: false,
    core: false,
});

/// What a call puts at stake: a secret that is gone may lock somebody out of an account, so nobody but the person
/// answers for it; the trash gives back what it takes.
pub(crate) fn stake(args: Option<&Value>) -> Option<Stake> {
    let Some(args) = args else {
        return Some(Stake::Erase);
    };
    let all: Vec<Named> = addresses(args)
        .into_iter()
        .filter_map(|a| named(a).ok())
        .collect();
    if all.iter().any(|n| n.sort().word == "vault item") {
        Some(Stake::Person)
    } else if !all.is_empty() && all.iter().all(Named::to_trash) {
        None
    } else {
        Some(Stake::Erase)
    }
}

/// Everything the call names, if all of it can be deleted here; otherwise why not.
async fn prepare(tx: &mut Tx, args: &Value) -> Result<Result<Vec<Found>, String>, Error> {
    let mut all: Vec<Found> = Vec::new();
    for text in addresses(args) {
        let at = match named(text) {
            Ok(at) => at,
            Err(why) => return Ok(Err(why)),
        };
        if all
            .iter()
            .any(|f| f.at.sort == at.sort && f.at.id == at.id && f.at.part == at.part)
        {
            continue;
        }
        let (path, sort) = (at.path.clone(), at.sort());
        if let Way::Elsewhere(how) = sort.deleted {
            return Ok(Err(format!("{path} is a {}: {how}.", sort.word)));
        }
        let Some(found) = read(tx, at).await? else {
            return Ok(Err(format!(
                "Nothing of the user is at {text}: it was deleted already, or it is not theirs."
            )));
        };
        let name = &found.name;
        if found.facts["yours"].as_bool() == Some(false) {
            return Ok(Err(format!(
                "“{name}” belongs to somebody who shared it: only they can delete it."
            )));
        }
        if found.says("from_password_manager") {
            return Ok(Err(format!(
                "“{name}” comes from the user's password manager: it is deleted there, and then leaves the vault by itself."
            )));
        }
        if found.says("in_trash") {
            return Ok(Err(format!(
                "“{name}” is in the trash already. The user empties the trash themselves in /files/trash."
            )));
        }
        all.push(found);
    }
    Ok(if all.is_empty() {
        Err("Say what to delete.".into())
    } else {
        Ok(all)
    })
}

/// One line of the list the person reads before they answer.
fn line(f: &Found) -> Said {
    let name = &f.name;
    if f.at.part.is_some() {
        let table = f.facts["table"].as_str().unwrap_or_default();
        return said!(
            "The column “{name}” of the table “{table}”, with what it holds",
            name = name,
            table = table
        );
    }
    match f.at.sort().word {
        "vault item" => said!("“{name}”, in the vault", name = name),
        "automation" => said!("The automation “{name}”, with the list of its runs", name = name),
        "table" => said!(
            "The table “{name}”, with its {n} row(s)",
            name = name,
            n = f.facts["rows"].as_i64().unwrap_or_default()
        ),
        "page" => said!("The page “{name}”, with its widgets", name = name),
        "person" => said!("“{name}”, with what is remembered about them", name = name),
        "skill" => said!("The skill “{name}”", name = name),
        "pack" => said!(
            "The pack “{name}”, with what it added and you did not change",
            name = name
        ),
        "view of a table" => said!("The view “{name}” of a table, which keeps its rows", name = name),
        "draft of an app" => said!("The draft of the app “{name}”, with its files", name = name),
        "robot" | "trained model" | "model that was taught" => {
            said!("“{name}”, which Bragnan trained; its files stay", name = name)
        }
        "app" => said!(
            "The app “{name}”; what it keeps stays, in case you install it again",
            name = name
        ),
        "folder" => said!(
            "The folder “{name}”, with what it holds, to the trash",
            name = name
        ),
        _ => said!("The file “{name}”, to the trash", name = name),
    }
}

/// The whole request in the person's language: what goes, what uses it, and whether it comes back.
fn words(all: &[Found], locale: &str) -> String {
    let mut out = said!("Delete:").in_language(locale);
    out.push('\n');
    for f in all {
        out.push_str(&format!("\n- {}", line(f).in_language(locale)));
        let users = f.used_by();
        if !users.is_empty() {
            let users = said!("used by: {names}", names = users.join(", "));
            out.push_str(&format!(" ({})", users.in_language(locale)));
        }
    }
    let last = if all.iter().all(|f| f.at.to_trash()) {
        said!("You can put it back from the trash.")
    } else if all.iter().any(|f| f.at.to_trash()) {
        said!("What goes to the trash can be put back. The rest is deleted for good.")
    } else {
        said!("This cannot be undone.")
    };
    out.push_str(&format!("\n\n{}", last.in_language(locale)));
    out
}

struct DeleteThings;

impl Tool for DeleteThings {
    fn def(&self) -> &ToolDef {
        &DELETE_DEF
    }

    fn risk_for(&self, args: &Value) -> Risk {
        match stake(Some(args)) {
            Some(_) => Risk::Critical,
            None => Risk::Sensitive,
        }
    }

    fn refusal<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let told = prepare(&mut tx, args).await.ok()?.err()?;
            Some(Refusal {
                summary: "Nothing was deleted.",
                told: format!("{told} Nothing was deleted."),
            })
        })
    }

    fn approval_words<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let all = prepare(&mut tx, args).await.ok()?.ok()?;
            let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
                .fetch_optional(&mut *tx)
                .await
                .ok()?;
            tx.commit().await.ok()?;
            Some(words(&all, locale.as_deref().unwrap_or("en")))
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            // The approval may have waited: what was there then may not be any more.
            let all = prepare(&mut tx, &args)
                .await?
                .map_err(|why| ToolError::Invalid(format!("{why} Nothing was deleted.")))?;
            let (mut last, mut told) = (Vec::new(), Vec::new());
            for f in &all {
                let id = uuid_of(&f.at.id).unwrap_or_default();
                let done = match f.at.sort().word {
                    "vault item" => bragnan_vault::store::delete(&mut tx, ctx.scope, id).await,
                    "automation" => bragnan_automations::delete(&mut tx, id).await,
                    "table" => match &f.at.part {
                        None => bragnan_tables::delete(&mut tx, id).await,
                        Some(key) => column(&mut tx, id, key).await,
                    },
                    "view of a table" => match f.facts["table"].as_str().and_then(uuid_of) {
                        Some(table) => bragnan_tables::views::delete(&mut tx, table, id).await,
                        None => Err(Error::not_found()),
                    },
                    "robot" => crate::robots::delete(&mut tx, id).await,
                    "trained model" => crate::training::delete(&mut tx, id).await,
                    "model that was taught" => crate::teaching::delete(&mut tx, id).await,
                    "page" => bragnan_pages::delete(&mut tx, id).await,
                    "person" => bragnan_memory::graph::delete_entity(&mut tx, id).await,
                    "skill" => crate::skills::delete(&mut tx, id).await,
                    "pack" => pack(&mut tx, &ctx, &f.at.id).await.map(|kept| {
                        if !kept.is_empty() {
                            told.push(format!(
                                "Kept, because the user changed it since the pack brought it: {}.",
                                kept.join(", ")
                            ));
                        }
                    }),
                    "folder" => bragnan_files::trash_folder(&mut tx, id).await,
                    "file" => bragnan_files::trash(&mut tx, id).await.map(drop),
                    // In a transaction of their own, once the rest is done.
                    _ => {
                        last.push(f);
                        Ok(())
                    }
                };
                done.map_err(|e| {
                    ToolError::Invalid(format!("“{}”: {} Nothing was deleted.", f.name, e.message))
                })?;
            }
            tx.commit().await.map_err(db_err)?;
            for f in last {
                match uuid_of(&f.at.id) {
                    Some(draft) => bragnan_apps::drafts::remove(&ctx.db, ctx.scope, draft).await?,
                    // Its data stays: a new install finds it back, and its screen deletes it.
                    None => {
                        bragnan_apps::catalog::uninstall(&ctx.db, ctx.scope, &f.at.id, None, false).await?
                    }
                }
            }
            let trashed = all.iter().filter(|f| f.at.to_trash()).count();
            for f in &all {
                let how = if f.at.to_trash() {
                    "in the trash"
                } else {
                    "deleted"
                };
                told.push(format!("- {} “{}”: {how}.", f.at.sort().word, f.name));
            }
            if trashed > 0 {
                told.push("What is in the trash can be put back from /files/trash.".into());
            }
            Ok(ToolOutput {
                content: told.join("\n"),
                summary: if trashed == all.len() {
                    said!("Moved {n} item(s) to the trash.", n = trashed)
                } else {
                    said!("Deleted {n} thing(s).", n = all.len())
                },
                subject: None,
            })
        })
    }
}

async fn column(tx: &mut Tx, table: Uuid, key: &str) -> Result<(), Error> {
    let field = bragnan_tables::fields(tx, table)
        .await?
        .into_iter()
        .find(|f| f.key == key)
        .ok_or_else(Error::not_found)?;
    bragnan_tables::delete_field(tx, table, field.id).await
}

/// Takes a pack away and gives back the names of what the person made theirs.
async fn pack(tx: &mut Tx, ctx: &ToolCtx, slug: &str) -> Result<Vec<String>, Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM packs WHERE slug = $1 AND user_id = app_user()")
        .bind(slug)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    let mut kept = Vec::new();
    for id in ids {
        kept.extend(crate::packs::remove(tx, ctx.scope, id).await?.kept);
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    const ID: &str = "01a2c788-34ec-75ed-9b70-12ad82fa9519";

    fn word(text: &str) -> Option<&'static str> {
        named(text).ok().map(|n| n.sort().word)
    }

    #[test]
    fn an_address_is_read_as_people_paste_it() {
        let whole = named(&format!("https://bragnan.example.org/vault/{ID}?from=list#top")).unwrap();
        assert_eq!(whole.sort().word, "vault item");
        assert_eq!((whole.id.as_str(), whole.path), (ID, format!("/vault/{ID}")));
        assert_eq!(whole.part, None);
        assert_eq!(word(&format!("<https://x.example/tasks/{ID}>.")), Some("task"));
        assert_eq!(word(&format!("/files/{ID}/edit")), Some("file"));
        assert_eq!(word(&format!("/files/folders/{ID}/")), Some("folder"));
        assert_eq!(word(&format!("/files/drives/{ID}/Photos/2026")), Some("drive"));
        assert_eq!(word(&format!("/tables/{ID}/rows/{ID}")), Some("row of a table"));
        assert_eq!(word("/apps/org.example.notes"), Some("app"));
        assert_eq!(word("/skills/packs/home"), Some("pack"));
        assert_eq!(
            named(&format!("/tables/{ID}#price")).unwrap().part.as_deref(),
            Some("price")
        );
        // A screen, another scheme, another path: nothing the user has.
        for no in [
            "/files/trash",
            "/apps/installed",
            "/vault",
            "ftp://x/vault/1",
            "vault",
            "",
        ] {
            assert!(named(no).is_err(), "{no}");
        }
    }

    #[test]
    fn every_address_with_something_in_it_is_known_here() {
        let routes: Value =
            serde_json::from_str(include_str!("../../../../contracts/app-routes.json")).unwrap();
        let ours: BTreeSet<&str> = SORTS
            .iter()
            .flat_map(|s| s.paths.iter().copied())
            .chain(OTHERS.iter().map(|(p, _)| *p))
            .collect();
        let theirs: BTreeSet<&str> = routes["paths"]
            .as_array()
            .unwrap()
            .iter()
            .chain(routes["pages"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .filter(|p| p.contains('{'))
            .collect();
        assert_eq!(
            ours, theirs,
            "say in things.rs how an address is read, or what reads it"
        );
    }

    #[test]
    fn a_vault_item_is_always_the_persons_to_answer() {
        let call = |a: &[&str]| json!({ "addresses": a });
        let (vault, file, page) = (
            format!("/vault/{ID}"),
            format!("/files/{ID}"),
            format!("/pages/{ID}"),
        );
        assert_eq!(stake(Some(&call(&[&file, &vault]))), Some(Stake::Person));
        assert_eq!(stake(Some(&call(&[&page, &file]))), Some(Stake::Erase));
        assert_eq!(stake(Some(&call(&[&file]))), None);
        assert_eq!(DeleteThings.risk_for(&call(&[&file])), Risk::Sensitive);
        assert_eq!(DeleteThings.risk_for(&call(&[&page])), Risk::Critical);
        // What cannot be read is not taken for something harmless.
        assert_eq!(stake(Some(&call(&["/%76ault/x"]))), Some(Stake::Erase));
    }

    #[test]
    fn a_message_that_holds_an_address_is_noticed() {
        assert!(mentioned(&format!("is it https://b.example.org/vault/{ID} ?")));
        assert!(mentioned(&format!("delete [this](/automations/{ID}) please")));
        assert!(!mentioned("read https://example.org/news and/or tell me"));
    }

    #[test]
    fn the_card_names_what_goes_and_what_uses_it() {
        let all = [Found {
            at: named(&format!("/vault/{ID}")).unwrap(),
            name: "Old key".into(),
            facts: json!({ "used_by": ["Weather"] }),
        }];
        assert_eq!(
            words(&all, "en"),
            "Delete:\n\n- “Old key”, in the vault (used by: Weather)\n\nThis cannot be undone."
        );
    }
}
