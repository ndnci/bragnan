// cspell:ignore externalid familyname oauthbearertoken
//! Accounts and groups a company directory keeps here, by SCIM 2.0 (RFC 7643, RFC 7644, ADR-0208).
//!
//! The directory calls with a key of its own, which opens nothing else, and acts as the administrator who made it:
//! the same database functions as the Accounts screen decide, so it never changes somebody who may do more than
//! that administrator, nor that administrator.
//!
//! - An account it takes away is deactivated, never deleted: what a person keeps is theirs.
//! - An address is only read when an account is made. Changing one decides who signs in: not from here.
//! - The first sign-in with the address of an account it made is that account's; one that was there before is
//!   only linked as the settings of the sign-in say.

use std::collections::BTreeSet;

use bragnan_core::redact::Secret;
use bragnan_core::{Error, token};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::directory::{Person, create_account, follow_groups, given_by_groups, name_of};
use crate::name::PersonName;
use crate::{accounts, validate};

pub const USER: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
pub const GROUP: &str = "urn:ietf:params:scim:schemas:core:2.0:Group";
pub const LIST: &str = "urn:ietf:params:scim:api:messages:2.0:ListResponse";
pub const ERROR: &str = "urn:ietf:params:scim:api:messages:2.0:Error";
pub const PREFIX: &str = "bgd_";
/// Resources in one answer.
pub const MOST: usize = 200;
/// Members one request may name.
const MOST_MEMBERS: usize = 10_000;
const MOST_GROUPS: i64 = 5000;

// ── The key ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Key {
    pub hint: String,
    pub created_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
    /// Who made it, and with whose rights it acts.
    pub created_by: String,
    /// That person can still change the accounts of others: without it, the key opens nothing.
    pub works: bool,
}

pub async fn key(tx: &mut Tx) -> Result<Option<Key>, Error> {
    sqlx::query_as(
        "SELECT k.hint, k.created_at, k.last_used_at, u.display_name AS created_by,
                u.disabled_at IS NULL AND 'people' = ANY (r.capabilities) AS works
           FROM directory_keys k JOIN admin_list_users() u ON u.id = k.created_by JOIN roles r ON r.id = u.role_id",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

fn noted(scope: Scope, action: &'static str) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        ..AuditEntry::new(action, "success")
    }
}

/// Makes the key, in place of the one there was. It is shown once.
pub async fn make_key(tx: &mut Tx, scope: Scope) -> Result<Secret<String>, Error> {
    let made = token::issue(PREFIX);
    let hint: String = made.plaintext.expose()[PREFIX.len()..].chars().take(6).collect();
    sqlx::query(
        "INSERT INTO directory_keys (tenant_id, key_hash, hint, created_by) VALUES ($1, $2, $3, $4)
         ON CONFLICT (tenant_id) DO UPDATE SET key_hash = excluded.key_hash, hint = excluded.hint,
             created_by = excluded.created_by, created_at = now(), last_used_at = NULL",
    )
    .bind(scope.tenant_id)
    .bind(&made.hash)
    .bind(&hint)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(tx, noted(scope, "admin.directory_key.created")).await?;
    Ok(made.plaintext)
}

pub async fn revoke_key(tx: &mut Tx, scope: Scope) -> Result<(), Error> {
    let gone = sqlx::query("DELETE FROM directory_keys WHERE tenant_id = $1")
        .bind(scope.tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if gone == 0 {
        return Err(Error::not_found());
    }
    audit(tx, noted(scope, "admin.directory_key.revoked")).await
}

/// Whom a key acts for (system path).
pub async fn authenticate(db: &Db, plain: &str) -> Result<Option<Scope>, Error> {
    if !plain.starts_with(PREFIX) || plain.len() > 200 {
        return Ok(None);
    }
    let row: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE directory_keys k SET last_used_at = CASE
             WHEN k.last_used_at IS NULL OR k.last_used_at < now() - interval '1 minute' THEN now()
             ELSE k.last_used_at END
         FROM users u JOIN roles r ON r.id = u.role_id
         WHERE k.key_hash = $1 AND u.id = k.created_by AND u.tenant_id = k.tenant_id
           AND u.disabled_at IS NULL AND 'people' = ANY (r.capabilities)
         RETURNING k.tenant_id, k.created_by",
    )
    .bind(token::hash_token(plain))
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    Ok(row.map(|(tenant_id, user_id)| Scope { tenant_id, user_id }))
}

// ── What goes wrong ──────────────────────────────────────────────────────────

/// A refusal as SCIM writes it: the status, its kind when there is one, and a sentence for the log of the
/// directory.
#[derive(Debug)]
pub struct Refusal {
    pub status: u16,
    pub kind: Option<&'static str>,
    pub detail: String,
}

impl Refusal {
    pub fn new(status: u16, kind: Option<&'static str>, detail: impl Into<String>) -> Self {
        Self {
            status,
            kind,
            detail: detail.into(),
        }
    }

    pub fn body(&self) -> Value {
        let mut v = json!({ "schemas": [ERROR], "status": self.status.to_string(), "detail": self.detail });
        if let Some(kind) = self.kind {
            v["scimType"] = kind.into();
        }
        v
    }
}

fn invalid(detail: impl Into<String>) -> Refusal {
    Refusal::new(400, Some("invalidValue"), detail)
}

fn taken(detail: impl Into<String>) -> Refusal {
    Refusal::new(409, Some("uniqueness"), detail)
}

fn missing() -> Refusal {
    Refusal::new(404, None, "There is no such resource.")
}

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        use bragnan_core::ErrorKind;
        let code = e.fields.first().map(|f| f.code.as_str());
        match (e.kind, code) {
            (_, Some("self")) => Self::new(
                403,
                None,
                "This is the account of the administrator who made the key: it is changed in Bragnan.",
            ),
            (_, Some("above_you")) => Self::new(
                403,
                None,
                "This person may do more than the administrator who made the key.",
            ),
            (ErrorKind::NotFound, _) => missing(),
            (ErrorKind::Forbidden | ErrorKind::Unauthenticated, _) => Self::new(403, None, e.message),
            (ErrorKind::Validation, _) => invalid(e.message),
            (ErrorKind::Conflict, _) => taken(e.message),
            _ => {
                tracing::error!(target: "bragnan::directory", error = %e.message, "a call of the directory failed");
                Self::new(500, None, "Bragnan could not do this. Try again.")
            }
        }
    }
}

