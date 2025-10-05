use thiserror::Error;

use crate::api::RunRequest;

#[derive(Debug, Error)]
pub enum ExecError {
    #[error("command execution not implemented")]
    NotImplemented,
}

pub struct Executor;

impl Executor {
    pub fn new() -> Self {
        Executor
    }

    pub async fn spawn(&self, _request: &RunRequest) -> Result<(), ExecError> {
        Err(ExecError::NotImplemented)
    }
}
