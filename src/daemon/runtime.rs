use thiserror::Error;

use crate::api::{ReasonCode, RunOutcome, RunRequest, SandboxId};
use crate::metrics::RuntimeMetrics;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("runtime not yet wired: {0}")]
    NotReady(&'static str),
}

#[derive(Default, Clone)]
pub struct SupervisorRuntime;

impl SupervisorRuntime {
    pub fn new() -> Self {
        SupervisorRuntime
    }

    pub async fn execute(&self, request: RunRequest) -> Result<RunOutcome, RuntimeError> {
        let mut outcome = RunOutcome {
            sandbox_id: SandboxId::new(),
            exit_code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
            reason: Some(ReasonCode::Internal),
            metrics: RuntimeMetrics::default(),
        };

        outcome.stdout = format!(
            "palinode runtime stub executed command: {:?} (image: {})",
            request.command, request.image
        );

        Ok(outcome)
    }
}