type Done<T> = Result<T, Refusal>;

// ── Questions ────────────────────────────────────────────────────────────────

/// What a list is asked for.
#[derive(Debug, Default)]
pub struct Asked {
    pub filter: Option<(String, String)>,
    /// From 1.
    pub start: usize,
    pub count: usize,
    /// The members of groups are left out.
    pub without_members: bool,
}

impl Asked {
    pub fn read(
        filter: Option<&str>,
        start: Option<i64>,
        count: Option<i64>,
        excluded: Option<&str>,
    ) -> Done<Self> {
        let filter = match filter.map(str::trim).filter(|f| !f.is_empty()) {
            None => None,
            Some(f) => Some(one_equality(f).ok_or_else(|| {
                Refusal::new(
                    400,
                    Some("invalidFilter"),
                    "Only a comparison such as userName eq \"ada@example.org\" is understood.",
                )
            })?),
        };
        Ok(Self {
            filter,
            start: usize::try_from(start.unwrap_or(1)).unwrap_or(1).max(1),
            count: usize::try_from(count.unwrap_or(100)).unwrap_or(0).min(MOST),
            without_members: excluded.is_some_and(|e| {
                e.split(',')
                    .any(|a| a.trim().to_ascii_lowercase().ends_with("members"))
            }),
        })
    }

    fn page(&self, found: Vec<Value>) -> Value {
        let total = found.len();
        let part: Vec<Value> = found.into_iter().skip(self.start - 1).take(self.count).collect();
        json!({
            "schemas": [LIST], "totalResults": total, "startIndex": self.start,
            "itemsPerPage": part.len(), "Resources": part,
        })
    }
}

/// `attribute eq "value"`: the attribute in lower case, without its schema.
fn one_equality(filter: &str) -> Option<(String, String)> {
    let (left, right) = filter.split_once('"')?;
    let value = right.strip_suffix('"')?;
    let mut bare = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => bare.push(chars.next()?),
            // Another comparison follows.
            '"' => return None,
            c => bare.push(c),
        }
    }
    let left = left.trim_end().to_ascii_lowercase();
    let attribute = left.strip_suffix(" eq")?.trim();
    Some((plain_path(attribute), bare))
}

/// The name of an attribute without the schema some directories put before it.
fn plain_path(path: &str) -> String {
    let path = path.trim();
    path.strip_prefix(&format!("{USER}:").to_ascii_lowercase())
        .or_else(|| path.strip_prefix(&format!("{GROUP}:").to_ascii_lowercase()))
        .or_else(|| path.strip_prefix(&format!("{USER}:")))
        .or_else(|| path.strip_prefix(&format!("{GROUP}:")))
        .unwrap_or(path)
        .to_ascii_lowercase()
}

