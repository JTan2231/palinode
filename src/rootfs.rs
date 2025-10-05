use std::path::PathBuf;

use thiserror::Error;

use crate::api::SandboxId;

#[derive(Debug, Error)]
pub enum RootfsError {
    #[error("image verification failed: {0}")]
    ImageVerificationFailed(String),
    #[error("rootfs preparation not implemented")]
    NotImplemented,
}

pub struct RootfsManager {
    pub image_store: PathBuf,
}

impl RootfsManager {
    pub fn new(image_store: PathBuf) -> Self {
        RootfsManager { image_store }
    }

    pub fn prepare(&self, sandbox_id: SandboxId, image_ref: &str) -> Result<PathBuf, RootfsError> {
        let _ = (sandbox_id, image_ref);
        Err(RootfsError::NotImplemented)
    }
}
