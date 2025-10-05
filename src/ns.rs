use thiserror::Error;

use crate::api::SandboxId;

#[derive(Debug, Error)]
pub enum NamespaceError {
    #[error("namespace setup not implemented")]
    NotImplemented,
}

pub struct NamespacePlanner;

impl NamespacePlanner {
    pub fn new() -> Self {
        NamespacePlanner
    }

    pub fn configure(&self, _sandbox_id: SandboxId) -> Result<(), NamespaceError> {
        Err(NamespaceError::NotImplemented)
    }
}