// ── People ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, sqlx::FromRow)]
struct Account {
    id: Uuid,
    user_name: String,
    external_id: Option<String>,
    email: String,
    first_name: String,
    last_name: String,
    display_name: String,
    active: bool,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

fn when(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_default()
}

impl Account {
    fn resource(&self, base: &str) -> Value {
        let mut v = json!({
            "schemas": [USER],
            "id": self.id,
            "userName": self.user_name,
            "name": { "givenName": self.first_name, "familyName": self.last_name, "formatted": self.display_name },
            "displayName": self.display_name,
            "emails": [{ "value": self.email, "type": "work", "primary": true }],
            "active": self.active,
            "meta": {
                "resourceType": "User", "created": when(self.created_at), "lastModified": when(self.updated_at),
                "location": format!("{base}/Users/{}", self.id),
            },
        });
        if let Some(id) = &self.external_id {
            v["externalId"] = id.as_str().into();
        }
        v
    }
}

async fn every_account(tx: &mut Tx) -> Done<Vec<Account>> {
    Ok(sqlx::query_as("SELECT * FROM directory_list_accounts()")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?)
}

async fn account(tx: &mut Tx, id: Uuid) -> Done<Account> {
    sqlx::query_as("SELECT * FROM directory_list_accounts() WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(missing)
}

pub async fn users(tx: &mut Tx, asked: &Asked, base: &str) -> Done<Value> {
    let mut all = every_account(tx).await?;
    if let Some((attribute, value)) = &asked.filter {
        let same = |a: &str| a.to_lowercase() == value.to_lowercase();
        all.retain(|a| match attribute.as_str() {
            "username" => same(&a.user_name) || same(&a.email),
            "externalid" => a.external_id.as_deref() == Some(value),
            "id" => same(&a.id.to_string()),
            "emails" | "emails.value" | "emails[type eq" => same(&a.email),
            _ => false,
        });
    }
    Ok(asked.page(all.iter().map(|a| a.resource(base)).collect()))
}

pub async fn user(tx: &mut Tx, id: Uuid, base: &str) -> Done<Value> {
    Ok(account(tx, id).await?.resource(base))
}

/// What a directory says of somebody; what it leaves out stays as it is.
#[derive(Debug, Default, PartialEq, Eq)]
struct Told {
    user_name: Option<String>,
    external_id: Option<String>,
    email: Option<String>,
    given: Option<String>,
    family: Option<String>,
    whole: Option<String>,
    active: Option<bool>,
}

/// Some directories write booleans as words.
fn truth(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
        Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn words(v: &Value) -> Option<String> {
    v.as_str().map(|s| s.trim().to_owned())
}

impl Told {
    /// Takes one attribute, by its path in lower case. What Bragnan does not keep is passed over, as the
    /// standard asks for.
    fn take(&mut self, path: &str, v: &Value) -> Done<()> {
        match path {
            "username" => self.user_name = words(v),
            "externalid" => self.external_id = words(v),
            "displayname" | "name.formatted" => self.whole = words(v).or(self.whole.take()),
            "name.givenname" => self.given = Some(words(v).unwrap_or_default()),
            "name.familyname" => self.family = Some(words(v).unwrap_or_default()),
            "active" => {
                self.active = Some(truth(v).ok_or_else(|| invalid("active must be true or false."))?);
            }
            "name" => {
                if let Value::Object(parts) = v {
                    for (k, v) in parts {
                        self.take(&format!("name.{}", k.to_ascii_lowercase()), v)?;
                    }
                }
            }
            "emails" => {
                let all = v.as_array().map(Vec::as_slice).unwrap_or_default();
                let main = all
                    .iter()
                    .find(|e| e.get("primary").and_then(truth) == Some(true));
                self.email = main.or_else(|| all.first()).and_then(|e| words(e.get("value")?));
            }
            _ => {}
        }
        Ok(())
    }

    fn whole(resource: &Value) -> Done<Self> {
        let all = resource
            .as_object()
            .ok_or_else(|| Refusal::new(400, Some("invalidSyntax"), "A user is a JSON object."))?;
        let mut told = Self::default();
        for (k, v) in all {
            told.take(&plain_path(k), v)?;
        }
        Ok(told)
    }

    fn name(&self) -> Option<PersonName> {
        let fit = |s: &str| -> String { s.chars().filter(|c| !c.is_control()).take(120).collect() };
        let given = self.given.as_deref().map(fit).filter(|g| !g.trim().is_empty());
        match given {
            Some(g) => PersonName::new(&g, &fit(self.family.as_deref().unwrap_or_default())).ok(),
            None => PersonName::split(&fit(self.whole.as_deref()?)).ok(),
        }
    }
}

fn checked_user_name(raw: &str) -> Done<String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 320 || name.chars().any(char::is_control) {
        return Err(invalid("userName is needed, with at most 320 characters."));
    }
    Ok(name.to_owned())
}

fn checked_external(raw: Option<&str>) -> Done<Option<String>> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) if v.chars().count() > 500 => Err(invalid("externalId is too long.")),
        v => Ok(v.map(str::to_owned)),
    }
}

