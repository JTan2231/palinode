use std::sync::Arc;

use thiserror::Error;
use tokio::sync::RwLock;

use crate::api::{RunOutcome, RunRequest, SandboxId, SandboxPhase};
use crate::daemon::config::DaemonConfig;
use crate::daemon::runtime::{RuntimeError, SupervisorRuntime};
use crate::util::result::PalinodeError;

#[derive(Debug, Error)]
pub enum SupervisorError {
    #[error("runtime error: {0}")]
    Runtime(#[from] RuntimeError),
}

#[derive(Debug, Clone)]
pub struct SupervisorHandle {
    pub sandbox_id: SandboxId,
}

#[derive(Debug, Clone)]
pub enum SupervisorEvent {
    PhaseChange {
        sandbox_id: SandboxId,
        phase: SandboxPhase,
    },
}

#[derive(Clone)]
pub struct SandboxSupervisor {
    config: DaemonConfig,
    runtime: Arc<RwLock<SupervisorRuntime>>,
}

impl SandboxSupervisor {
    pub fn new(config: DaemonConfig) -> Self {
        let runtime = Arc::new(RwLock::new(SupervisorRuntime::new(config.clone())));

        SandboxSupervisor { config, runtime }
    }

    pub fn config(&self) -> &DaemonConfig {
        &self.config
    }

    pub async fn run_once(&self, request: RunRequest) -> Result<RunOutcome, SupervisorError> {
        let runtime = self.runtime.read().await;
        let outcome = runtime.execute(request).await?;
        Ok(outcome)
    }
}

impl From<SupervisorError> for PalinodeError {
    fn from(err: SupervisorError) -> Self {
        PalinodeError::Message(err.to_string())
    }
}
