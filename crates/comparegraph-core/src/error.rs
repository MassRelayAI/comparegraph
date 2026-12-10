//! The one error type of every workflow (`AppError`), its stable codes, and the provider error it can carry.
use std::path::PathBuf;
/// Why a graph provider could not answer. The providers live in the compare crate; the error type is here so one `AppError`
/// serves every crate.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("provider {0} is not available: {1}")]
    Unavailable(String, String),
    #[error("resolution panicked while processing {0}: {1}")]
    Panicked(String, String),
}
/// The payload of [`AppError::NoneRefused`]: the message and the structured refusal (`error.data`), serialised by its maker.
#[derive(Debug)]
pub struct Refusal {
    pub message: String,
    pub data: serde_json::Value,
}
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Store(#[from] crate::store::StoreError),
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Empty(String),
    #[error("{0}")]
    BelowFloor(String),
    #[error("{0}")]
    CheckFailed(String),
    #[error("{0}")]
    InvalidArguments(String),
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
    /// A `claim none` the engine will not record: the message for people, `error.data` (the refusal as JSON) for callers.
    #[error("{}", .0.message)]
    NoneRefused(Box<Refusal>),
    /// An error that carries its recovery: a machine-readable `data` (selector, candidates, drift list ...) and a `hint` naming the next step.
    #[error("{}", .0.message)]
    Structured(Box<StructuredError>),
}
/// The payload of [`AppError::Structured`] (boxed: the enum stays small).
#[derive(Debug)]
pub struct StructuredError {
    pub code: &'static str,
    pub message: String,
    pub hint: Option<String>,
    pub data: Option<serde_json::Value>,
}
impl AppError {
    pub fn structured(code: &'static str, message: String, hint: Option<String>, data: Option<serde_json::Value>) -> Self {
        AppError::Structured(Box::new(StructuredError { code, message, hint, data }))
    }
}
impl AppError {
    /// Stable error codes; they are the catalog's error codes.
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Store(crate::store::StoreError::NotFound(_)) => "not_found",
            AppError::Store(_) => "store_error",
            AppError::InvalidArguments(_) => "invalid_arguments",
            AppError::Provider(_) => "provider_unavailable",
            AppError::NotFound(_) => "not_found",
            AppError::Empty(_) => "empty",
            AppError::BelowFloor(_) => "below_floor",
            AppError::CheckFailed(_) => "check_failed",
            AppError::Io(..) => "io_error",
            AppError::NoneRefused(_) => "none_refused",
            AppError::Structured(s) => s.code,
        }
    }
    /// The recovery step for a caller (envelope `error.hint`); only errors that know their recovery have one.
    pub fn hint(&self) -> Option<String> {
        match self {
            AppError::Structured(s) => s.hint.clone(),
            _ => None,
        }
    }
    /// A `not_found` that keeps what was asked for and what exists: `data = {selector, candidates}`.
    pub fn not_found_with(message: String, selector: &str, candidates: Vec<String>, hint: &str) -> Self {
        AppError::structured("not_found", message, Some(hint.into()), Some(serde_json::json!({ "selector": selector, "candidates": candidates })))
    }
    /// A `check_failed` with a recovery hint.
    pub fn check_failed_hint(message: String, hint: &str) -> Self {
        AppError::structured("check_failed", message, Some(hint.into()), None)
    }
    /// Structured detail an envelope carries as `error.data` (only a `none_refused` has one).
    pub fn data(&self) -> Option<serde_json::Value> {
        match self {
            AppError::NoneRefused(r) => Some(r.data.clone()),
            AppError::Structured(s) => s.data.clone(),
            _ => None,
        }
    }
}
pub type Result<T> = std::result::Result<T, AppError>;
impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Store(e.into())
    }
}