/// Makes an account, or brings back one that the directory had taken away.
pub async fn add_user(db: &Db, scope: Scope, resource: &Value, base: &str) -> Done<Value> {
    let told = Told::whole(resource)?;
    let user_name = checked_user_name(told.user_name.as_deref().unwrap_or_default())?;
    let external = checked_external(told.external_id.as_deref())?;
    let email = told
        .email
        .as_deref()
        .and_then(|e| validate::email(e).ok())
        .or_else(|| validate::email(&user_name).ok())
        .ok_or_else(|| invalid("An email address is needed, in emails or as the userName."))?;

    let mut tx = db.scoped(scope).await?;
    let all = every_account(&mut tx).await?;
    if all.iter().any(|a| {
        a.email.eq_ignore_ascii_case(&email) || a.user_name.to_lowercase() == user_name.to_lowercase()
    }) {
        return Err(taken("There is an account with this userName or this address."));
    }
    let back: Option<Uuid> = sqlx::query_scalar(
        "SELECT d.user_id FROM directory_accounts d JOIN admin_list_users() u ON u.id = d.user_id
          WHERE d.removed_at IS NOT NULL AND u.email = $1",
    )
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let may: bool = sqlx::query_scalar("SELECT directory_can_make_accounts()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if back.is_none() && !may {
        return Err(Refusal::new(
            403,
            None,
            "The administrator who made the key may not make accounts of members.",
        ));
    }
    // The name of somebody who was taken away does not stand in the way of a new one.
    sqlx::query(
        "UPDATE directory_accounts SET user_name = user_id::text
          WHERE removed_at IS NOT NULL AND user_name = $1 AND user_id IS DISTINCT FROM $2",
    )
    .bind(&user_name)
    .bind(back)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;

    let id = match back {
        Some(id) => id,
        None => make(db, scope, &told, &email).await?,
    };

    let mut tx = db.scoped(scope).await?;
    keep(
        &mut tx,
        scope,
        id,
        &user_name,
        external.as_deref(),
        back.is_none(),
    )
    .await?;
    if back.is_some() {
        rename(&mut tx, id, &told).await?;
    }
    let active = told.active.unwrap_or(true);
    if back.is_some() || !active {
        accounts::set_active(&mut tx, scope, id, active, Some("scim")).await?;
    }
    let made = account(&mut tx, id).await?.resource(base);
    tx.commit().await.map_err(db_err)?;
    Ok(made)
}

