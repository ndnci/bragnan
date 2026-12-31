// Labels of a test in French. cspell:ignore unitaire
//! Tables people make for what they follow (ADR-0182): job applications, prospects, stock, readings…
//!
//! A table belongs to a workspace, with the rule of the tasks: every member sees it, owners, admins and members change it,
//! viewers only read (row-level security). Its columns are chosen by people, of the kinds of [`value::Kind`]; the values
//! of a row are kept together under the key of their column, and nothing is written that the server did not read first.
//! Every change of a row is recorded with its actor: a person, or a person's agent and the run that acted.
//!
//! All functions run in the caller's scoped transaction.

pub mod export;
pub mod guess;
pub mod import;
pub mod pins;
pub mod query;
pub mod rows;
pub mod sheet;
pub mod value;
pub mod views;
pub mod watch;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;

pub use value::{Choice, Kind, Options};

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "tables";

pub const COLORS: [&str; 6] = ["violet", "blue", "green", "amber", "red", "grey"];
/// Tables of one workspace.
pub const MAX_TABLES: i64 = 200;
/// Columns of one table.
pub const MAX_FIELDS: usize = 60;
/// Rows of one table.
pub const MAX_ROWS: i64 = 50_000;

/// Who acts: a person, or their agent in a run.
#[derive(Debug, Clone, Copy)]
pub struct Actor {
    pub user_id: Uuid,
    pub run_id: Option<Uuid>,
}

impl Actor {
    pub fn user(user_id: Uuid) -> Self {
        Self {
            user_id,
            run_id: None,
        }
    }
    pub fn agent(user_id: Uuid, run_id: Uuid) -> Self {
        Self {
            user_id,
            run_id: Some(run_id),
        }
    }
    pub fn by_agent(&self) -> bool {
        self.run_id.is_some()
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = DataTable)]
pub struct Table {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: String,
    pub position: f64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub archived_at: Option<OffsetDateTime>,
    pub created_by_agent: bool,
    pub rows: i64,
    /// The caller may change it.
    pub can_edit: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// A column.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableField)]
pub struct Field {
    pub id: Uuid,
    pub table_id: Uuid,
    /// What rows, formulas and filters call it. It never changes.
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub options: Options,
    pub required: bool,
    /// Two rows cannot have the same value.
    pub unique: bool,
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = DataTableDetail)]
pub struct Detail {
    #[serde(flatten)]
    pub table: Table,
    /// In their order; the first text names a row.
    pub fields: Vec<Field>,
    pub views: Vec<views::View>,
}

/// A column to make or to change. What is absent stays.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = TableFieldRequest)]
pub struct FieldRequest {
    /// Required when creating.
    pub name: Option<String>,
    /// Required when creating.
    pub kind: Option<Kind>,
    pub options: Option<Options>,
    pub required: Option<bool>,
    pub unique: Option<bool>,
    pub position: Option<f64>,
    /// Changing the kind of a column empties the cells whose value cannot follow: `true` accepts it. Without it, the
    /// change is refused and says how many.
    #[serde(default)]
    pub accept_loss: bool,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = DataTableRequest)]
pub struct TableRequest {
    /// When creating (default: the personal one).
    pub workspace_id: Option<Uuid>,
    /// Required when creating.
    pub name: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub position: Option<f64>,
    pub archived: Option<bool>,
    /// When creating: its columns, in order. Without any, it has one text, `Name`.
    #[serde(default)]
    pub fields: Vec<FieldRequest>,
}

pub(crate) fn clean(field: &str, s: &str, max: usize) -> Result<String, Error> {
    let t = s.trim();
    if t.is_empty() {
        return Err(Error::field(field, "required"));
    }
    if t.chars().count() > max {
        return Err(Error::field(field, "too_long"));
    }
    if t.contains(char::is_control) {
        return Err(Error::field(field, "invalid"));
    }
    Ok(t.to_owned())
}

fn description(s: Option<&str>) -> Result<Option<String>, Error> {
    match s.map(str::trim) {
        None | Some("") => Ok(None),
        Some(t) if t.chars().count() > 4000 => Err(Error::field("description", "too_long")),
        Some(t) => Ok(Some(t.to_owned())),
    }
}

