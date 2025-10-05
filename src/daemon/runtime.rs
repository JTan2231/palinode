use std::path::PathBuf;

use thiserror::Error;
use tokio::fs;

use crate::api::{ReasonCode, RunOutcome, RunRequest, SandboxId};
use crate::daemon::config::DaemonConfig;
use crate::daemon::exec::{ExecError, ExecutionResult, Executor};
use crate::metrics::RuntimeMetrics;
use crate::teardown::TeardownPlan;
use crate::util::result::PalinodeError;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("invalid run request: {0}")]
    InvalidRequest(&'static str),
    #[error("command execution failed: {0}")]
    Execution(#[from] ExecError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("teardown failed: {0}")]
    Teardown(#[from] PalinodeError),
}

#[derive(Clone)]
pub struct SupervisorRuntime {
    config: DaemonConfig,
    executor: Executor,
}

impl SupervisorRuntime {
    pub fn new(config: DaemonConfig) -> Self {
        SupervisorRuntime {
            config,
            executor: Executor::new(),
        }
    }

    pub async fn execute(&self, request: RunRequest) -> Result<RunOutcome, RuntimeError> {
        if request.command.is_empty() {
            return Err(RuntimeError::InvalidRequest("run_once command is empty"));
        }

        let sandbox_id = SandboxId::new();
        let sandbox_root = self.sandbox_root_path(&sandbox_id);
        self.prepare_sandbox_dir(&sandbox_root).await?;

        let execution = self.executor.run(&request, &sandbox_root).await;

        let teardown_plan = TeardownPlan::new(self.config.work_dir.clone());
        teardown_plan.execute(sandbox_id).await?;

        let execution = execution?;

        Ok(self.build_outcome(sandbox_id, execution))
    }

    fn sandbox_root_path(&self, sandbox_id: &SandboxId) -> PathBuf {
        self.config.work_dir.join(sandbox_id.to_string())
    }

    async fn prepare_sandbox_dir(&self, sandbox_root: &PathBuf) -> Result<(), RuntimeError> {
        fs::create_dir_all(sandbox_root).await?;
        Ok(())
    }

    fn build_outcome(&self, sandbox_id: SandboxId, execution: ExecutionResult) -> RunOutcome {
        let mut outcome = RunOutcome {
            sandbox_id,
            exit_code: execution.exit_code,
            stdout: execution.stdout,
            stderr: execution.stderr,
            reason: None,
            metrics: RuntimeMetrics::default(),
        };

        if outcome.exit_code.unwrap_or_default() != 0 {
            outcome.reason = Some(ReasonCode::ExecFailed);
        }

        outcome
    }
}