/// The account itself: an account is made before anybody is signed in to it, on the system path, once the rights
/// of who made the key were checked.
async fn make(db: &Db, scope: Scope, told: &Told, email: &str) -> Done<Uuid> {
    let who = Person {
        issuer: String::new(),
        subject: String::new(),
        email: Some(email.to_owned()),
        email_verified: true,
        name: told.whole.clone(),
        given_name: told.given.clone(),
        family_name: told.family.clone(),
        locale: None,
        groups: None,
    };
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let language: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(scope.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    let id = create_account(&mut tx, scope.tenant_id, email, &name_of(&who, email), &language)
        .await?
        .ok_or_else(|| taken("There is an account with this address."))?;
    audit(
        &mut tx,
        AuditEntry {
            target_type: Some("user"),
            target_id: Some(id.to_string()),
            metadata: json!({ "via": "scim" }),
            ..noted(scope, "admin.user.provisioned")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

/// Remembers how the directory calls an account.
async fn keep(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    user_name: &str,
    external: Option<&str>,
    made: bool,
) -> Done<()> {
    sqlx::query(
        "INSERT INTO directory_accounts (user_id, tenant_id, made, user_name, external_id) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (user_id) DO UPDATE SET user_name = excluded.user_name, removed_at = NULL,
             external_id = coalesce(excluded.external_id, directory_accounts.external_id), updated_at = now()",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(made)
    .bind(user_name)
    .bind(external)
    .execute(&mut **tx)
    .await
    .map_err(|e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("23505") => taken("Another account has this userName."),
        _ => db_err(e).into(),
    })?;
    Ok(())
}

async fn rename(tx: &mut Tx, id: Uuid, told: &Told) -> Done<()> {
    if let Some(name) = told.name() {
        sqlx::query("SELECT directory_set_name($1, $2, $3)")
            .bind(id)
            .bind(name.first())
            .bind(name.last())
            .execute(&mut **tx)
            .await
            .map_err(crate::roles::refused)?;
    }
    Ok(())
}

async fn change(tx: &mut Tx, scope: Scope, id: Uuid, mut told: Told, base: &str) -> Done<Value> {
    let was = account(tx, id).await?;
    let user_name = match told.user_name.as_deref() {
        Some(n) => checked_user_name(n)?,
        None => was.user_name.clone(),
    };
    let external = checked_external(told.external_id.as_deref())?;
    // A part of a name alone keeps the other one.
    if told.given.is_some() || told.family.is_some() {
        told.given.get_or_insert_with(|| was.first_name.clone());
        told.family.get_or_insert_with(|| was.last_name.clone());
    }
    keep(tx, scope, id, &user_name, external.as_deref(), false).await?;
    rename_unless_theirs(tx, scope, id, &told, &was).await?;
    if let Some(active) = told.active.filter(|a| *a != was.active) {
        accounts::set_active(tx, scope, id, active, Some("scim")).await?;
    }
    Ok(account(tx, id).await?.resource(base))
}

/// A directory sends the whole of a person with each change: a name that did not change is no reason to refuse
/// the rest, for somebody whose account is not its to change.
async fn rename_unless_theirs(tx: &mut Tx, scope: Scope, id: Uuid, told: &Told, was: &Account) -> Done<()> {
    let same = told
        .name()
        .is_none_or(|n| n.first() == was.first_name && n.last() == was.last_name);
    if same || id == scope.user_id {
        return Ok(());
    }
    let changeable: bool = sqlx::query_scalar("SELECT changeable FROM admin_list_users() WHERE id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if changeable {
        rename(tx, id, told).await
    } else {
        Ok(())
    }
}

pub async fn replace_user(tx: &mut Tx, scope: Scope, id: Uuid, resource: &Value, base: &str) -> Done<Value> {
    let told = Told::whole(resource)?;
    change(tx, scope, id, told, base).await
}

pub async fn patch_user(tx: &mut Tx, scope: Scope, id: Uuid, request: &Value, base: &str) -> Done<Value> {
    let mut told = Told::default();
    for step in steps(request)? {
        match (&step.path, step.action) {
            // Nothing here can be left empty, and an account is never left half there.
            (_, Action::Remove) => {}
            (Some(path), _) => told.take(path, &step.value)?,
            (None, _) => {
                for (k, v) in step.value.as_object().into_iter().flatten() {
                    told.take(&plain_path(k), v)?;
                }
            }
        }
    }
    change(tx, scope, id, told, base).await
}

/// Deactivates the account and stops showing it to the directory. Nothing in it is deleted.
pub async fn remove_user(tx: &mut Tx, scope: Scope, id: Uuid) -> Done<()> {
    let was = account(tx, id).await?;
    accounts::set_active(tx, scope, id, false, Some("scim")).await?;
    keep(tx, scope, id, &was.user_name, None, false).await?;
    let before = given_by_groups(tx, scope.tenant_id, &[id]).await?;
    sqlx::query("DELETE FROM directory_group_members WHERE user_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    follow_groups(tx, scope, &before).await?;
    sqlx::query("UPDATE directory_accounts SET removed_at = now(), updated_at = now() WHERE user_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ── Changes ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Add,
    Replace,
    Remove,
}

struct Step {
    action: Action,
    /// In lower case, without its schema; `members[value eq "…"]` is `members` with that member.
    path: Option<String>,
    value: Value,
}

/// The changes of a PATCH, in their order.
fn steps(request: &Value) -> Done<Vec<Step>> {
    let syntax = |what: &str| Refusal::new(400, Some("invalidSyntax"), what);
    let field = |v: &Map<String, Value>, name: &str| {
        v.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    let all = request
        .as_object()
        .and_then(|r| field(r, "Operations"))
        .and_then(|o| match o {
            Value::Array(a) => Some(a),
            _ => None,
        })
        .ok_or_else(|| syntax("Operations is needed."))?;
    if all.len() > 1000 {
        return Err(Refusal::new(413, Some("tooMany"), "Too many operations."));
    }
    all.iter()
        .map(|o| {
            let o = o
                .as_object()
                .ok_or_else(|| syntax("An operation is a JSON object."))?;
            let action = match field(o, "op")
                .and_then(|v| words(&v))
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "add" => Action::Add,
                "replace" => Action::Replace,
                "remove" => Action::Remove,
                _ => return Err(syntax("op must be add, replace or remove.")),
            };
            let raw = field(o, "path").and_then(|v| words(&v));
            let mut value = field(o, "value").unwrap_or(Value::Null);
            let path = match raw.as_deref().filter(|p| !p.is_empty()) {
                None => None,
                Some(p) => match p.split_once('[') {
                    None => Some(plain_path(p)),
                    Some((attribute, rest)) => {
                        let attribute = plain_path(attribute);
                        if attribute == "members" {
                            let member = rest
                                .strip_suffix(']')
                                .and_then(one_equality)
                                .filter(|(a, _)| a == "value")
                                .ok_or_else(|| {
                                    Refusal::new(400, Some("invalidPath"), "This path is not understood.")
                                })?;
                            value = json!([{ "value": member.1 }]);
                        }
                        Some(attribute)
                    }
                },
            };
            Ok(Step { action, path, value })
        })
        .collect()
}

// ── Groups ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, sqlx::FromRow)]
struct Group {
    id: Uuid,
    name: String,
    external_id: Option<String>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

const GROUPS: &str =
    "SELECT id, name::text AS name, external_id, created_at, updated_at FROM directory_groups";

async fn group_resource(tx: &mut Tx, g: &Group, base: &str, members: bool) -> Done<Value> {
    let mut v = json!({
        "schemas": [GROUP],
        "id": g.id,
        "displayName": g.name,
        "meta": {
            "resourceType": "Group", "created": when(g.created_at), "lastModified": when(g.updated_at),
            "location": format!("{base}/Groups/{}", g.id),
        },
    });
    if let Some(id) = &g.external_id {
        v["externalId"] = id.as_str().into();
    }
    if members {
        let all: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT m.user_id, u.display_name FROM directory_group_members m
               JOIN admin_list_users() u ON u.id = m.user_id WHERE m.group_id = $1 ORDER BY u.display_name, u.id",
        )
        .bind(g.id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        v["members"] = all
            .into_iter()
            .map(|(id, name)| {
                json!({ "value": id, "display": name, "type": "User", "$ref": format!("{base}/Users/{id}") })
            })
            .collect();
    }
    Ok(v)
}

async fn one_group(tx: &mut Tx, id: Uuid) -> Done<Group> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{GROUPS} WHERE id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(missing)
}

pub async fn groups(tx: &mut Tx, asked: &Asked, base: &str) -> Done<Value> {
    let mut all: Vec<Group> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{GROUPS} ORDER BY created_at, id")))
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    if let Some((attribute, value)) = &asked.filter {
        all.retain(|g| match attribute.as_str() {
            "displayname" => g.name.to_lowercase() == value.to_lowercase(),
            "externalid" => g.external_id.as_deref() == Some(value),
            "id" => g.id.to_string() == value.to_lowercase(),
            _ => false,
        });
    }
    let total = all.len();
    let mut shown = Vec::new();
    for g in all.iter().skip(asked.start - 1).take(asked.count) {
        shown.push(group_resource(tx, g, base, !asked.without_members).await?);
    }
    Ok(json!({
        "schemas": [LIST], "totalResults": total, "startIndex": asked.start,
        "itemsPerPage": shown.len(), "Resources": shown,
    }))
}

pub async fn group(tx: &mut Tx, id: Uuid, asked: &Asked, base: &str) -> Done<Value> {
    let g = one_group(tx, id).await?;
    group_resource(tx, &g, base, !asked.without_members).await
}

fn members_of(v: &Value) -> Done<BTreeSet<Uuid>> {
    let one;
    let all: &[Value] = match v {
        Value::Null => &[],
        Value::Array(a) => a,
        v => {
            one = [v.clone()];
            &one
        }
    };
    if all.len() > MOST_MEMBERS {
        return Err(Refusal::new(413, Some("tooMany"), "Too many members at once."));
    }
    all.iter()
        .map(|m| {
            m.get("value")
                .unwrap_or(m)
                .as_str()
                .and_then(|id| Uuid::parse_str(id.trim()).ok())
                .ok_or_else(|| invalid("A member is named by the id of a user."))
        })
        .collect()
}

async fn members_now(tx: &mut Tx, id: Uuid) -> Done<BTreeSet<Uuid>> {
    let all: Vec<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM directory_group_members WHERE group_id = $1")
            .bind(id)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(all.into_iter().collect())
}

/// A group as it has to be: its name, and exactly these members, whose roles follow.
async fn write_group(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    name: &str,
    external: Option<&str>,
    members: &BTreeSet<Uuid>,
) -> Done<()> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 500 || name.chars().any(char::is_control) {
        return Err(invalid("displayName is needed, with at most 500 characters."));
    }
    // One change of the groups at a time: roles are compared before and after.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('directory-groups:' || $1::text, 0))")
        .bind(scope.tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let was = members_now(tx, id).await?;
    let touched: Vec<Uuid> = was.union(members).copied().collect();
    let before = given_by_groups(tx, scope.tenant_id, &touched).await?;
    sqlx::query(
        "INSERT INTO directory_groups (id, tenant_id, name, external_id) VALUES ($1, $2, $3, $4)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, updated_at = now(),
             external_id = coalesce(excluded.external_id, directory_groups.external_id)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(name)
    .bind(external)
    .execute(&mut **tx)
    .await
    .map_err(
        |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
            Some("23505") => taken("There is a group with this name."),
            _ => db_err(e).into(),
        },
    )?;
    let gone: Vec<Uuid> = was.difference(members).copied().collect();
    let new: Vec<Uuid> = members.difference(&was).copied().collect();
    sqlx::query("DELETE FROM directory_group_members WHERE group_id = $1 AND user_id = ANY ($2)")
        .bind(id)
        .bind(&gone)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let known = sqlx::query(
        "INSERT INTO directory_group_members (group_id, user_id, tenant_id)
         SELECT $1, u.id, $2 FROM admin_list_users() u WHERE u.id = ANY ($3)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(&new)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if known != new.len() as u64 {
        return Err(invalid("A member of this group has no account here."));
    }
    follow_groups(tx, scope, &before).await?;
    Ok(())
}

/// What a whole group says: its name, its identifier there, its members.
type ToldGroup = (Option<String>, Option<String>, Option<BTreeSet<Uuid>>);

fn told_group(resource: &Value) -> Done<ToldGroup> {
    let all = resource
        .as_object()
        .ok_or_else(|| Refusal::new(400, Some("invalidSyntax"), "A group is a JSON object."))?;
    let (mut name, mut external, mut members) = (None, None, None);
    for (k, v) in all {
        match plain_path(k).as_str() {
            "displayname" => name = words(v),
            "externalid" => external = checked_external(v.as_str())?,
            "members" => members = Some(members_of(v)?),
            _ => {}
        }
    }
    Ok((name, external, members))
}

pub async fn add_group(tx: &mut Tx, scope: Scope, resource: &Value, base: &str) -> Done<Value> {
    let (name, external, members) = told_group(resource)?;
    let many: i64 = sqlx::query_scalar("SELECT count(*) FROM directory_groups")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if many >= MOST_GROUPS {
        return Err(Refusal::new(
            413,
            Some("tooMany"),
            "There are too many groups here.",
        ));
    }
    let id = bragnan_core::ids::new_id();
    write_group(
        tx,
        scope,
        id,
        &name.unwrap_or_default(),
        external.as_deref(),
        &members.unwrap_or_default(),
    )
    .await?;
    let g = one_group(tx, id).await?;
    group_resource(tx, &g, base, true).await
}

pub async fn replace_group(tx: &mut Tx, scope: Scope, id: Uuid, resource: &Value, base: &str) -> Done<Value> {
    let was = one_group(tx, id).await?;
    let (name, external, members) = told_group(resource)?;
    write_group(
        tx,
        scope,
        id,
        name.as_deref().unwrap_or(&was.name),
        external.as_deref(),
        &members.unwrap_or_default(),
    )
    .await?;
    let g = one_group(tx, id).await?;
    group_resource(tx, &g, base, true).await
}

pub async fn patch_group(tx: &mut Tx, scope: Scope, id: Uuid, request: &Value, base: &str) -> Done<Value> {
    let was = one_group(tx, id).await?;
    let mut name = was.name;
    let mut external = None;
    let mut members = members_now(tx, id).await?;
    for step in steps(request)? {
        // Without a path, the attributes to change are in the value.
        let parts: Vec<(String, Value)> = match step.path {
            Some(p) => vec![(p, step.value)],
            None => step
                .value
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (plain_path(k), v.clone()))
                .collect(),
        };
        for (path, value) in parts {
            match (path.as_str(), step.action) {
                ("members", Action::Add) => members.extend(members_of(&value)?),
                ("members", Action::Replace) => members = members_of(&value)?,
                // Without anybody named, everybody.
                ("members", Action::Remove) if value.is_null() => members.clear(),
                ("members", Action::Remove) => {
                    for m in members_of(&value)? {
                        members.remove(&m);
                    }
                }
                ("displayname", Action::Add | Action::Replace) => name = words(&value).unwrap_or_default(),
                ("externalid", Action::Add | Action::Replace) => external = checked_external(value.as_str())?,
                _ => {}
            }
        }
    }
    write_group(tx, scope, id, &name, external.as_deref(), &members).await?;
    let g = one_group(tx, id).await?;
    group_resource(tx, &g, base, true).await
}

pub async fn remove_group(tx: &mut Tx, scope: Scope, id: Uuid) -> Done<()> {
    let g = one_group(tx, id).await?;
    write_group(tx, scope, id, &g.name, None, &BTreeSet::new()).await?;
    sqlx::query("DELETE FROM directory_groups WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ── What is offered ──────────────────────────────────────────────────────────

pub fn service_provider(base: &str) -> Value {
    json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig"],
        "patch": { "supported": true },
        "bulk": { "supported": false, "maxOperations": 0, "maxPayloadSize": 0 },
        "filter": { "supported": true, "maxResults": MOST },
        "changePassword": { "supported": false },
        "sort": { "supported": false },
        "etag": { "supported": false },
        "authenticationSchemes": [{
            "type": "oauthbearertoken", "name": "Key of the directory",
            "description": "The key made in Bragnan, sent as a bearer token.", "primary": true,
        }],
        "meta": { "resourceType": "ServiceProviderConfig", "location": format!("{base}/ServiceProviderConfig") },
    })
}

pub fn resource_types(base: &str) -> Value {
    let all: Vec<Value> = [("User", "/Users", USER), ("Group", "/Groups", GROUP)]
        .iter()
        .map(|(name, endpoint, schema)| {
            json!({
                "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ResourceType"],
                "id": name, "name": name, "endpoint": endpoint, "schema": schema,
                "meta": { "resourceType": "ResourceType", "location": format!("{base}/ResourceTypes/{name}") },
            })
        })
        .collect();
    json!({
        "schemas": [LIST], "totalResults": all.len(), "startIndex": 1, "itemsPerPage": all.len(), "Resources": all,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_one_equality_is_understood() {
        let ask = |f: &str| one_equality(f);
        assert_eq!(
            ask("userName eq \"Ada@example.org\""),
            Some(("username".into(), "Ada@example.org".into()))
        );
        assert_eq!(
            ask(&format!("{USER}:userName Eq \"a\\\"b\"")),
            Some(("username".into(), "a\"b".into()))
        );
        for wrong in [
            "userName sw \"a\"",
            "userName eq a",
            "userName eq \"a\" and active eq \"b\"",
            "",
        ] {
            assert_eq!(ask(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_page_starts_at_one_and_has_an_end() {
        let asked = Asked::read(None, Some(0), Some(100_000), Some("Members")).unwrap();
        assert_eq!((asked.start, asked.count, asked.without_members), (1, MOST, true));
        assert_eq!(Asked::read(None, Some(-4), Some(-1), None).unwrap().count, 0);
        let page =
            Asked::read(None, Some(2), Some(1), None)
                .unwrap()
                .page(vec![json!(1), json!(2), json!(3)]);
        assert_eq!(page["totalResults"], 3);
        assert_eq!(page["Resources"], json!([2]));
    }

    #[test]
    fn each_directory_writes_a_person_its_own_way() {
        let whole = Told::whole(&json!({
            "schemas": [USER], "userName": "ada", "externalId": "e-1", "active": "True",
            "name": { "givenName": "Ada", "familyName": "Lovelace" }, "title": "Countess",
            "emails": [{ "value": "home@example.org" }, { "value": "Ada@example.org", "primary": true }],
        }))
        .unwrap();
        assert_eq!(whole.email.as_deref(), Some("Ada@example.org"));
        assert_eq!(whole.active, Some(true));
        assert_eq!(whole.name().unwrap().whole(), "Ada Lovelace");
        assert_eq!(
            Told::whole(&json!({ "active": "maybe" })).unwrap_err().status,
            400
        );

        // Microsoft Entra: words for booleans, capitals, whole paths as names.
        let entra = steps(&json!({ "Operations": [
            { "op": "Replace", "path": "active", "value": "False" },
            { "op": "Add", "value": { "name.givenName": "Ada", "urn:ietf:params:scim:schemas:core:2.0:User:userName": "x" } },
        ] }))
        .unwrap();
        assert_eq!(entra[0].path.as_deref(), Some("active"));
        assert_eq!(truth(&entra[0].value), Some(false));
        assert!(entra[1].path.is_none());
        assert_eq!(plain_path(&format!("{USER}:userName")), "username");
    }

    #[test]
    fn a_member_is_taken_out_by_its_path_or_by_its_value() {
        let id = Uuid::now_v7();
        for op in [
            json!({ "op": "remove", "path": format!("members[value eq \"{id}\"]") }),
            json!({ "op": "Remove", "path": "members", "value": [{ "value": id }] }),
        ] {
            let all = steps(&json!({ "Operations": [op] })).unwrap();
            assert_eq!(all[0].path.as_deref(), Some("members"));
            assert_eq!(members_of(&all[0].value).unwrap(), BTreeSet::from([id]));
        }
        let wrong = json!({ "Operations": [{ "op": "remove", "path": "members[display eq \"x\"]" }] });
        assert_eq!(steps(&wrong).err().unwrap().kind, Some("invalidPath"));
        assert!(members_of(&json!([{ "value": "ada" }])).is_err());
    }
}
