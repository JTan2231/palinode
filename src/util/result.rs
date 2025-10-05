use thiserror::Error;

pub type PalinodeResult<T> = Result<T, PalinodeError>;

#[derive(Debug, Error)]
pub enum PalinodeError {
    #[error("{0}")]
    Message(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

impl PalinodeError {
    pub fn not_implemented(feature: &'static str) -> Self {
        PalinodeError::Message(format!("{feature} is not implemented"))
    }
}
