use std::sync::Arc;

use thiserror::Error;
use tokio::sync::RwLock;

use crate::api::{
    CreateSandboxRequest, DestroySandboxRequest, ExecInSandboxRequest, ListSandboxesRequest,
    RunOutcome, RunRequest, SandboxId, SandboxPhase, SandboxSummary, StatusRequest, StatusResponse,
};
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

    pub async fn create(
        &self,
        request: CreateSandboxRequest,
    ) -> Result<StatusResponse, SupervisorError> {
        let mut runtime = self.runtime.write().await;
        let status = runtime.create(request).await?;
        Ok(status)
    }

    pub async fn exec_in_sandbox(
        &self,
        request: ExecInSandboxRequest,
    ) -> Result<RunOutcome, SupervisorError> {
        let mut runtime = self.runtime.write().await;
        let outcome = runtime.exec_in_sandbox(request).await?;
        Ok(outcome)
    }

    pub async fn destroy(&self, request: DestroySandboxRequest) -> Result<(), SupervisorError> {
        let mut runtime = self.runtime.write().await;
        runtime.destroy(request).await?;
        Ok(())
    }

    pub async fn status(&self, request: StatusRequest) -> Result<StatusResponse, SupervisorError> {
        let mut runtime = self.runtime.write().await;
        let status = runtime.status(request).await?;
        Ok(status)
    }

    pub async fn list_sandboxes(
        &self,
        request: ListSandboxesRequest,
    ) -> Result<Vec<SandboxSummary>, SupervisorError> {
        let mut runtime = self.runtime.write().await;
        let sandboxes = runtime.list_sandboxes(request).await?;
        Ok(sandboxes)
    }
}

impl From<SupervisorError> for PalinodeError {
    fn from(err: SupervisorError) -> Self {
        match err {
            SupervisorError::Runtime(runtime_err) => runtime_err.into(),
        }
    }
}
