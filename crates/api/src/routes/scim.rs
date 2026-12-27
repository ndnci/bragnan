//! What a company directory calls to keep accounts and groups here: SCIM 2.0 (ADR-0208).
//!
//! These addresses know nobody but the key of the directory: neither a session nor an API token opens them, and
//! that key opens nothing else. They are not part of the API of Bragnan's own programs, so the OpenAPI document
//! leaves them out: the standard describes them.

use axum::{
    body::Bytes,
    extract::{FromRequestParts, Path, Query, State},
    http::{StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use bragnan_db::{Scope, Tx, db_err};
use bragnan_identity::scim::{self, Asked, Refusal};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::state::AppState;

pub const PATH: &str = "/api/v1/scim/v2";
/// Off until an administrator turns it on.
pub const FEATURE: &str = "scim";

pub struct Refused(Refusal);

impl<E: Into<Refusal>> From<E> for Refused {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}

fn answer(status: StatusCode, body: &Value) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "application/scim+json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body.to_string(),
    )
        .into_response()
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        answer(status, &self.0.body())
    }
}

type Answer = Result<Response, Refused>;

/// The directory, by its key: whom it acts for.
pub struct AsDirectory(Scope);

impl FromRequestParts<AppState> for AsDirectory {
    type Rejection = Refused;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        if !state.cfg.features.has(FEATURE) {
            return Err(Refused(Refusal::new(
                404,
                None,
                "Accounts are not kept by a directory here.",
            )));
        }
        let key = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| {
                v.split_once(' ')
                    .filter(|(kind, _)| kind.eq_ignore_ascii_case("bearer"))
            })
            .map(|(_, key)| key.trim())
            .unwrap_or_default();
        match scim::authenticate(&state.db, key).await? {
            Some(scope) => Ok(Self(scope)),
            None => Err(Refused(Refusal::new(
                401,
                None,
                "This key does not open the directory of this instance.",
            ))),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Params {
    filter: Option<String>,
    start_index: Option<i64>,
    count: Option<i64>,
    excluded_attributes: Option<String>,
}

impl Params {
    fn asked(&self) -> Result<Asked, Refused> {
        Ok(Asked::read(
            self.filter.as_deref(),
            self.start_index,
            self.count,
            self.excluded_attributes.as_deref(),
        )?)
    }
}

fn base(state: &AppState) -> String {
    format!("{}{PATH}", state.cfg.public_url.trim_end_matches('/'))
}

fn read(body: &Bytes) -> Result<Value, Refused> {
    serde_json::from_slice(body).map_err(|_| {
        Refused(Refusal::new(
            400,
            Some("invalidSyntax"),
            "This is not valid JSON.",
        ))
    })
}

/// An identifier that is not one of ours names nothing.
fn known(id: &str) -> Result<Uuid, Refused> {
    Uuid::parse_str(id).map_err(|_| Refused(Refusal::new(404, None, "There is no such resource.")))
}

async fn commit(tx: Tx) -> Result<(), Refused> {
    Ok(tx.commit().await.map_err(db_err)?)
}

pub async fn list_users(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Query(q): Query<Params>,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::users(&mut tx, &q.asked()?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::OK, &v))
}

pub async fn add_user(State(state): State<AppState>, AsDirectory(scope): AsDirectory, body: Bytes) -> Answer {
    let v = scim::add_user(&state.db, scope, &read(&body)?, &base(&state)).await?;
    Ok(answer(StatusCode::CREATED, &v))
}

pub async fn get_user(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Path(id): Path<String>,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::user(&mut tx, known(&id)?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::OK, &v))
}

pub async fn replace_user(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Path(id): Path<String>,
    body: Bytes,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::replace_user(&mut tx, scope, known(&id)?, &read(&body)?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::OK, &v))
}

pub async fn patch_user(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Path(id): Path<String>,
    body: Bytes,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::patch_user(&mut tx, scope, known(&id)?, &read(&body)?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::OK, &v))
}

pub async fn remove_user(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Path(id): Path<String>,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    scim::remove_user(&mut tx, scope, known(&id)?).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn list_groups(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Query(q): Query<Params>,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::groups(&mut tx, &q.asked()?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::OK, &v))
}

pub async fn add_group(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    body: Bytes,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::add_group(&mut tx, scope, &read(&body)?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::CREATED, &v))
}

pub async fn get_group(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Path(id): Path<String>,
    Query(q): Query<Params>,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::group(&mut tx, known(&id)?, &q.asked()?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::OK, &v))
}

pub async fn replace_group(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Path(id): Path<String>,
    body: Bytes,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::replace_group(&mut tx, scope, known(&id)?, &read(&body)?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::OK, &v))
}

pub async fn patch_group(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Path(id): Path<String>,
    body: Bytes,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    let v = scim::patch_group(&mut tx, scope, known(&id)?, &read(&body)?, &base(&state)).await?;
    commit(tx).await?;
    Ok(answer(StatusCode::OK, &v))
}

pub async fn remove_group(
    State(state): State<AppState>,
    AsDirectory(scope): AsDirectory,
    Path(id): Path<String>,
) -> Answer {
    let mut tx = state.db.scoped(scope).await?;
    scim::remove_group(&mut tx, scope, known(&id)?).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn service_provider(State(state): State<AppState>, _: AsDirectory) -> Response {
    answer(StatusCode::OK, &scim::service_provider(&base(&state)))
}

pub async fn resource_types(State(state): State<AppState>, _: AsDirectory) -> Response {
    answer(StatusCode::OK, &scim::resource_types(&base(&state)))
}