fn color(c: Option<&str>) -> Result<Option<String>, Error> {
    match c {
        None => Ok(None),
        Some(c) if COLORS.contains(&c) => Ok(Some(c.to_owned())),
        Some(_) => Err(Error::field("color", "invalid")),
    }
}

fn icon(i: Option<&str>) -> Result<Option<String>, Error> {
    match i.map(str::trim) {
        None | Some("") => Ok(None),
        Some(i)
            if i.len() <= 40
                && i.starts_with(|c: char| c.is_ascii_lowercase())
                && i.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') =>
        {
            Ok(Some(i.to_owned()))
        }
        Some(_) => Err(Error::field("icon", "invalid")),
    }
}

/// The caller's workspace, or their personal one.
async fn workspace(tx: &mut Tx, ws: Option<Uuid>) -> Result<Uuid, Error> {
    let found: Option<Uuid> = match ws {
        Some(w) => {
            sqlx::query_scalar("SELECT id FROM workspaces WHERE id = $1 AND id = ANY (app_workspaces())")
                .bind(w)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_err)?
        }
        None => sqlx::query_scalar(
            "SELECT w.id FROM workspaces w WHERE w.kind = 'personal' AND w.created_by = app_user()
               AND w.id = ANY (app_workspaces())",
        )
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?,
    };
    let ws = found.ok_or_else(Error::not_found)?;
    let writes: bool = sqlx::query_scalar("SELECT app_can_write($1)")
        .bind(ws)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if writes { Ok(ws) } else { Err(Error::forbidden()) }
}

const TABLE_COLUMNS: &str =
    "t.id, t.workspace_id, t.name, t.description, t.icon, t.color, t.position, t.archived_at,
    t.created_by_agent, (SELECT count(*) FROM data_rows r WHERE r.table_id = t.id) AS rows,
    app_can_write(t.workspace_id) AS can_edit, t.updated_at
    FROM data_tables t";

pub async fn list(tx: &mut Tx, include_archived: bool) -> Result<Vec<Table>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TABLE_COLUMNS} WHERE ($1 OR t.archived_at IS NULL)
         ORDER BY t.archived_at NULLS FIRST, t.position, lower(t.name)"
    )))
    .bind(include_archived)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Table, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TABLE_COLUMNS} WHERE t.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn detail(tx: &mut Tx, id: Uuid) -> Result<Detail, Error> {
    Ok(Detail {
        table: get(tx, id).await?,
        fields: fields(tx, id).await?,
        views: views::list(tx, id).await?,
    })
}

/// The columns of a table, in their order.
pub async fn fields(tx: &mut Tx, table: Uuid) -> Result<Vec<Field>, Error> {
    #[derive(sqlx::FromRow)]
    struct Kept {
        id: Uuid,
        key: String,
        name: String,
        kind: String,
        options: Value,
        required: bool,
        is_unique: bool,
        position: f64,
    }
    let kept: Vec<Kept> = sqlx::query_as(
        "SELECT id, key, name, kind, options, required, is_unique, position FROM data_fields
         WHERE table_id = $1 ORDER BY position, id",
    )
    .bind(table)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    kept.into_iter()
        .map(|f| {
            Ok(Field {
                id: f.id,
                table_id: table,
                key: f.key,
                name: f.name,
                kind: Kind::parse(&f.kind).ok_or_else(|| {
                    Error::new(
                        ErrorKind::Internal,
                        "A column has a kind this version does not know.",
                    )
                })?,
                options: serde_json::from_value(f.options).map_err(Error::internal)?,
                required: f.required,
                unique: f.is_unique,
                position: f.position,
            })
        })
        .collect()
}

/// A column by its key, or by its name as people write it.
pub fn find<'a>(fields: &'a [Field], said: &str) -> Option<&'a Field> {
    fields.iter().find(|f| f.key == said).or_else(|| {
        let low = said.trim().to_lowercase();
        fields.iter().find(|f| f.name.to_lowercase() == low)
    })
}

/// The column that names a row: the first text, or the first of all.
pub fn title(fields: &[Field]) -> Option<&Field> {
    fields
        .iter()
        .find(|f| f.kind == Kind::Text)
        .or_else(|| fields.first())
}

