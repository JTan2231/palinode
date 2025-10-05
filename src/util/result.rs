use thiserror::Error;

use crate::api::{ErrorResponse, ReasonCode, SandboxId};

pub type PalinodeResult<T> = Result<T, PalinodeError>;

#[derive(Debug, Error)]
pub enum PalinodeError {
    #[error("{0}")]
    Message(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("{reason:?}: {message}")]
    Reasoned {
        sandbox_id: Option<SandboxId>,
        reason: ReasonCode,
        message: String,
    },
}

impl PalinodeError {
    pub fn not_implemented(feature: &'static str) -> Self {
        PalinodeError::Message(format!("{feature} is not implemented"))
    }
}

impl From<ErrorResponse> for PalinodeError {
    fn from(err: ErrorResponse) -> Self {
        PalinodeError::Reasoned {
            sandbox_id: err.sandbox_id,
            reason: err.reason,
            message: err.message,
        }
    }
}
