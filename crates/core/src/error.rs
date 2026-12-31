//! Structured error model shared by all crates. The API layer maps it to RFC 9457 problem details.

use std::fmt;

/// Stable, machine-readable error category. Clients may switch on `code()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    BadRequest,
    Validation,
    Unauthenticated,
    Forbidden,
    NotFound,
    Conflict,
    RateLimited,
    BudgetExceeded,
    PayloadTooLarge,
    Unavailable,
    Internal,
}

impl ErrorKind {
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::BadRequest => "bad_request",
            ErrorKind::Validation => "validation_failed",
            ErrorKind::Unauthenticated => "unauthenticated",
            ErrorKind::Forbidden => "forbidden",
            ErrorKind::NotFound => "not_found",
            ErrorKind::Conflict => "conflict",
            ErrorKind::RateLimited => "rate_limited",
            ErrorKind::BudgetExceeded => "budget_exceeded",
            ErrorKind::PayloadTooLarge => "payload_too_large",
            ErrorKind::Unavailable => "unavailable",
            ErrorKind::Internal => "internal_error",
        }
    }

    pub fn http_status(self) -> u16 {
        match self {
            ErrorKind::BadRequest => 400,
            ErrorKind::Validation => 422,
            ErrorKind::Unauthenticated => 401,
            ErrorKind::Forbidden => 403,
            ErrorKind::NotFound => 404,
            ErrorKind::Conflict => 409,
            ErrorKind::RateLimited => 429,
            ErrorKind::BudgetExceeded => 402,
            ErrorKind::PayloadTooLarge => 413,
            ErrorKind::Unavailable => 503,
            ErrorKind::Internal => 500,
        }
    }
}

/// A field-level validation problem.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FieldError {
    pub field: String,
    pub code: String,
}

/// Application error. `message` is safe to show to the caller; `source` is logged only.
#[derive(Debug)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
    pub fields: Vec<FieldError>,
    /// What is full, when that is why (ADR-0142).
    pub blocked: Option<Box<crate::blocks::Blocked>>,
    /// How long to wait before the next try, when that is known.
    pub retry_after: Option<std::time::Duration>,
    pub source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            fields: Vec::new(),
            blocked: None,
            retry_after: None,
            source: None,
        }
    }

    pub fn with_source(mut self, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.source = Some(Box::new(source));
        self
    }

    /// Something is full: what, and what can be done, goes with the error.
    #[must_use]
    pub fn blocked(mut self, blocked: crate::blocks::Blocked) -> Self {
        self.blocked = Some(Box::new(blocked));
        self
    }

    /// Too many tries: the next one is accepted after `wait`.
    pub fn wait(wait: std::time::Duration) -> Self {
        let mut e = Self::new(ErrorKind::RateLimited, "Too many attempts. Try again later.");
        e.retry_after = Some(wait);
        e
    }

    pub fn validation(fields: Vec<FieldError>) -> Self {
        Self {
            kind: ErrorKind::Validation,
            message: "One or more fields are invalid.".into(),
            fields,
            blocked: None,
            retry_after: None,
            source: None,
        }
    }

    pub fn field(field: &str, code: &str) -> Self {
        Self::validation(vec![FieldError {
            field: field.into(),
            code: code.into(),
        }])
    }

    /// Refused because of what is going on now. The code lets a screen say why in the person's language
    /// (`errors.fields`): without it, a conflict only means that something already exists.
    pub fn conflict(field: &str, code: &str, message: impl Into<String>) -> Self {
        let mut e = Self::new(ErrorKind::Conflict, message);
        e.fields.push(FieldError {
            field: field.into(),
            code: code.into(),
        });
        e
    }

    pub fn not_found() -> Self {
        Self::new(ErrorKind::NotFound, "The requested resource does not exist.")
    }
    pub fn unauthenticated() -> Self {
        Self::new(ErrorKind::Unauthenticated, "Authentication is required.")
    }
    pub fn forbidden() -> Self {
        Self::new(
            ErrorKind::Forbidden,
            "You are not allowed to perform this action.",
        )
    }
    /// Internal errors never expose their cause to the caller.
    pub fn internal(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::new(ErrorKind::Internal, "An internal error occurred.").with_source(source)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.code(), self.message)?;
        if let Some(src) = &self.source {
            write!(f, " ({src})")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}
