//! Maps the shared error model to RFC 9457 `application/problem+json` responses.
//! Internal causes are logged with the request id and never returned to clients.

use axum::{
    Json,
    response::{IntoResponse, Response},
};
use bragnan_core::{Error, ErrorKind};
use http::{HeaderValue, StatusCode, header};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct Problem {
    /// URI identifying the problem type.
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub status: u16,
    /// Stable machine-readable code (e.g. `validation_failed`). Clients translate it.
    pub code: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<ProblemField>,
    /// What is full, when that is why it was refused, and what the app proposes (ADR-0142).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<BlockedDto>,
    /// Seconds before the next try is accepted, when that is known (also in `Retry-After`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
}

/// Something that is full, or that waits for a place.
#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Blocked)]
pub struct BlockedDto {
    /// `sandbox_programs`, `sandbox_workshops`, `requests_at_once`, `worker_full`, `server_strained`,
    /// `storage_quota`, `file_size` or `service_unreachable`.
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// What this server could take, when that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended: Option<u32>,
}

impl From<bragnan_core::blocks::Blocked> for BlockedDto {
    fn from(b: bragnan_core::blocks::Blocked) -> Self {
        Self {
            kind: b.kind.as_str(),
            used: b.used,
            limit: b.limit,
            recommended: b.recommended,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProblemField {
    pub field: String,
    pub code: String,
}

pub struct ApiError(pub Error);

pub type ApiResult<T> = Result<T, ApiError>;

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        ApiError(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let e = self.0;
        let status = StatusCode::from_u16(e.kind.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        if e.kind == ErrorKind::Internal || e.kind == ErrorKind::Unavailable {
            tracing::error!(error = %e, "request failed");
        } else if let Some(src) = &e.source {
            tracing::debug!(code = e.kind.code(), source = %src, "request rejected");
        }
        // Rounded up: a try sent at the second that is said is accepted.
        let retry_after = e.retry_after.map(|d| d.as_secs() + 1);
        let body = Problem {
            kind: format!("https://bragnan.dev/problems/{}", e.kind.code()),
            title: e.message,
            status: status.as_u16(),
            code: e.kind.code().to_owned(),
            blocked: e.blocked.map(|b| (*b).into()),
            retry_after,
            fields: e
                .fields
                .into_iter()
                .map(|f| ProblemField {
                    field: f.field,
                    code: f.code,
                })
                .collect(),
        };
        let mut res = (status, Json(body)).into_response();
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if let Some(secs) = retry_after {
            res.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs));
        }
        res
    }
}
