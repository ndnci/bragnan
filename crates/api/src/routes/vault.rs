//! Vault items (V-002, W-009): logins, API keys, secure notes and TOTP keys.
//!
//! Plaintext only leaves the server on an explicit reveal by the owner or someone the item was
//! shared with, and every reveal (including one-time codes) is audited with its reason. Responses
//! are never cached (`Cache-Control: no-store` is global). Provider keys and connector tokens are
//! listed but managed by their own screens.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_vault::extra;
use bragnan_vault::items::{self, Item, ItemQuery};
use bragnan_vault::sources;
use bragnan_vault::store::{self, MetaUpdate, NewSecret, SecretKind};
use bragnan_vault::totp::Totp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::routes::memory::present;
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Days before `rotate_after` when an item is flagged for rotation.
const ROTATION_NOTICE_DAYS: i64 = 14;

#[derive(Serialize, ToSchema)]
#[schema(as = VaultItem)]
pub struct VaultItemDto {
    pub id: Uuid,
    pub workspace_id: Uuid,
    /// `login`, `api_key`, `note`, `totp`, `card`, or (managed elsewhere) `provider_key`,
    /// `connector_token`.
    pub kind: String,
    pub name: String,
    /// Site address, without credentials or query.
    pub url: Option<String>,
    /// Has a one-time code key.
    pub has_totp: bool,
    /// A card's brand and last four digits (ADR-0054); nothing else of it is in clear.
    pub card: Option<CardSummary>,
    /// The fields the person added, by name; what they hold comes with a reveal.
    pub extra: Vec<VaultFieldName>,
    /// Saved by the assistant for a sign-up it did not confirm (ADR-0042): saving the item keeps
    /// it, deleting it removes it.
    pub pending: bool,
    pub tags: Vec<String>,
    /// Managed by Models or Connections: listed only, never revealed or edited here.
    pub managed: bool,
    /// Owned by someone else and shared with the caller (read and reveal only).
    pub shared_with_me: bool,
    pub owner_name: Option<String>,
    /// How many people the caller shared it with.
    pub shares: i64,
    /// Read from a connected password manager (ADR-0048): listed and used here, changed there.
    pub source_id: Option<Uuid>,
    pub source_name: Option<String>,
    pub expired: bool,
    /// `rotate_after` is past or within 14 days.
    pub rotation_due: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub rotate_after: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// A field the person added to an item (ADR-0273), as it shows in clear.
#[derive(Serialize, ToSchema)]
pub struct VaultFieldName {
    /// Stays the same when the field is renamed.
    pub id: String,
    pub label: String,
}

/// A field to add to an item, or to keep in it.
#[derive(Deserialize, ToSchema)]
pub struct VaultFieldInput {
    /// The field as the item has it. Without one, the field is new.
    pub id: Option<String>,
    pub label: String,
    /// What it holds. Absent or empty, a field the item already has keeps its value.
    pub value: Option<String>,
}

fn changes(list: Vec<VaultFieldInput>) -> Vec<extra::Change> {
    list.into_iter()
        .map(|f| extra::Change {
            id: f.id,
            label: f.label,
            value: f.value,
        })
        .collect()
}

/// What a card shows in clear.
#[derive(Serialize, ToSchema)]
#[schema(as = VaultCardSummary)]
pub struct CardSummary {
    /// `visa`, `mastercard`, `amex`, `discover`, `jcb`, `diners`, `unionpay`, `maestro` or `card`.
    pub brand: String,
    pub last4: String,
}

impl From<Item> for VaultItemDto {
    fn from(i: Item) -> Self {
        let now = OffsetDateTime::now_utc();
        let m = i.meta;
        let kind = SecretKind::parse(&m.kind);
        Self {
            id: m.id,
            workspace_id: m.workspace_id,
            managed: !kind.is_some_and(items::user_managed),
            url: m.metadata.get("url").and_then(Value::as_str).map(str::to_owned),
            has_totp: m
                .metadata
                .get("two_factor")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            pending: bragnan_vault::created::is_pending(&m.metadata),
            extra: extra::named(&m.metadata)
                .into_iter()
                .map(|f| VaultFieldName {
                    id: f.id,
                    label: f.label,
                })
                .collect(),
            card: m.metadata.get("card").map(|c| CardSummary {
                brand: c["brand"].as_str().unwrap_or("card").to_owned(),
                last4: c["last4"].as_str().unwrap_or_default().to_owned(),
            }),
            kind: m.kind,
            name: m.name,
            tags: m.tags,
            shared_with_me: i.shared_with_me,
            owner_name: i.owner_name,
            shares: i.shares,
            source_id: i.source_id,
            source_name: i.source_name,
            expired: m.expires_at.is_some_and(|e| e <= now),
            rotation_due: m
                .rotate_after
                .is_some_and(|r| r <= now + time::Duration::days(ROTATION_NOTICE_DAYS)),
            expires_at: m.expires_at,
            rotate_after: m.rotate_after,
            last_used_at: m.last_used_at,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

#[derive(Deserialize, IntoParams)]
pub struct VaultQuery {
    /// `login`, `api_key`, `note`, `totp`, `provider_key` or `connector_token`.
    pub kind: Option<String>,
    /// Words of the name or the site address.
    pub q: Option<String>,
    pub tag: Option<String>,
}

fn parse_kind(s: &str) -> Result<SecretKind, Error> {
    SecretKind::parse(s).ok_or_else(|| Error::field("kind", "invalid"))
}

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

#[utoipa::path(get, operation_id = "listVaultItems", path = "/api/v1/vault/items", tag = "vault",
    params(VaultQuery), responses((status = 200, body = [VaultItemDto])))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<VaultQuery>,
) -> ApiResult<Json<Vec<VaultItemDto>>> {
    let query = ItemQuery {
        kind: q.kind.as_deref().map(parse_kind).transpose()?,
        q: q.q,
        tag: q.tag,
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = items::list(&mut tx, &query).await?;
    commit(tx).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct CreateVaultItem {
    /// Defaults to the personal workspace. Items can be shared with members of their workspace.
    pub workspace_id: Option<Uuid>,
    /// `login`, `api_key`, `note` or `totp`.
    pub kind: String,
    pub name: String,
    pub url: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Per kind: login `username`, `password`, `totp`, `notes`; api_key `key`, `notes`; note
    /// `text`; totp `secret` (Base32 or `otpauth://` URI), `notes`.
    #[serde(default)]
    #[schema(value_type = std::collections::HashMap<String, String>)]
    pub fields: Map<String, Value>,
    /// Fields of the person's own, under the names they give them, in this order.
    pub extra: Option<Vec<VaultFieldInput>>,
    /// An item of the caller to start from, of the same kind: what `fields` and `extra` leave out is taken from
    /// it, on the server. An empty string leaves a field out of the copy.
    pub copy_of: Option<Uuid>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub rotate_after: Option<OffsetDateTime>,
}

pub(crate) async fn personal_workspace(tx: &mut Tx) -> Result<Uuid, Error> {
    sqlx::query_scalar(
        "SELECT w.id FROM workspaces w WHERE w.kind = 'personal' AND w.created_by = app_user()
           AND w.id = ANY (app_workspaces())",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(|| Error::new(ErrorKind::Internal, "The personal workspace is missing."))
}

pub(crate) async fn writable_workspace(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let ok: Option<bool> = sqlx::query_scalar(
        "SELECT true FROM memberships WHERE workspace_id = $1 AND user_id = app_user() AND role <> 'viewer'",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    ok.map(|_| ())
        .ok_or_else(|| Error::field("workspace_id", "forbidden"))
}

pub(crate) fn opened(plain: &str) -> Result<Map<String, Value>, Error> {
    serde_json::from_str(plain).map_err(|_| Error::new(ErrorKind::Internal, "Unreadable item."))
}

/// The fields of an item with what the person changes: an empty string removes one.
fn merged(
    mut fields: Map<String, Value>,
    set: Map<String, Value>,
    added: Option<Vec<VaultFieldInput>>,
) -> Result<Value, Error> {
    if set.contains_key(extra::KEY) {
        return Err(Error::field("fields.extra", "unknown"));
    }
    if let Some(list) = added {
        let list = extra::changed(&fields, &changes(list))?;
        fields.insert(extra::KEY.into(), list);
    }
    fields.extend(set);
    Ok(Value::Object(fields))
}

fn sealed_fields(map: &Map<String, Value>) -> Result<Zeroizing<String>, Error> {
    serde_json::to_string(map)
        .map(Zeroizing::new)
        .map_err(|_| Error::field("fields", "invalid"))
}

#[utoipa::path(post, operation_id = "createVaultItem", path = "/api/v1/vault/items", tag = "vault",
    request_body = CreateVaultItem, responses((status = 201, body = VaultItemDto), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateVaultItem>,
) -> ApiResult<(StatusCode, Json<VaultItemDto>)> {
    let kind = parse_kind(&req.kind)?;
    if !items::user_managed(kind) {
        return Err(Error::field("kind", "managed").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let from = match req.copy_of {
        None => Map::new(),
        Some(id) => {
            let (item, of) = owned(&mut tx, id).await?;
            // A virtual card is made for one purchase: a copy of its number would be nothing.
            if of != kind || item.meta.metadata.get("issued").is_some() {
                return Err(Error::field("copy_of", "mismatch").into());
            }
            let plain = sources::reveal(&mut tx, &state.envelope, ctx.scope(), id, "user.duplicate").await?;
            opened(&plain)?
        }
    };
    let fields = items::check_fields(kind, &merged(from, req.fields, req.extra)?)?;
    let metadata = items::metadata_of(kind, req.url.as_deref(), &fields)?;
    let workspace_id = match req.workspace_id {
        Some(w) => {
            writable_workspace(&mut tx, w).await?;
            w
        }
        None => personal_workspace(&mut tx).await?,
    };
    let meta = store::create(
        &mut tx,
        &state.envelope,
        ctx.scope(),
        NewSecret {
            workspace_id,
            kind,
            name: req.name,
            metadata,
            tags: req.tags,
            fields: sealed_fields(&fields)?,
            expires_at: req.expires_at,
            rotate_after: req.rotate_after,
        },
    )
    .await?;
    let item = items::get(&mut tx, meta.id).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(item.into())))
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultShare)]
pub struct ShareDto {
    pub user_id: Uuid,
    pub display_name: String,
    pub avatar: crate::routes::me::AvatarDto,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultAccess)]
pub struct AccessDto {
    /// `vault.create`, `vault.reveal`, `vault.update`, `vault.update_fields`, `vault.share`, `vault.unshare`.
    pub action: String,
    /// `user`, `agent` or `system`.
    pub actor_type: String,
    pub actor_name: Option<String>,
    /// For reveals: `user.reveal`, `user.copy`, `user.totp`, or what used it (`provider.call`, …).
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultMember)]
pub struct MemberDto {
    pub user_id: Uuid,
    pub display_name: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultUse)]
pub struct UseDto {
    /// `api` (a connected API), `automation`, `source` (a password manager) or `cards` (a virtual card
    /// issuer).
    pub kind: String,
    pub id: Uuid,
    pub name: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultItemDetail)]
pub struct DetailDto {
    pub item: VaultItemDto,
    /// People it is shared with (owner only).
    pub shares: Vec<ShareDto>,
    /// Members of its workspace it could be shared with (owner only).
    pub candidates: Vec<MemberDto>,
    /// What of the caller's signs in with it.
    pub used_by: Vec<UseDto>,
    /// Latest accesses, newest first: all of them for the owner, the caller's own otherwise.
    pub history: Vec<AccessDto>,
}

#[utoipa::path(get, operation_id = "getVaultItem", path = "/api/v1/vault/items/{id}", tag = "vault",
    params(("id" = Uuid, Path)), responses((status = 200, body = DetailDto), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<DetailDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let item = items::get(&mut tx, id).await?;
    let owner = !item.shared_with_me;
    let shares = items::shares(&mut tx, id).await?;
    let candidates: Vec<(Uuid, String)> = if owner {
        sqlx::query_as(
            "SELECT m.user_id, u.display_name FROM memberships m JOIN users u ON u.id = m.user_id
             WHERE m.workspace_id = $1 AND m.user_id <> app_user()
               AND m.user_id NOT IN (SELECT user_id FROM secret_shares WHERE secret_id = $2)
             ORDER BY u.display_name",
        )
        .bind(item.meta.workspace_id)
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?
    } else {
        Vec::new()
    };
    let used_by = items::used_by(&mut tx, id).await?;
    let history = items::history(&mut tx, id).await?;
    let ids: Vec<Uuid> = shares.iter().map(|s| s.user_id).collect();
    let mut avatars = bragnan_identity::avatar::of_users(&mut tx, &ids).await?;
    commit(tx).await?;
    Ok(Json(DetailDto {
        item: item.into(),
        shares: shares
            .into_iter()
            .map(|s| ShareDto {
                avatar: avatars.remove(&s.user_id).unwrap_or_default().into(),
                user_id: s.user_id,
                display_name: s.display_name,
                created_at: s.created_at,
            })
            .collect(),
        candidates: candidates
            .into_iter()
            .map(|(user_id, display_name)| MemberDto {
                user_id,
                display_name,
            })
            .collect(),
        used_by: used_by
            .into_iter()
            .map(|u| UseDto {
                kind: u.kind,
                id: u.id,
                name: u.name,
            })
            .collect(),
        history: history
            .into_iter()
            .map(|h| AccessDto {
                action: h.action,
                actor_type: h.actor_type,
                actor_name: h.actor_name,
                reason: h.reason,
                created_at: h.created_at,
            })
            .collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateVaultItem {
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub expires_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub rotate_after: Option<Option<String>>,
    /// Fields to change: a value replaces the stored one, an empty string removes it, absent
    /// keys stay as they are.
    #[schema(value_type = Option<std::collections::HashMap<String, String>>)]
    pub fields: Option<Map<String, Value>>,
    /// Every field of the person's own, in this order: one that is not in the list is removed. Absent, they
    /// stay as they are.
    pub extra: Option<Vec<VaultFieldInput>>,
}

fn parse_time(field: &str, s: Option<String>) -> Result<Option<OffsetDateTime>, Error> {
    s.map(|s| {
        OffsetDateTime::parse(&s, &time::format_description::well_known::Rfc3339)
            .map_err(|_| Error::field(field, "invalid"))
    })
    .transpose()
}

async fn owned(tx: &mut Tx, id: Uuid) -> Result<(Item, SecretKind), Error> {
    let item = items::get(tx, id).await?;
    if item.shared_with_me {
        return Err(Error::forbidden());
    }
    let kind = SecretKind::parse(&item.meta.kind)
        .filter(|k| items::user_managed(*k))
        .ok_or_else(Error::forbidden)?;
    Ok((item, kind))
}

#[utoipa::path(patch, operation_id = "updateVaultItem", path = "/api/v1/vault/items/{id}", tag = "vault",
    params(("id" = Uuid, Path)), request_body = UpdateVaultItem,
    responses((status = 200, body = VaultItemDto), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateVaultItem>,
) -> ApiResult<Json<VaultItemDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (item, kind) = owned(&mut tx, id).await?;
    let mut has_totp = item
        .meta
        .metadata
        .get("two_factor")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // A card's brand and last digits and the names of the added fields, kept unless the contents change.
    let mut shown = item.meta.metadata.clone();
    if req.fields.is_some() || req.extra.is_some() {
        // An expired item cannot be decrypted: its new fields replace the old ones entirely.
        let expired = item
            .meta
            .expires_at
            .is_some_and(|e| e <= OffsetDateTime::now_utc());
        let current = if expired {
            Map::new()
        } else {
            opened(&store::reveal(&mut tx, &state.envelope, ctx.scope(), id, "user.edit").await?)?
        };
        let fields = items::check_fields(kind, &merged(current, req.fields.unwrap_or_default(), req.extra)?)?;
        has_totp = items::totp_of(kind, &Value::Object(fields.clone())).is_some();
        shown = items::metadata_of(kind, None, &fields)?;
        store::replace_fields(&mut tx, &state.envelope, ctx.scope(), id, sealed_fields(&fields)?).await?;
    }
    let url = match req.url {
        Some(u) => u,
        None => item
            .meta
            .metadata
            .get("url")
            .and_then(Value::as_str)
            .map(str::to_owned),
    };
    let mut metadata = items::metadata(url.as_deref(), has_totp)?;
    if let Value::Object(m) = &mut metadata {
        for key in ["card", extra::KEY] {
            if let Some(v) = shown.get(key) {
                m.insert(key.into(), v.clone());
            }
        }
    }
    store::update_meta(
        &mut tx,
        ctx.scope(),
        id,
        MetaUpdate {
            name: req.name,
            tags: req.tags,
            metadata: Some(metadata),
            expires_at: req.expires_at.map(|v| parse_time("expires_at", v)).transpose()?,
            rotate_after: req
                .rotate_after
                .map(|v| parse_time("rotate_after", v))
                .transpose()?,
        },
    )
    .await?;
    let item = items::get(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(item.into()))
}

#[utoipa::path(delete, operation_id = "deleteVaultItem", path = "/api/v1/vault/items/{id}", tag = "vault",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    owned(&mut tx, id).await?;
    store::delete(&mut tx, ctx.scope(), id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = VaultRevealRequest)]
pub struct RevealRequest {
    /// `reveal` (shown on screen) or `copy` (copied to the clipboard). Recorded in the history.
    pub purpose: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultFields)]
pub struct RevealDto {
    #[schema(value_type = std::collections::HashMap<String, String>)]
    pub fields: Map<String, Value>,
    /// What the fields of the person's own hold, by their id.
    #[schema(value_type = std::collections::HashMap<String, String>)]
    pub extra: Map<String, Value>,
}

/// Decrypts an item's fields for its owner or someone it was shared with. Audited.
#[utoipa::path(post, operation_id = "revealVaultItem", path = "/api/v1/vault/items/{id}/reveal", tag = "vault",
    params(("id" = Uuid, Path)), request_body = RevealRequest,
    responses((status = 200, body = RevealDto), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn reveal(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<RevealRequest>,
) -> ApiResult<Json<RevealDto>> {
    let reason = match req.purpose.as_str() {
        "reveal" => "user.reveal",
        "copy" => "user.copy",
        _ => return Err(Error::field("purpose", "invalid").into()),
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let item = items::get(&mut tx, id).await?;
    if !SecretKind::parse(&item.meta.kind).is_some_and(items::user_managed) {
        return Err(Error::forbidden().into());
    }
    let plain = sources::reveal(&mut tx, &state.envelope, ctx.scope(), id, reason).await?;
    let mut fields = opened(&plain)?;
    commit(tx).await?;
    let added = fields.remove(extra::KEY);
    let extra = added
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| Some((f["id"].as_str()?.to_owned(), f["value"].clone())))
        .collect();
    Ok(Json(RevealDto { fields, extra }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultCode)]
pub struct CodeDto {
    pub code: String,
    /// Seconds the code stays valid.
    pub remaining: u64,
    pub period: u64,
}

/// The current one-time code of an item with a TOTP key; the key itself stays in the vault.
#[utoipa::path(post, operation_id = "vaultItemCode", path = "/api/v1/vault/items/{id}/code", tag = "vault",
    params(("id" = Uuid, Path)), responses((status = 200, body = CodeDto), (status = 404, body = Problem)))]
pub async fn code(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<CodeDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let item = items::get(&mut tx, id).await?;
    let kind = SecretKind::parse(&item.meta.kind)
        .filter(|k| items::user_managed(*k))
        .ok_or_else(Error::not_found)?;
    let plain = sources::reveal(&mut tx, &state.envelope, ctx.scope(), id, "user.totp").await?;
    let totp = {
        let fields: Value =
            serde_json::from_str(&plain).map_err(|_| Error::new(ErrorKind::Internal, "Unreadable item."))?;
        let key = items::totp_of(kind, &fields).ok_or_else(Error::not_found)?;
        Totp::parse(key)?
    };
    let (code, remaining) = totp.now();
    commit(tx).await?;
    Ok(Json(CodeDto {
        code,
        remaining,
        period: totp.period,
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = VaultShareRequest)]
pub struct ShareRequest {
    pub user_id: Uuid,
}

#[utoipa::path(post, operation_id = "shareVaultItem", path = "/api/v1/vault/items/{id}/shares", tag = "vault",
    params(("id" = Uuid, Path)), request_body = ShareRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn share(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ShareRequest>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    owned(&mut tx, id).await?;
    store::share(&mut tx, ctx.scope(), id, req.user_id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, operation_id = "unshareVaultItem", path = "/api/v1/vault/items/{id}/shares/{user_id}", tag = "vault",
    params(("id" = Uuid, Path), ("user_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn unshare(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    owned(&mut tx, id).await?;
    store::unshare(&mut tx, ctx.scope(), id, user_id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── Import and export (V-004) ───────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
#[schema(as = VaultImportFile)]
pub struct ImportFile {
    /// The export file, Base64-encoded (10 MiB at most).
    pub data: String,
    /// `bitwarden_json`, `bitwarden_csv`, `1password_1pux`, `1password_csv`, `protonpass_json`,
    /// `protonpass_csv` or `lastpass_csv`; detected when absent.
    pub format: Option<String>,
}

fn read_file(f: &ImportFile) -> Result<bragnan_vault::transfer::Parsed, Error> {
    use base64::Engine;
    let format = f
        .format
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| bragnan_vault::transfer::Format::parse(s).ok_or_else(|| Error::field("format", "invalid")))
        .transpose()?;
    if f.data.len() > bragnan_vault::transfer::MAX_FILE / 3 * 4 + 8 {
        return Err(Error::field("file", "too_large"));
    }
    let bytes = Zeroizing::new(
        base64::engine::general_purpose::STANDARD
            .decode(f.data.trim())
            .map_err(|_| Error::field("file", "unreadable"))?,
    );
    bragnan_vault::transfer::parse(&bytes, format)
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultImportItem)]
pub struct ImportItemDto {
    pub index: usize,
    pub kind: String,
    pub name: String,
    pub url: Option<String>,
    pub username: Option<String>,
    pub has_password: bool,
    pub has_totp: bool,
    /// A card's brand and last four digits (ADR-0054).
    pub card: Option<CardSummary>,
    pub tags: Vec<String>,
    /// Already in the vault.
    pub duplicate_of: Option<Uuid>,
    /// Earlier in the same file.
    pub repeated: bool,
    /// Fixes made while reading: `totp_dropped`, and for cards `expiry_dropped`, `cvc_dropped`,
    /// `country_dropped`.
    pub notes: Vec<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultImportPreview)]
pub struct ImportPreviewDto {
    pub format: String,
    /// Entries left out (identities, empty entries, cards without a valid number…).
    pub skipped: usize,
    pub items: Vec<ImportItemDto>,
    /// Live imports: pass it back to the import, which is refused if the source changed.
    pub snapshot: Option<String>,
}

/// Reads an export file and lists what would be imported (no passwords), with duplicates.
#[utoipa::path(post, operation_id = "previewVaultImport", path = "/api/v1/vault/import/preview", tag = "vault",
    request_body = ImportFile, responses((status = 200, body = ImportPreviewDto), (status = 422, body = Problem)))]
pub async fn import_preview(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ImportFile>,
) -> ApiResult<Json<ImportPreviewDto>> {
    let parsed = read_file(&req)?;
    Ok(Json(preview_of(&state, &ctx, &parsed, None).await?))
}

async fn preview_of(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    parsed: &bragnan_vault::transfer::Parsed,
    snapshot: Option<String>,
) -> Result<ImportPreviewDto, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let existing = bragnan_vault::transfer::existing(&mut tx, &state.envelope, ctx.scope()).await?;
    commit(tx).await?;
    let items = bragnan_vault::transfer::preview(parsed, &existing)
        .into_iter()
        .map(|p| ImportItemDto {
            index: p.index,
            kind: p.kind.into(),
            name: p.name,
            url: p.url,
            username: p.username,
            has_password: p.has_password,
            has_totp: p.has_totp,
            card: p.card.map(|c| CardSummary {
                brand: c["brand"].as_str().unwrap_or("card").to_owned(),
                last4: c["last4"].as_str().unwrap_or_default().to_owned(),
            }),
            tags: p.tags,
            duplicate_of: p.duplicate_of,
            repeated: p.repeated,
            notes: p.notes.into_iter().map(str::to_owned).collect(),
        })
        .collect();
    Ok(ImportPreviewDto {
        format: parsed.format.as_str().into(),
        skipped: parsed.skipped,
        items,
        snapshot,
    })
}

#[derive(Deserialize, ToSchema)]
#[schema(as = VaultImportRequest)]
pub struct ImportRequest {
    #[serde(flatten)]
    pub file: ImportFile,
    /// Indexes from the preview to import.
    pub indices: Vec<usize>,
    /// Defaults to the personal workspace.
    pub workspace_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultImportResult)]
pub struct ImportResultDto {
    pub created: usize,
}

/// Imports the chosen entries of an export file, all or nothing.
#[utoipa::path(post, operation_id = "importVault", path = "/api/v1/vault/import", tag = "vault",
    request_body = ImportRequest, responses((status = 200, body = ImportResultDto), (status = 422, body = Problem)))]
