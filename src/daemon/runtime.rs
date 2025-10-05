use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use thiserror::Error;
use tokio::fs;

use crate::api::{
    CreateSandboxRequest, DestroySandboxRequest, ExecInSandboxRequest, PolicyHints, ReasonCode,
    ResourceLimits, RunOutcome, RunRequest, SandboxId, SandboxPhase, StatusRequest, StatusResponse,
};
use crate::daemon::config::DaemonConfig;
use crate::daemon::exec::{ExecError, ExecutionResult, Executor};
use crate::metrics::RuntimeMetrics;
use crate::teardown::TeardownPlan;
use crate::util::{fs as fs_util, result::PalinodeError};

const RECENT_EXECUTION_LIMIT: usize = 5;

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
    #[error("sandbox {0} not found")]
    NotFound(SandboxId),
    #[error("sandbox {0} is already running a command")]
    ConcurrentExec(SandboxId),
    #[error("sandbox {0} has been destroyed")]
    Destroyed(SandboxId),
    #[error("sandbox {0} TTL expired")]
    TtlExpired(SandboxId),
}

pub struct SupervisorRuntime {
    config: DaemonConfig,
    executor: Executor,
    active: HashMap<SandboxId, PersistentSandbox>,
}

impl SupervisorRuntime {
    pub fn new(config: DaemonConfig) -> Self {
        SupervisorRuntime {
            config,
            executor: Executor::new(),
            active: HashMap::new(),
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
        let execution = self
            .executor
            .run(&request, &sandbox_root, None, timeout)
            .await;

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

    pub async fn create(
        &mut self,
        request: CreateSandboxRequest,
    ) -> Result<StatusResponse, RuntimeError> {
        let sandbox_id = SandboxId::new();
        let sandbox_root = self.sandbox_root_path(&sandbox_id);
        self.log_phase(&sandbox_id, SandboxPhase::Preparing);
        self.prepare_sandbox_dir(&sandbox_root).await?;

        let sandbox = PersistentSandbox::new(
            sandbox_id,
            request.image,
            sandbox_root,
            request.limits,
            request.policy,
            request.ttl_secs,
        );

        self.log_phase(&sandbox_id, SandboxPhase::Ready);
        let status = sandbox.status_response();
        self.active.insert(sandbox_id, sandbox);
        Ok(status)
    }

    pub async fn exec_in_sandbox(
        &mut self,
        request: ExecInSandboxRequest,
    ) -> Result<RunOutcome, RuntimeError> {
        let sandbox_id = request.sandbox_id;
        let exec_ctx = {
            let sandbox = self
                .active
                .get_mut(&sandbox_id)
                .ok_or(RuntimeError::NotFound(sandbox_id))?;
            sandbox.begin_exec(
                request.command,
                request.environment,
                request.timeout_secs,
                request.cwd,
            )?
        };
        self.log_phase(&sandbox_id, SandboxPhase::ExecRunning);

        let timeout = exec_ctx.run_request.timeout_secs.map(Duration::from_secs);
        let execution = self
            .executor
            .run(
                &exec_ctx.run_request,
                &exec_ctx.sandbox_root,
                exec_ctx.cwd.as_deref(),
                timeout,
            )
            .await;

        match execution {
            Ok(result) => {
                let outcome = self.build_outcome(sandbox_id, result);
                {
                    let sandbox = self
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.record_execution(outcome.clone(), SandboxPhase::Ready);
                }
                self.log_phase(&sandbox_id, SandboxPhase::Ready);
                Ok(outcome)
            }
            Err(ExecError::TimedOut { stdout, stderr, .. }) => {
                let outcome = self.build_timeout_outcome(sandbox_id, stdout, stderr);
                {
                    let sandbox = self
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.record_execution(outcome.clone(), SandboxPhase::ExecTimedOut);
                }
                self.log_phase(&sandbox_id, SandboxPhase::ExecTimedOut);
                Ok(outcome)
            }
            Err(ExecError::Spawn { source }) => {
                let outcome = self.build_spawn_failure_outcome(sandbox_id, source.to_string());
                {
                    let sandbox = self
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.record_execution(outcome.clone(), SandboxPhase::Ready);
                }
                self.log_phase(&sandbox_id, SandboxPhase::Ready);
                Ok(outcome)
            }
            Err(ExecError::MissingCommand) => {
                {
                    let sandbox = self
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.reset_after_error();
                }
                self.log_phase(&sandbox_id, SandboxPhase::Ready);
                Err(RuntimeError::InvalidRequest("exec command is empty"))
            }
            Err(err @ ExecError::Wait { .. })
            | Err(err @ ExecError::Capture { .. })
            | Err(err @ ExecError::Join { .. }) => {
                {
                    let sandbox = self
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.reset_after_error();
                }
                self.log_phase(&sandbox_id, SandboxPhase::Ready);
                Err(RuntimeError::Execution(err))
            }
        }
    }

    pub async fn destroy(&mut self, request: DestroySandboxRequest) -> Result<(), RuntimeError> {
        let sandbox_id = request.sandbox_id;
        {
            let sandbox = self
                .active
                .get_mut(&sandbox_id)
                .ok_or(RuntimeError::NotFound(sandbox_id))?;
            if sandbox.destroyed {
                return Ok(());
            }
            sandbox.phase = SandboxPhase::Destroying;
            sandbox.is_running = false;
        }
        self.log_phase(&sandbox_id, SandboxPhase::Destroying);

        let teardown_plan = TeardownPlan::new(self.config.work_dir.clone());
        teardown_plan.execute(sandbox_id).await?;

        if let Some(sandbox) = self.active.get_mut(&sandbox_id) {
            sandbox.mark_destroyed();
        }
        self.log_phase(&sandbox_id, SandboxPhase::Destroyed);
        Ok(())
    }

    pub fn status(&self, request: StatusRequest) -> Result<StatusResponse, RuntimeError> {
        let sandbox = self
            .active
            .get(&request.sandbox_id)
            .ok_or(RuntimeError::NotFound(request.sandbox_id))?;
        Ok(sandbox.status_response())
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

struct PersistentSandbox {
    id: SandboxId,
    image: String,
    limits: ResourceLimits,
    policy: PolicyHints,
    work_dir: PathBuf,
    created_at: Instant,
    ttl_secs: Option<u64>,
    phase: SandboxPhase,
    is_running: bool,
    destroyed: bool,
    recent_executions: VecDeque<RunOutcome>,
}

struct ExecContext {
    run_request: RunRequest,
    sandbox_root: PathBuf,
    cwd: Option<PathBuf>,
}

impl PersistentSandbox {
    fn new(
        id: SandboxId,
        image: String,
        work_dir: PathBuf,
        limits: ResourceLimits,
        policy: PolicyHints,
        ttl_secs: Option<u64>,
    ) -> Self {
        PersistentSandbox {
            id,
            image,
            limits,
            policy,
            work_dir,
            created_at: Instant::now(),
            ttl_secs,
            phase: SandboxPhase::Ready,
            is_running: false,
            destroyed: false,
            recent_executions: VecDeque::new(),
        }
    }

    fn begin_exec(
        &mut self,
        command: Vec<String>,
        environment: Vec<(String, String)>,
        timeout_secs: Option<u64>,
        cwd: Option<String>,
    ) -> Result<ExecContext, RuntimeError> {
        if self.destroyed {
            return Err(RuntimeError::Destroyed(self.id));
        }
        if self.is_running {
            return Err(RuntimeError::ConcurrentExec(self.id));
        }
        if let Some(ttl_remaining) = self.ttl_remaining_secs() {
            if ttl_remaining == 0 {
                return Err(RuntimeError::TtlExpired(self.id));
            }
        }
        if command.is_empty() {
            return Err(RuntimeError::InvalidRequest("exec command is empty"));
        }

        let cwd_path = self.resolve_cwd(cwd)?;
        let run_request = RunRequest {
            image: self.image.clone(),
            command,
            environment,
            limits: self.limits.clone(),
            timeout_secs,
            policy: self.policy.clone(),
        };

        self.is_running = true;
        self.phase = SandboxPhase::ExecRunning;

        Ok(ExecContext {
            run_request,
            sandbox_root: self.work_dir.clone(),
            cwd: cwd_path,
        })
    }

    fn record_execution(&mut self, outcome: RunOutcome, phase: SandboxPhase) {
        if self.recent_executions.len() == RECENT_EXECUTION_LIMIT {
            self.recent_executions.pop_front();
        }
        self.recent_executions.push_back(outcome);
        self.phase = phase;
        self.is_running = false;
    }

    fn reset_after_error(&mut self) {
        self.is_running = false;
        if !self.destroyed {
            self.phase = SandboxPhase::Ready;
        }
    }

    fn mark_destroyed(&mut self) {
        self.destroyed = true;
        self.is_running = false;
        self.phase = SandboxPhase::Destroyed;
    }

    fn status_response(&self) -> StatusResponse {
        let mut executions: Vec<RunOutcome> = self.recent_executions.iter().cloned().collect();
        executions.reverse();
        StatusResponse {
            sandbox_id: self.id,
            phase: self.phase,
            ttl_remaining_secs: self.ttl_remaining_secs(),
            age_secs: self.age_secs(),
            last_exit: executions.first().cloned(),
            recent_executions: executions,
        }
    }

    fn ttl_remaining_secs(&self) -> Option<u64> {
        self.ttl_secs.map(|ttl| {
            let elapsed = self.created_at.elapsed().as_secs();
            ttl.saturating_sub(elapsed)
        })
    }

    fn age_secs(&self) -> Option<u64> {
        Some(self.created_at.elapsed().as_secs())
    }

    fn resolve_cwd(&self, cwd: Option<String>) -> Result<Option<PathBuf>, RuntimeError> {
        let Some(cwd) = cwd else {
            return Ok(None);
        };

        let trimmed = cwd.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }

        let relative = trimmed.trim_start_matches('/');
        let path = self.work_dir.join(relative);
        fs_util::assert_within(&self.work_dir, &path)
            .map_err(|_| RuntimeError::InvalidRequest("exec cwd escapes sandbox work dir"))?;
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn build_run_request(cmd: &[&str], timeout_secs: Option<u64>) -> RunRequest {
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
        let request = build_run_request(&["/bin/sh", "-c", "echo ready"], None);

        let outcome = runtime
            .execute(request)
            .await
            .expect("execution should succeed");

        assert_eq!(outcome.exit_code, Some(0));
        assert_eq!(outcome.reason, None);
        assert!(outcome.stdout.contains("ready"));

        assert_sandbox_removed(&config, outcome.sandbox_id).await;

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn execute_marks_non_zero_exit_as_failure() {
        let (runtime, config) = setup_runtime().await;
        let request = build_run_request(&["/bin/sh", "-c", "exit 42"], None);

        let outcome = runtime
            .execute(request)
            .await
            .expect("execution should run to completion");

        assert_eq!(outcome.exit_code, Some(42));
        assert_eq!(outcome.reason, Some(ReasonCode::ExecFailed));
        assert_sandbox_removed(&config, outcome.sandbox_id).await;

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn execute_honors_timeout_requests() {
        let (runtime, config) = setup_runtime().await;
        let request = build_run_request(&["/bin/sh", "-c", "sleep 5"], Some(1));

        let outcome = runtime
            .execute(request)
            .await
            .expect("execution should return outcome on timeout");

        assert_eq!(outcome.exit_code, None);
        assert_eq!(outcome.reason, Some(ReasonCode::Timeout));
        assert!(outcome.stderr.is_empty());

        assert_sandbox_removed(&config, outcome.sandbox_id).await;

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn execute_maps_spawn_failure_to_exec_failed() {
        let (runtime, config) = setup_runtime().await;
        let request = build_run_request(&["/definitely-not-a-real-binary"], None);

        let outcome = runtime
            .execute(request)
            .await
            .expect("execution should surface spawn failure as outcome");

        assert_eq!(outcome.exit_code, None);
        assert_eq!(outcome.reason, Some(ReasonCode::ExecFailed));
        assert!(!outcome.stderr.is_empty());

        assert_sandbox_removed(&config, outcome.sandbox_id).await;

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn create_returns_ready_status() {
        let (mut runtime, config) = setup_runtime().await;
        let status = runtime
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: Some(60),
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        assert_eq!(status.phase, SandboxPhase::Ready);
        assert_eq!(status.recent_executions.len(), 0);
        assert!(status.ttl_remaining_secs.unwrap() <= 60);

        runtime
            .destroy(DestroySandboxRequest {
                sandbox_id: status.sandbox_id,
                reason: None,
            })
            .await
            .expect("destroy should succeed");

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn exec_in_sandbox_runs_command_and_updates_history() {
        let (mut runtime, config) = setup_runtime().await;
        let status = runtime
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: None,
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        let outcome = runtime
            .exec_in_sandbox(ExecInSandboxRequest {
                sandbox_id: status.sandbox_id,
                command: vec!["/bin/sh".into(), "-c".into(), "echo hello".into()],
                environment: Vec::new(),
                timeout_secs: Some(5),
                cwd: None,
            })
            .await
            .expect("exec should succeed");

        assert_eq!(outcome.exit_code, Some(0));
        assert!(outcome.stdout.contains("hello"));

        let status_after = runtime
            .status(StatusRequest {
                sandbox_id: status.sandbox_id,
            })
            .expect("status should succeed");

        assert_eq!(status_after.phase, SandboxPhase::Ready);
        assert_eq!(status_after.recent_executions.len(), 1);
        assert_eq!(status_after.recent_executions[0].reason, outcome.reason);

        runtime
            .destroy(DestroySandboxRequest {
                sandbox_id: status.sandbox_id,
                reason: None,
            })
            .await
            .expect("destroy should succeed");

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn destroy_is_idempotent() {
        let (mut runtime, config) = setup_runtime().await;
        let status = runtime
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: None,
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        runtime
            .destroy(DestroySandboxRequest {
                sandbox_id: status.sandbox_id,
                reason: None,
            })
            .await
            .expect("first destroy should succeed");

        runtime
            .destroy(DestroySandboxRequest {
                sandbox_id: status.sandbox_id,
                reason: Some("repeat".into()),
            })
            .await
            .expect("second destroy should be idempotent");

        cleanup(&config).await;
    }
}