/// Locks a table for a change of its rows or of its columns: two at once wait for each other.
pub(crate) async fn lock(tx: &mut Tx, id: Uuid) -> Result<Table, Error> {
    let table = get(tx, id).await?;
    if !table.can_edit {
        return Err(Error::forbidden());
    }
    sqlx::query("SELECT 1 FROM data_tables WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(table)
}

async fn touched(tx: &mut Tx, table: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE data_tables SET updated_at = now() WHERE id = $1")
        .bind(table)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

pub async fn create(tx: &mut Tx, actor: Actor, req: TableRequest) -> Result<Detail, Error> {
    let ws = workspace(tx, req.workspace_id).await?;
    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM data_tables WHERE workspace_id = $1")
        .bind(ws)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if known >= MAX_TABLES {
        return Err(Error::conflict(
            "tables",
            "too_many_tables",
            "This workspace has as many tables as it can hold.",
        ));
    }
    if req.fields.len() > MAX_FIELDS {
        return Err(Error::field("fields", "too_many"));
    }
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO data_tables (id, tenant_id, workspace_id, name, description, icon, color, position, created_by, created_by_agent)
         VALUES ($1, app_tenant(), $2, $3, $4, $5, $6,
                 coalesce($7, (SELECT coalesce(max(position), 0) + 1 FROM data_tables WHERE workspace_id = $2)), app_user(), $8)",
    )
    .bind(id)
    .bind(ws)
    .bind(clean("name", req.name.as_deref().unwrap_or(""), 120)?)
    .bind(description(req.description.as_deref())?)
    .bind(icon(req.icon.as_deref())?)
    .bind(color(req.color.as_deref())?.unwrap_or_else(|| "violet".into()))
    .bind(req.position)
    .bind(actor.by_agent())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if req.fields.is_empty() {
        let name = FieldRequest {
            name: Some("Name".into()),
            kind: Some(Kind::Text),
            ..FieldRequest::default()
        };
        add_field(tx, id, name).await?;
    } else {
        // A formula may name a column that comes after it.
        let (formulas, plain): (Vec<_>, Vec<_>) = req
            .fields
            .into_iter()
            .enumerate()
            .partition(|(_, f)| f.kind == Some(Kind::Formula));
        for (at, mut f) in plain.into_iter().chain(formulas) {
            f.position.get_or_insert(at as f64 + 1.0);
            add_field(tx, id, f).await?;
        }
    }
    detail(tx, id).await
}

pub async fn update(tx: &mut Tx, id: Uuid, req: TableRequest) -> Result<Detail, Error> {
    lock(tx, id).await?;
    let name = req.name.as_deref().map(|n| clean("name", n, 120)).transpose()?;
    sqlx::query(
        "UPDATE data_tables SET name = coalesce($2, name),
             description = CASE WHEN $3 THEN $4 ELSE description END,
             icon = CASE WHEN $5 THEN $6 ELSE icon END,
             color = coalesce($7, color), position = coalesce($8, position),
             archived_at = CASE WHEN $9 IS NULL THEN archived_at WHEN $9 THEN coalesce(archived_at, now()) ELSE NULL END,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(name)
    .bind(req.description.is_some())
    .bind(description(req.description.as_deref())?)
    .bind(req.icon.is_some())
    .bind(icon(req.icon.as_deref())?)
    .bind(color(req.color.as_deref())?)
    .bind(req.position)
    .bind(req.archived)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    detail(tx, id).await
}

/// Deletes a table with its rows. The columns of other tables that named its rows stay, empty.
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    lock(tx, id).await?;
    let naming: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT table_id, key FROM data_fields
         WHERE kind = 'row' AND options->>'table_id' = $1::text AND table_id <> $1",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (table, key) in naming {
        sqlx::query("UPDATE data_rows SET cells = cells - $2 WHERE table_id = $1 AND cells ? $2")
            .bind(table)
            .bind(&key)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        sqlx::query("UPDATE data_fields SET options = options - 'table_id' WHERE table_id = $1 AND key = $2")
            .bind(table)
            .bind(&key)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    sqlx::query("DELETE FROM data_tables WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ── Columns ────────────────────────────────────────────────────────────────

/// What formulas call a column, or a value of a page: its name in plain letters, made its own among `taken`; begun with
/// `otherwise` when plain letters do not begin it.
pub fn key_for(name: &str, taken: &[String], otherwise: &str) -> String {
    let mut key = String::new();
    for c in name.trim().to_lowercase().chars() {
        let plain = match c {
            'a'..='z' | '0'..='9' => Some(c),
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ą' => Some('a'),
            'ç' | 'ć' | 'č' => Some('c'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => Some('e'),
            'ì' | 'í' | 'î' | 'ï' | 'ı' => Some('i'),
            'ñ' | 'ń' | 'ň' => Some('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => Some('o'),
            'ù' | 'ú' | 'û' | 'ü' | 'ů' => Some('u'),
            'ý' | 'ÿ' => Some('y'),
            'ś' | 'š' | 'ş' => Some('s'),
            'ź' | 'ż' | 'ž' => Some('z'),
            'ł' => Some('l'),
            'ğ' => Some('g'),
            _ => None,
        };
        match plain {
            Some(c) => key.push(c),
            None if !key.is_empty() && !key.ends_with('_') => key.push('_'),
            None => {}
        }
    }
    let mut key = key.trim_matches('_').chars().take(40).collect::<String>();
    // Another alphabet, a digit first, or a word of the formulas.
    if !key.starts_with(|c: char| c.is_ascii_lowercase()) || matches!(key.as_str(), "e" | "pi" | "if") {
        key = format!("{otherwise}_{key}").trim_end_matches('_').to_owned();
    }
    if !taken.contains(&key) {
        return key;
    }
    (2..)
        .map(|n| format!("{key}_{n}"))
        .find(|k| !taken.contains(k))
        .unwrap_or(key)
}

fn field_error((of, code): (&'static str, &'static str)) -> Error {
    Error::field(of, code)
}

/// A column of `row` names a table of the same workspace.
async fn check_table(tx: &mut Tx, table: &Table, options: &Options) -> Result<(), Error> {
    let Some(other) = options.table_id else {
        return Ok(());
    };
    let there: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM data_tables WHERE id = $1 AND workspace_id = $2)")
            .bind(other)
            .bind(table.workspace_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    if there {
        Ok(())
    } else {
        Err(Error::field("table_id", "invalid"))
    }
}

fn keys_but(fields: &[Field], id: Option<Uuid>) -> Vec<String> {
    fields
        .iter()
        .filter(|f| Some(f.id) != id)
        .map(|f| f.key.clone())
        .collect()
}

pub async fn add_field(tx: &mut Tx, table: Uuid, req: FieldRequest) -> Result<Field, Error> {
    let t = lock(tx, table).await?;
    let known = fields(tx, table).await?;
    if known.len() >= MAX_FIELDS {
        return Err(Error::conflict(
            "fields",
            "too_many_fields",
            "This table has as many columns as it can hold.",
        ));
    }
    let name = clean("name", req.name.as_deref().unwrap_or(""), 80)?;
    let kind = req.kind.ok_or_else(|| Error::field("kind", "required"))?;
    let keys = keys_but(&known, None);
    if known.iter().any(|f| f.name.to_lowercase() == name.to_lowercase()) {
        return Err(Error::field("name", "duplicate"));
    }
    let options = req
        .options
        .unwrap_or_default()
        .checked(kind, &keys)
        .map_err(field_error)?;
    check_table(tx, &t, &options).await?;
    let unique = req.unique.unwrap_or(false);
    if unique && !kind.can_be_unique() {
        return Err(Error::field("unique", "invalid"));
    }
    let required = req.required.unwrap_or(false) && kind != Kind::Formula;
    let field = Field {
        id: Uuid::now_v7(),
        table_id: table,
        key: key_for(&name, &keys, "column"),
        name,
        kind,
        options,
        required,
        unique,
        position: req
            .position
            .unwrap_or_else(|| known.last().map_or(1.0, |f| f.position + 1.0)),
    };
    sqlx::query(
        "INSERT INTO data_fields (id, table_id, tenant_id, workspace_id, key, name, kind, options, required, is_unique, position)
         VALUES ($1, $2, app_tenant(), $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(field.id)
    .bind(table)
    .bind(t.workspace_id)
    .bind(&field.key)
    .bind(&field.name)
    .bind(kind.as_str())
    .bind(serde_json::to_value(&field.options).map_err(Error::internal)?)
    .bind(field.required)
    .bind(field.unique)
    .bind(field.position)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if kind == Kind::Formula {
        let mut now = known;
        now.push(field.clone());
        rewrite(tx, table, &now, |_| 0).await?;
    }
    touched(tx, table).await?;
    Ok(field)
}

/// A column after it changed, and how many cells were emptied by it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableFieldChanged)]
pub struct Changed {
    pub field: Field,
    pub emptied: i64,
}

pub async fn update_field(tx: &mut Tx, table: Uuid, id: Uuid, req: FieldRequest) -> Result<Changed, Error> {
    let t = lock(tx, table).await?;
    let mut all = fields(tx, table).await?;
    let at = all.iter().position(|f| f.id == id).ok_or_else(Error::not_found)?;
    let was = all[at].clone();
    let mut now = was.clone();
    if let Some(name) = &req.name {
        now.name = clean("name", name, 80)?;
        if all
            .iter()
            .any(|f| f.id != id && f.name.to_lowercase() == now.name.to_lowercase())
        {
            return Err(Error::field("name", "duplicate"));
        }
    }
    now.kind = req.kind.unwrap_or(was.kind);
    if req.options.is_some() || now.kind != was.kind {
        let mut options = req.options.unwrap_or_else(|| was.options.clone());
        // The texts there become the choices, in the order they come.
        if matches!(now.kind, Kind::Choice | Kind::Tags) && options.choices.is_empty() && now.kind != was.kind
        {
            options.choices = choices_there(tx, &was).await?;
        }
        now.options = options
            .checked(now.kind, &keys_but(&all, Some(id)))
            .map_err(field_error)?;
        // A table that is gone may stay gone.
        if now.options.table_id != was.options.table_id {
            check_table(tx, &t, &now.options).await?;
        }
    }
    now.position = req.position.unwrap_or(was.position);
    now.required = req.required.unwrap_or(was.required) && now.kind != Kind::Formula;
    now.unique = req.unique.unwrap_or(was.unique && now.kind.can_be_unique());
    if now.unique && !now.kind.can_be_unique() {
        return Err(Error::field("unique", "invalid"));
    }
    all[at] = now.clone();
    let reads_again = now.kind != was.kind || now.options != was.options || now.unique != was.unique;
    let mut emptied = 0;
    if reads_again {
        emptied = rewrite(tx, table, &all, |cells| {
            let Some(v) = cells.remove(&now.key) else {
                return 0;
            };
            match value::converted(&was, &now, &v) {
                Some(v) => {
                    cells.insert(now.key.clone(), v);
                    0
                }
                None => i64::from(now.kind != Kind::Formula),
            }
        })
        .await?;
        if emptied > 0 && !req.accept_loss {
            return Err(Error::conflict(
                "accept_loss",
                "would_empty",
                format!("{emptied} cells have a value that cannot follow this change."),
            ));
        }
    }
    sqlx::query(
        "UPDATE data_fields SET name = $2, kind = $3, options = $4, required = $5, is_unique = $6, position = $7
         WHERE id = $1",
    )
    .bind(id)
    .bind(&now.name)
    .bind(now.kind.as_str())
    .bind(serde_json::to_value(&now.options).map_err(Error::internal)?)
    .bind(now.required)
    .bind(now.unique)
    .bind(now.position)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if now.unique && !was.unique {
        no_duplicate(tx, table, &now).await?;
    }
    touched(tx, table).await?;
    Ok(Changed { field: now, emptied })
}

/// What a column holds today, as choices.
async fn choices_there(tx: &mut Tx, was: &Field) -> Result<Vec<Choice>, Error> {
    if was.kind.names_another() {
        return Ok(Vec::new());
    }
    if matches!(was.kind, Kind::Choice | Kind::Tags) {
        return Ok(was.options.choices.clone());
    }
    let there: Vec<String> = sqlx::query_scalar(
        "SELECT v FROM (SELECT DISTINCT ON (lower(v)) v, n FROM (
             SELECT trim(cells->>$2) AS v, row_number() OVER (ORDER BY position, id) AS n FROM data_rows WHERE table_id = $1) a
           WHERE v <> '' AND char_length(v) <= 80 ORDER BY lower(v), n) b
         ORDER BY n LIMIT $3",
    )
    .bind(was.table_id)
    .bind(&was.key)
    .bind(value::MAX_CHOICES as i64)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(there
        .into_iter()
        .enumerate()
        .map(|(i, name)| Choice {
            id: String::new(),
            name,
            color: COLORS[i % COLORS.len()].into(),
        })
        .collect())
}

/// Refuses that a column becomes one where a value is there once while two rows share one.
async fn no_duplicate(tx: &mut Tx, table: Uuid, field: &Field) -> Result<(), Error> {
    let twice: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM data_rows r, unnest(r.uniques) u
           WHERE r.table_id = $1 AND starts_with(u, $2) GROUP BY u HAVING count(*) > 1)",
    )
    .bind(table)
    .bind(format!("{}=", field.key))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if twice {
        return Err(Error::conflict(
            "unique",
            "already_twice",
            "Two rows have the same value in this column.",
        ));
    }
    Ok(())
}

pub async fn delete_field(tx: &mut Tx, table: Uuid, id: Uuid) -> Result<(), Error> {
    lock(tx, table).await?;
    let mut all = fields(tx, table).await?;
    let at = all.iter().position(|f| f.id == id).ok_or_else(Error::not_found)?;
    if all.len() == 1 {
        return Err(Error::conflict(
            "fields",
            "last_field",
            "A table keeps at least one column.",
        ));
    }
    let gone = all.remove(at);
    // What a formula uses cannot leave it: it says so instead of computing nothing from then on.
    if let Some(f) = all.iter().find(|f| {
        f.options.formula.as_deref().is_some_and(|s| {
            s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|w| w == gone.key)
        })
    }) {
        return Err(Error::conflict(
            "fields",
            "used_by_formula",
            format!("“{}” is computed from this column.", f.name),
        ));
    }
    sqlx::query("DELETE FROM data_fields WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    rewrite(tx, table, &all, |cells| {
        cells.remove(&gone.key);
        0
    })
    .await?;
    touched(tx, table).await
}

/// Writes every row again after a change of the columns: its cells, what is computed, what a search reads. `change`
/// tells how many cells it emptied. No event: the column changed, not what people wrote.
async fn rewrite(
    tx: &mut Tx,
    table: Uuid,
    fields: &[Field],
    mut change: impl FnMut(&mut Map<String, Value>) -> i64,
) -> Result<i64, Error> {
    let mut after = Uuid::nil();
    let mut emptied = 0;
    loop {
        let some: Vec<(Uuid, Value)> = sqlx::query_as(
            "SELECT id, cells FROM data_rows WHERE table_id = $1 AND id > $2 ORDER BY id LIMIT 1000",
        )
        .bind(table)
        .bind(after)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        let Some((last, _)) = some.last() else {
            return Ok(emptied);
        };
        after = *last;
        let (mut ids, mut all_cells, mut all_words, mut all_uniques) = (vec![], vec![], vec![], vec![]);
        for (id, cells) in some {
            let Value::Object(mut cells) = cells else { continue };
            emptied += change(&mut cells);
            value::compute(fields, &mut cells);
            all_words.push(value::words(fields, &cells));
            all_uniques.push(serde_json::to_value(rows::uniques(fields, &cells)).map_err(Error::internal)?);
            all_cells.push(Value::Object(cells));
            ids.push(id);
        }
        sqlx::query(
            "UPDATE data_rows r SET cells = n.cells, words = n.words,
                 uniques = ARRAY(SELECT jsonb_array_elements_text(n.uniques))
             FROM unnest($1::uuid[], $2::jsonb[], $3::text[], $4::jsonb[]) AS n(id, cells, words, uniques)
             WHERE r.id = n.id",
        )
        .bind(ids)
        .bind(all_cells)
        .bind(all_words)
        .bind(all_uniques)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_the_name_in_plain_letters() {
        let taken = ["price".to_owned(), "price_2".to_owned()];
        for (name, key) in [
            ("Prix unitaire (€)", "prix_unitaire"),
            ("Été", "ete"),
            ("Price", "price_3"),
            ("2026", "column_2026"),
            ("価格", "column"),
            ("e", "column_e"),
        ] {
            assert_eq!(key_for(name, &taken, "column"), key, "{name}");
        }
    }
}
