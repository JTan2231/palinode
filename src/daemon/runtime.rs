use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;
use tokio::fs;

use crate::api::{ReasonCode, RunOutcome, RunRequest, SandboxId, SandboxPhase};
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
        self.log_phase(&sandbox_id, SandboxPhase::Preparing);
        self.prepare_sandbox_dir(&sandbox_root).await?;

        self.log_phase(&sandbox_id, SandboxPhase::Launching);
        self.log_phase(&sandbox_id, SandboxPhase::Running);

        let timeout = request.timeout_secs.map(Duration::from_secs);
        let execution = self.executor.run(&request, &sandbox_root, timeout).await;

        self.log_phase(&sandbox_id, SandboxPhase::Teardown);
        let teardown_plan = TeardownPlan::new(self.config.work_dir.clone());
        let teardown_result = teardown_plan.execute(sandbox_id).await;
        teardown_result?;
        self.log_phase(&sandbox_id, SandboxPhase::Finished);

        match execution {
            Ok(execution) => Ok(self.build_outcome(sandbox_id, execution)),
            Err(ExecError::TimedOut { stdout, stderr, .. }) => {
                Ok(self.build_timeout_outcome(sandbox_id, stdout, stderr))
            }
            Err(ExecError::Spawn { source }) => {
                Ok(self.build_spawn_failure_outcome(sandbox_id, source.to_string()))
            }
            Err(ExecError::MissingCommand) => {
                Err(RuntimeError::InvalidRequest("run_once command is empty"))
            }
            Err(err @ ExecError::Wait { .. })
            | Err(err @ ExecError::Capture { .. })
            | Err(err @ ExecError::Join { .. }) => Err(RuntimeError::Execution(err)),
        }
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

        if outcome.exit_code != Some(0) {
            outcome.reason = Some(ReasonCode::ExecFailed);
        }

        outcome
    }

    fn build_timeout_outcome(
        &self,
        sandbox_id: SandboxId,
        stdout: String,
        stderr: String,
    ) -> RunOutcome {
        RunOutcome {
            sandbox_id,
            exit_code: None,
            stdout,
            stderr,
            reason: Some(ReasonCode::Timeout),
            metrics: RuntimeMetrics::default(),
        }
    }

    fn build_spawn_failure_outcome(&self, sandbox_id: SandboxId, stderr: String) -> RunOutcome {
        RunOutcome {
            sandbox_id,
            exit_code: None,
            stdout: String::new(),
            stderr,
            reason: Some(ReasonCode::ExecFailed),
            metrics: RuntimeMetrics::default(),
        }
    }

    fn log_phase(&self, sandbox_id: &SandboxId, phase: SandboxPhase) {
        tracing::info!(sandbox_id = %sandbox_id, phase = ?phase, "sandbox phase transition");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{ReasonCode, RunRequest};
    use crate::daemon::config::DaemonConfig;
    use tokio::fs;

    fn test_config() -> DaemonConfig {
        let base = std::env::temp_dir().join(format!("palinode-test-{}", SandboxId::new()));
        let socket = base.join("sandbox.sock");
        DaemonConfig::new(socket, base)
    }

    async fn setup_runtime() -> (SupervisorRuntime, DaemonConfig) {
        let config = test_config();
        config
            .prepare()
            .await
            .expect("config prepare should succeed");
        let runtime = SupervisorRuntime::new(config.clone());
        (runtime, config)
    }

    fn build_request(cmd: &[&str], timeout_secs: Option<u64>) -> RunRequest {
        RunRequest {
            image: "test-image:latest".into(),
            command: cmd.iter().map(|c| (*c).to_string()).collect(),
            environment: Vec::new(),
            limits: Default::default(),
            timeout_secs,
            policy: Default::default(),
        }
    }

    async fn cleanup(config: &DaemonConfig) {
        if config.state_dir.exists() {
            let _ = fs::remove_dir_all(&config.state_dir).await;
        }
    }

    async fn assert_sandbox_removed(config: &DaemonConfig, sandbox_id: SandboxId) {
        let sandbox_path = config.work_dir.join(sandbox_id.to_string());
        assert!(
            fs::metadata(&sandbox_path).await.is_err(),
            "sandbox directory should be removed"
        );
    }

    #[tokio::test]
    async fn execute_reports_successful_outcome() {
        let (runtime, config) = setup_runtime().await;
        let request = build_request(&["/bin/sh", "-c", "echo ready"], None);

        let outcome = runtime
            .execute(request)
            .await
            .expect("execution should succeed");

        assert_eq!(outcome.exit_code, Some(0));
        assert_eq!(outcome.reason, None);
        assert!(outcome.stdout.contains("ready"));

        assert_sandbox_removed(&config, outcome.sandbox_id).await;

        drop(runtime);
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn execute_marks_non_zero_exit_as_failure() {
        let (runtime, config) = setup_runtime().await;
        let request = build_request(&["/bin/sh", "-c", "exit 42"], None);

        let outcome = runtime
            .execute(request)
            .await
            .expect("execution should run to completion");

        assert_eq!(outcome.exit_code, Some(42));
        assert_eq!(outcome.reason, Some(ReasonCode::ExecFailed));
        assert_sandbox_removed(&config, outcome.sandbox_id).await;

        drop(runtime);
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn execute_honors_timeout_requests() {
        let (runtime, config) = setup_runtime().await;
        let request = build_request(&["/bin/sh", "-c", "sleep 5"], Some(1));

        let outcome = runtime
            .execute(request)
            .await
            .expect("execution should return outcome on timeout");

        assert_eq!(outcome.exit_code, None);
        assert_eq!(outcome.reason, Some(ReasonCode::Timeout));
        assert!(outcome.stderr.is_empty());

        assert_sandbox_removed(&config, outcome.sandbox_id).await;

        drop(runtime);
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn execute_maps_spawn_failure_to_exec_failed() {
        let (runtime, config) = setup_runtime().await;
        let request = build_request(&["/definitely-not-a-real-binary"], None);

        let outcome = runtime
            .execute(request)
            .await
            .expect("execution should surface spawn failure as outcome");

        assert_eq!(outcome.exit_code, None);
        assert_eq!(outcome.reason, Some(ReasonCode::ExecFailed));
        assert!(!outcome.stderr.is_empty());

        assert_sandbox_removed(&config, outcome.sandbox_id).await;

        drop(runtime);
        cleanup(&config).await;
    }
}
