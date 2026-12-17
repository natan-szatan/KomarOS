use std::fmt;

use serde::{Deserialize, Serialize};

pub type Result<T, E = KomarError> = std::result::Result<T, E>;

/// Errors that cross module boundaries. Each variant maps to an HTTP status in
/// `komaros-server`, so adding a variant requires updating that mapping.
#[derive(Debug, thiserror::Error)]
pub enum KomarError {
    #[error("configuration error: {0}")]
    Config(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("authentication required: {0}")]
    Unauthorized(String),
    #[error("invalid request: {0}")]
    BadRequest(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("resource exhausted: {0}")]
    ResourceExhausted(String),
    #[error("temporarily unavailable: {0}")]
    Unavailable(String),
    #[error("backend error: {0}")]
    Backend(String),
    #[error("timeout: {0}")]
    Timeout(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("internal error: {0}")]
    Internal(String),
}

impl KomarError {
    pub fn status_code(&self) -> u16 {
        match self {
            KomarError::BadRequest(_) | KomarError::Json(_) => 400,
            KomarError::Unauthorized(_) => 401,
            KomarError::PermissionDenied(_) => 403,
            KomarError::NotFound(_) => 404,
            KomarError::Conflict(_) => 409,
            KomarError::Unsupported(_) => 422,
            KomarError::ResourceExhausted(_) => 429,
            KomarError::Unavailable(_) => 503,
            KomarError::Timeout(_) => 504,
            KomarError::Backend(_) => 502,
            _ => 500,
        }
    }

    /// Stable machine-readable code for API clients.
    pub fn code(&self) -> &'static str {
        match self {
            KomarError::Config(_) => "config",
            KomarError::NotFound(_) => "not_found",
            KomarError::PermissionDenied(_) => "permission_denied",
            KomarError::Unauthorized(_) => "unauthorized",
            KomarError::BadRequest(_) => "bad_request",
            KomarError::Conflict(_) => "conflict",
            KomarError::ResourceExhausted(_) => "resource_exhausted",
            KomarError::Unavailable(_) => "unavailable",
            KomarError::Backend(_) => "backend_error",
            KomarError::Timeout(_) => "timeout",
            KomarError::Unsupported(_) => "unsupported",
            KomarError::Storage(_) => "storage",
            KomarError::Io(_) => "io",
            KomarError::Json(_) => "json",
            KomarError::Internal(_) => "internal",
        }
    }
}

impl From<anyhow::Error> for KomarError {
    fn from(value: anyhow::Error) -> Self {
        KomarError::Internal(format!("{value:#}"))
    }
}

/// JSON body returned by the HTTP API for every error.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub error: ApiErrorDetail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiErrorDetail {
    pub message: String,
    pub r#type: String,
    pub code: String,
}

impl KomarError {
    pub fn to_body(&self) -> ApiErrorBody {
        ApiErrorBody {
            error: ApiErrorDetail {
                message: self.to_string(),
                r#type: self.code().to_string(),
                code: self.code().to_string(),
            },
        }
    }
}

impl fmt::Display for ApiErrorBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.error.message)
    }
}
