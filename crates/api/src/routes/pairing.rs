//! Device pairing (B-013): the instance's signed discovery document, one-time pairing codes for a
//! signed-in person, and the device side that trades a code for its own session.

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use bragnan_core::{Error, ErrorKind};
use bragnan_identity::{SessionKind, pairing};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{Authed, ClientMeta, limit_key},
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = InstanceDiscovery)]
pub struct DiscoveryDto {
    /// The signed JSON document, exactly as signed: `protocol`, `instance_id`, `url`, `api`,
    /// `public_key` (Ed25519, Base64url), `fingerprint` and `issued_at`.
    pub document: String,
    /// Ed25519 signature of `document`'s UTF-8 bytes, Base64url.
    pub signature: String,
}

/// Public: who this instance is. Devices verify the signature against the fingerprint they pinned
/// when pairing before they follow a new URL.
#[utoipa::path(get, path = "/.well-known/bragnan", tag = "pairing",
    responses((status = 200, body = DiscoveryDto)))]
pub async fn discovery(State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    let id = pairing::identity(&state.db, &state.envelope).await?;
    let signed = pairing::discovery(&id, &state.cfg.public_url)?;
    Ok((
        [(header::CACHE_CONTROL, "public, max-age=300")],
        Json(DiscoveryDto {
            document: signed.document,
            signature: signed.signature,
        }),
    ))
}

#[derive(Serialize, ToSchema)]
#[schema(as = DevicePairing)]
pub struct PairingDto {
    pub id: Uuid,
    /// `mobile`, `extension`, `cli`, `desktop` or `computer`.
    pub kind: String,
    pub label: Option<String>,
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: String,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub consumed_at: Option<String>,
    /// The session of the device, once it used the code.
    pub session_id: Option<Uuid>,
}

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

impl From<pairing::Pairing> for PairingDto {
    fn from(p: pairing::Pairing) -> Self {
        Self {
            id: p.id,
            kind: p.kind,
            label: p.label,
            expires_at: rfc3339(p.expires_at),
            consumed_at: p.consumed_at.map(rfc3339),
            session_id: p.session_id,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = CreatePairing)]
pub struct CreateRequest {
    /// `mobile`, `extension`, `cli`, `desktop` or `computer`.
    pub kind: String,
    /// Shown in the device list until the device names itself.
    #[serde(default)]
    pub label: Option<String>,
    /// Given by a program that asks for its own pairing: the SHA-256 of a secret it keeps, in base64url
    /// without padding. The code then works only with that secret.
    #[serde(default)]
    pub challenge: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = NewDevicePairing)]
pub struct NewPairingDto {
    pub pairing: PairingDto,
    /// One-time code (10 minutes), for typing by hand.
    pub code: String,
    /// `bragnan://pair?url=…&code=…&fp=…`, for the QR code.
    pub link: String,
    /// The instance fingerprint the device must see before it trusts the server.
    pub fingerprint: String,
    /// This instance's public URL.
    pub url: String,
}

#[utoipa::path(post, operation_id = "createPairing", path = "/api/v1/me/pairings", tag = "pairing", request_body = CreateRequest,
    responses((status = 201, body = NewPairingDto), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateRequest>,
) -> ApiResult<(StatusCode, Json<NewPairingDto>)> {
    let kind = match req.kind.as_str() {
        "mobile" => SessionKind::Mobile,
        "extension" => SessionKind::Extension,
        "cli" => SessionKind::Cli,
        "desktop" => SessionKind::Desktop,
        // What a role lets connect, whichever way it is connected.
        "computer" => {
            ctx.require(bragnan_core::access::Capability::Connect)?;
            SessionKind::Computer
        }
        _ => return Err(Error::field("kind", "invalid").into()),
    };
    let id = pairing::identity(&state.db, &state.envelope).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = pairing::create(
        &mut tx,
        ctx.scope(),
        &id,
        &state.cfg.public_url,
        kind,
        req.label.as_deref(),
        req.challenge.as_deref(),
    )
    .await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok((
        StatusCode::CREATED,
        Json(NewPairingDto {
            pairing: p.pairing.into(),
            code: p.code.expose().clone(),
            link: p.link.expose().clone(),
            fingerprint: p.fingerprint,
            url: state.cfg.public_url.trim_end_matches('/').to_owned(),
        }),
    ))
}

#[utoipa::path(get, operation_id = "listPairings", path = "/api/v1/me/pairings", tag = "pairing",
    responses((status = 200, body = [PairingDto])))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<PairingDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = pairing::list(&mut tx, ctx.scope()).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(get, operation_id = "getPairing", path = "/api/v1/me/pairings/{id}", tag = "pairing",
    params(("id" = Uuid, Path)), responses((status = 200, body = PairingDto), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<PairingDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = pairing::get(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(p.into()))
}

#[utoipa::path(delete, operation_id = "cancelPairing", path = "/api/v1/me/pairings/{id}", tag = "pairing",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn cancel(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let done = pairing::cancel(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    if done {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::not_found().into())
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RedeemPairing)]
pub struct RedeemRequest {
    pub code: String,
    /// How the device calls itself (e.g. "Ada's phone").
    #[serde(default)]
    pub device_name: Option<String>,
    /// The secret whose hash was given as `challenge` when the code was made.
    #[serde(default)]
    pub verifier: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = PairedDevice)]
pub struct RedeemDto {
    /// The session of this device: what the instance calls it.
    pub id: Uuid,
    /// `mobile`, `extension`, `cli`, `desktop` or `computer`.
    pub kind: String,
    /// Access token (15 minutes).
    pub token: String,
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: String,
    /// Single-use refresh token for `/auth/refresh`; keep it in secure storage.
    pub refresh_token: String,
    /// Pin this: later discovery documents must be signed by the same key.
    pub fingerprint: String,
    pub instance_id: Uuid,
}

/// Device side: trade a one-time pairing code for this device's own session.
#[utoipa::path(post, path = "/api/v1/auth/pair", tag = "pairing", request_body = RedeemRequest,
    responses((status = 200, body = RedeemDto), (status = 401, body = Problem), (status = 429, body = Problem)))]
pub async fn redeem(
    State(state): State<AppState>,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<RedeemRequest>,
) -> ApiResult<Json<RedeemDto>> {
    if !state.auth_limiter.check(&limit_key(&meta, "pair")) {
        return Err(Error::new(ErrorKind::RateLimited, "Too many attempts. Try again later.").into());
    }
    let id = pairing::identity(&state.db, &state.envelope).await?;
    let (s, kind) = pairing::redeem(
        &state.db,
        &req.code,
        req.verifier.as_deref(),
        req.device_name.as_deref(),
        state.cfg.device_ttl,
        &meta,
    )
    .await?;
    Ok(Json(RedeemDto {
        id: s.id,
        kind: kind.as_str().into(),
        token: s.token.expose().clone(),
        expires_at: rfc3339(s.expires_at),
        refresh_token: s
            .refresh_token
            .as_ref()
            .map(|r| r.expose().clone())
            .ok_or_else(|| Error::new(ErrorKind::Internal, "missing refresh token"))?,
        fingerprint: id.fingerprint(),
        instance_id: id.instance_id,
    }))
}
