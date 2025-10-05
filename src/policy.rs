use thiserror::Error;

use crate::api::PolicyHints;

#[derive(Debug, Error)]
pub enum PolicyError {
    #[error("policy enforcement not implemented")]
    NotImplemented,
}

pub struct PolicyManager;

impl PolicyManager {
    pub fn new() -> Self {
        PolicyManager
    }

    pub fn apply(&self, _hints: &PolicyHints) -> Result<(), PolicyError> {
        Err(PolicyError::NotImplemented)
    }
}