pub async fn import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ImportRequest>,
) -> ApiResult<Json<ImportResultDto>> {
    let parsed = read_file(&req.file)?;
    let created = import_chosen(&state, &ctx, parsed, req.indices, req.workspace_id).await?;
    Ok(Json(ImportResultDto { created }))
}

async fn import_chosen(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    parsed: bragnan_vault::transfer::Parsed,
    indices: Vec<usize>,
    workspace_id: Option<Uuid>,
) -> Result<usize, Error> {
    let chosen: std::collections::HashSet<usize> = indices.into_iter().collect();
    if chosen.is_empty() {
        return Err(Error::field("indices", "required"));
    }
    if chosen.iter().any(|i| *i >= parsed.items.len()) {
        return Err(Error::field("indices", "invalid"));
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let workspace_id = match workspace_id {
        Some(w) => {
            writable_workspace(&mut tx, w).await?;
            w
        }
        None => personal_workspace(&mut tx).await?,
    };
    let created = bragnan_vault::transfer::import(
        &mut tx,
        &state.envelope,
        ctx.scope(),
        workspace_id,
        parsed,
        &chosen,
    )
    .await?;
    commit(tx).await?;
    Ok(created)
}

// ── Live import (V-004b) ────────────────────────────────────────────────────

#[derive(Serialize, ToSchema)]
#[schema(as = VaultLiveSources)]
pub struct LiveSourcesDto {
    /// Private-network origins the administrator allows (`BRAGNAN_VAULT_IMPORT_PRIVATE`). Other
    /// sources must be public HTTPS addresses.
    pub private_origins: Vec<String>,
}

/// Which addresses a live import may read.
#[utoipa::path(get, operation_id = "getVaultLiveSources", path = "/api/v1/vault/import/live", tag = "vault",
    responses((status = 200, body = LiveSourcesDto), (status = 401, body = Problem)))]
