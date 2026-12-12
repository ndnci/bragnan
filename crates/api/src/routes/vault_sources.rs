//! Password managers connected to the vault (ADR-0048): 1Password Connect, read-only, limited to
//! the vaults chosen. Their items are listed with the others; their values are read from the
//! password manager each time something uses them. The token is kept in the vault and never
//! returned.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::db_err;
use bragnan_vault::sources::{self, Connection, NewSource, VaultSource};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::routes::vault::{personal_workspace, writable_workspace};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = VaultSource)]
pub struct VaultSourceDto {
    pub id: Uuid,
    /// `1password_connect`.
    pub kind: String,
    pub name: String,
    pub url: String,
    /// The password manager's vaults Bragnan reads.
    pub vault_ids: Vec<String>,
    /// Items listed from it at the last sync.
    pub items: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
    /// Why the last sync failed: `unreachable`, `unauthorized`, `not_allowed`, `too_many`...
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl From<VaultSource> for VaultSourceDto {
    fn from(s: VaultSource) -> Self {
        Self {
            id: s.id,
            kind: s.kind,
            name: s.name,
            url: s.url,
            vault_ids: s.vault_ids,
            items: s.items,
            synced_at: s.synced_at,
            error: s.error,
            created_at: s.created_at,
        }
    }
}

#[utoipa::path(get, operation_id = "listVaultSources", path = "/api/v1/vault/sources", tag = "vault",
    responses((status = 200, body = [VaultSourceDto])))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<VaultSourceDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = sources::list_sources(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

/// How to reach a 1Password Connect server. The token is wiped after the request.
#[derive(Deserialize, ToSchema)]
#[schema(as = VaultSourceAccess)]
pub struct Access {
    /// Base address of the Connect server, e.g. `https://connect.example.org`.
    pub url: String,
    /// A Connect token that reads only the vaults meant for Bragnan.
    pub token: String,
}

impl Drop for Access {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.token.zeroize();
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = VaultSourceVault)]
pub struct RemoteVaultDto {
    pub id: String,
    pub name: String,
}

fn limited(state: &AppState, user: Uuid) -> Result<(), Error> {
    // Each call reaches another server: limited like sign-in attempts.
    if state.auth_limiter.check(&format!("vault-source|{user}")) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ))
    }
}

/// The vaults a token can read, to choose the ones Bragnan reads.
#[utoipa::path(post, operation_id = "listVaultSourceVaults", path = "/api/v1/vault/sources/vaults", tag = "vault",
    request_body = Access,
    responses((status = 200, body = [RemoteVaultDto]), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn vaults(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Access>,
) -> ApiResult<Json<Vec<RemoteVaultDto>>> {
    limited(&state, ctx.user_id)?;
    let found = sources::vaults(&Connection {
        url: &req.url,
        token: &req.token,
    })
    .await?;
    Ok(Json(
        found
            .into_iter()
            .map(|v| RemoteVaultDto {
                id: v.id,
                name: v.name,
            })
            .collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ConnectVaultSource)]
pub struct ConnectRequest {
    #[serde(flatten)]
    pub access: Access,
    pub name: String,
    /// The vaults to read (from `vault/sources/vaults`): one made for Bragnan, ideally.
    pub vault_ids: Vec<String>,
    /// Defaults to the personal workspace.
    pub workspace_id: Option<Uuid>,
}

/// Connects a password manager: checks that the token reads the chosen vaults, saves it, and
/// lists their items.
#[utoipa::path(post, operation_id = "connectVaultSource", path = "/api/v1/vault/sources", tag = "vault",
    request_body = ConnectRequest,
    responses((status = 201, body = VaultSourceDto), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn connect(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ConnectRequest>,
) -> ApiResult<(StatusCode, Json<VaultSourceDto>)> {
    limited(&state, ctx.user_id)?;
    let readable = sources::vaults(&Connection {
        url: &req.access.url,
        token: &req.access.token,
    })
    .await?;
    if req.vault_ids.is_empty() || !req.vault_ids.iter().all(|v| readable.iter().any(|r| &r.id == v)) {
        return Err(Error::field("vault_ids", "invalid").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let workspace_id = match req.workspace_id {
        Some(id) => {
            writable_workspace(&mut tx, id).await?;
            id
        }
        None => personal_workspace(&mut tx).await?,
    };
    let source = sources::create(
        &mut tx,
        &state.envelope,
        ctx.scope(),
        NewSource {
            workspace_id,
            name: req.name.clone(),
            url: req.access.url.clone(),
            token: Zeroizing::new(req.access.token.clone()),
            vault_ids: req.vault_ids.clone(),
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    let source = sources::sync(&state.db, &state.envelope, ctx.scope(), source.id).await?;
    Ok((StatusCode::CREATED, Json(source.into())))
}

/// Lists the password manager's items again (Bragnan also does every hour).
#[utoipa::path(post, operation_id = "syncVaultSource", path = "/api/v1/vault/sources/{id}/sync", tag = "vault",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = VaultSourceDto), (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn sync(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<VaultSourceDto>> {
    limited(&state, ctx.user_id)?;
    let source = sources::sync(&state.db, &state.envelope, ctx.scope(), id).await?;
    Ok(Json(source.into()))
}

/// Disconnects a password manager: its token and the items listed from it are removed from
/// Bragnan; nothing changes in the password manager.
#[utoipa::path(delete, operation_id = "disconnectVaultSource", path = "/api/v1/vault/sources/{id}", tag = "vault",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn disconnect(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    sources::delete(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
