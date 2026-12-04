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
        let body = Problem {
            kind: format!("https://bragnan.dev/problems/{}", e.kind.code()),
            title: e.message,
            status: status.as_u16(),
            code: e.kind.code().to_owned(),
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
        res
    }
}