pub async fn live_sources(State(state): State<AppState>, Authed(_ctx): Authed) -> Json<LiveSourcesDto> {
    Json(LiveSourcesDto {
        private_origins: state.cfg.vault_import_private.clone(),
    })
}

/// A running password manager to read from. Never stored; the token is wiped after the request.
#[derive(Deserialize, ToSchema)]
#[schema(as = VaultLiveSource)]
pub struct LiveSource {
    /// `1password_connect` or `bitwarden_serve`.
    pub source: String,
    /// Base address, e.g. `http://127.0.0.1:8087` for `bw serve`.
    pub url: String,
    /// 1Password Connect token (required for that source).
    pub token: Option<String>,
}

impl Drop for LiveSource {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        if let Some(t) = self.token.as_mut() {
            t.zeroize();
        }
    }
}

async fn read_live(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    src: &LiveSource,
) -> Result<bragnan_vault::transfer::Parsed, Error> {
    // Each read reaches another server: limit them like sign-in attempts.
    if !state.auth_limiter.check(&format!("vault-live|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    let source =
        bragnan_vault::live::Source::parse(&src.source).ok_or_else(|| Error::field("source", "invalid"))?;
    bragnan_vault::live::read(bragnan_vault::live::Target {
        source,
        url: &src.url,
        token: src.token.as_deref(),
        private_origins: &state.cfg.vault_import_private,
    })
    .await
}

/// Reads a running password manager and lists what would be imported (no passwords).
#[utoipa::path(post, operation_id = "previewVaultLiveImport", path = "/api/v1/vault/import/live/preview", tag = "vault",
    request_body = LiveSource,
    responses((status = 200, body = ImportPreviewDto), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn live_preview(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<LiveSource>,
) -> ApiResult<Json<ImportPreviewDto>> {
    let parsed = read_live(&state, &ctx, &req).await?;
    let snapshot = bragnan_vault::transfer::snapshot(&parsed);
    Ok(Json(preview_of(&state, &ctx, &parsed, Some(snapshot)).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = VaultLiveImportRequest)]
pub struct LiveImportRequest {
    #[serde(flatten)]
    pub source: LiveSource,
    /// Indexes from the preview to import.
    pub indices: Vec<usize>,
    /// The preview's snapshot.
    pub snapshot: String,
    /// Defaults to the personal workspace.
    pub workspace_id: Option<Uuid>,
}

/// Reads the source again and imports the chosen entries, all or nothing. Refused when the
/// source changed since the preview.
#[utoipa::path(post, operation_id = "importVaultLive", path = "/api/v1/vault/import/live", tag = "vault",
    request_body = LiveImportRequest,
    responses((status = 200, body = ImportResultDto), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn live_import(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<LiveImportRequest>,
) -> ApiResult<Json<ImportResultDto>> {
    let parsed = read_live(&state, &ctx, &req.source).await?;
    if bragnan_vault::transfer::snapshot(&parsed) != req.snapshot {
        return Err(Error::new(
            ErrorKind::Conflict,
            "The password manager changed since the preview. Preview it again.",
        )
        .into());
    }
    let created = import_chosen(&state, &ctx, parsed, req.indices, req.workspace_id).await?;
    Ok(Json(ImportResultDto { created }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = VaultExportRequest)]
pub struct ExportRequest {
    /// `bitwarden_json` or `csv` (Bitwarden CSV columns).
    pub format: String,
    /// The account password, to confirm.
    pub password: String,
}

/// Downloads the caller's own items unencrypted. Asks for the account password; audited.
#[utoipa::path(post, operation_id = "exportVault", path = "/api/v1/vault/export", tag = "vault",
    request_body = ExportRequest,
    responses((status = 200, description = "The export file", content_type = "application/octet-stream"),
        (status = 403, body = Problem), (status = 429, body = Problem)))]
pub async fn export(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ExportRequest>,
) -> ApiResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let format = match req.format.as_str() {
        "bitwarden_json" => bragnan_vault::transfer::ExportFormat::BitwardenJson,
        "csv" => bragnan_vault::transfer::ExportFormat::Csv,
        _ => return Err(Error::field("format", "invalid").into()),
    };
    if !state.auth_limiter.check(&format!("vault-export|{}", ctx.user_id)) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    if !bragnan_identity::password::verify_user(&state.db, ctx.user_id, req.password).await? {
        return Err(Error::field("password", "incorrect").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let body = bragnan_vault::transfer::export(&mut tx, &state.envelope, ctx.scope(), format).await?;
    commit(tx).await?;
    let (name, mime) = match format {
        bragnan_vault::transfer::ExportFormat::BitwardenJson => ("bragnan-vault.json", "application/json"),
        bragnan_vault::transfer::ExportFormat::Csv => ("bragnan-vault.csv", "text/csv; charset=utf-8"),
    };
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, mime.to_owned()),
            (
                axum::http::header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
            (axum::http::header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        body.to_string(),
    )
        .into_response())
}
